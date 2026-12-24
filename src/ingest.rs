//! Read the files written by TradeJournalSync.mq5 and update the database.
//!
//! Every sync is idempotent: deals are keyed by ticket, trades by
//! (account, position, leg), and only positions touched by new data are rebuilt.

use std::collections::{HashMap, HashSet};
use std::fs::{Metadata, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, UNIX_EPOCH};

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use fs2::FileExt;
use rusqlite::{named_params, Connection, OptionalExtension};
use serde_json::{json, Value};

use crate::config::{discover_mt5_dir, Config};
use crate::instruments::{asset_class, canonical_symbol, server_ms_to_utc};
use crate::model::Symbol;
use crate::position::{build_legs, leg_to_trade_fields, FirstStop, OpenPositionInfo, SymbolSpec, TradeFields};
use crate::settings::{get_setting, session_for_time};
use crate::util::{db_dt, iso_utc, now, parse_dt, round_n};

const TRADE_TYPES: [&str; 2] = ["buy", "sell"];

#[derive(Clone, Debug)]
pub struct AccountSync {
    pub login: String,
    pub name: String,
    pub new_deals: i64,
    pub trades_rebuilt: i64,
    pub ea_seen_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug)]
pub struct SyncResult {
    pub status: &'static str, // ok | no_folder | error
    pub folder: Option<String>,
    pub accounts: Vec<AccountSync>,
    pub message: Option<String>,
    pub finished_at: DateTime<Utc>,
}

impl SyncResult {
    fn new(status: &'static str, folder: Option<String>) -> Self {
        Self {
            status,
            folder,
            accounts: Vec::new(),
            message: None,
            finished_at: now(),
        }
    }

    pub fn as_dict(&self) -> Value {
        json!({
            "status": self.status,
            "folder": self.folder,
            "message": self.message,
            "finished_at": iso_utc(self.finished_at),
            "accounts": self.accounts.iter().map(|a| json!({
                "login": a.login,
                "name": a.name,
                "new_deals": a.new_deals,
                "trades_rebuilt": a.trades_rebuilt,
                "ea_seen_at": a.ea_seen_at.map(iso_utc),
            })).collect::<Vec<_>>(),
        })
    }
}

fn enum_value(value: Option<&Value>, prefix: &str) -> String {
    let raw = value.and_then(|v| v.as_str()).unwrap_or("");
    raw.strip_prefix(prefix).unwrap_or(raw).to_lowercase()
}

fn num(value: Option<&Value>) -> Option<f64> {
    match value {
        Some(Value::Number(n)) => n.as_f64(),
        Some(Value::String(s)) if !s.is_empty() => s.parse().ok(),
        _ => None,
    }
}

fn int(value: Option<&Value>) -> Option<i64> {
    match value {
        Some(Value::Number(n)) => n.as_i64(),
        Some(Value::String(s)) if !s.is_empty() => s.parse().ok(),
        _ => None,
    }
}

fn str_opt(value: Option<&Value>) -> Option<String> {
    value
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

fn login_string(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

// Files already ingested by this process: (db path, file path) -> (mtime ns, size).
type FileKey = (String, PathBuf);
type FileSig = (u128, u64);

fn seen_files() -> &'static Mutex<HashMap<FileKey, FileSig>> {
    static SEEN: OnceLock<Mutex<HashMap<FileKey, FileSig>>> = OnceLock::new();
    SEEN.get_or_init(|| Mutex::new(HashMap::new()))
}

fn mtime_ns(meta: &Metadata) -> u128 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

fn strip_bom(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes)
}

struct Reader {
    db_key: String,
    force: bool,
    pending: Vec<(FileKey, FileSig)>,
}

impl Reader {
    fn new(db_path: &Path, force: bool) -> Self {
        Self {
            db_key: db_path.to_string_lossy().to_string(),
            force,
            pending: Vec::new(),
        }
    }

    fn changed(&mut self, path: &Path) -> bool {
        let Ok(meta) = std::fs::metadata(path) else {
            return false;
        };
        if !meta.is_file() {
            return false;
        }
        let key = (self.db_key.clone(), path.to_path_buf());
        let sig = (mtime_ns(&meta), meta.len());
        if !self.force && seen_files().lock().map(|m| m.get(&key) == Some(&sig)).unwrap_or(false) {
            return false;
        }
        self.pending.push((key, sig));
        true
    }

    fn commit(&self) {
        if let Ok(mut seen) = seen_files().lock() {
            for (key, sig) in &self.pending {
                seen.insert(key.clone(), *sig);
            }
        }
    }

    fn json(&self, path: &Path) -> Option<Value> {
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(err) => {
                tracing::warn!("Skipping unreadable {}: {err}", path.display());
                return None;
            }
        };
        match serde_json::from_slice(strip_bom(&bytes)) {
            Ok(v) => Some(v),
            Err(err) => {
                tracing::warn!("Skipping unreadable {}: {err}", path.display());
                None
            }
        }
    }
}

fn lock_path(cfg: &Config) -> PathBuf {
    cfg.data_dir.join("sync.lock")
}

/// Serialise syncs across processes (web server and MCP server).
fn with_sync_lock<T>(cfg: &Config, f: impl FnOnce() -> T) -> Result<T> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path(cfg))
        .with_context(|| format!("opening {}", lock_path(cfg).display()))?;
    file.lock_exclusive().context("locking sync.lock")?;
    let out = f();
    let _ = FileExt::unlock(&file);
    Ok(out)
}

pub fn sync_mt5(cfg: &Config, conn: &Connection, force: bool) -> Result<SyncResult> {
    let source = get_setting(conn, "mt5_source");
    let source = source.as_str().unwrap_or("ea");
    let mut folders: Vec<PathBuf> = Vec::new();
    if source != "bridge" {
        if let Some(dir) = discover_mt5_dir(cfg) {
            folders.push(dir);
        }
    }
    if source != "ea" {
        folders.push(crate::bridge::folder(cfg));
    }
    if !folders.iter().any(|f| f.is_dir()) {
        let mut result = SyncResult::new(
            "no_folder",
            folders.first().map(|f| f.to_string_lossy().to_string()),
        );
        result.message = Some(if source == "bridge" {
            "No MT5 bridge folder yet. It appears once the MT5 terminal is running.".into()
        } else {
            "No MT5 export folder yet. Attach the TradeJournalSync EA to a chart in MT5.".into()
        });
        return Ok(result);
    }

    with_sync_lock(cfg, || -> Result<SyncResult> {
        let mut reader = Reader::new(&cfg.db_path(), force);
        let mut result = SyncResult::new("ok", None);
        for folder in &folders {
            if !folder.is_dir() {
                continue;
            }
            if result.folder.is_none() {
                result.folder = Some(folder.to_string_lossy().to_string());
            }
            let mut account_files: Vec<PathBuf> = std::fs::read_dir(folder)
                .map(|entries| {
                    entries
                        .flatten()
                        .map(|e| e.path())
                        .filter(|p| {
                            p.file_name()
                                .and_then(|n| n.to_str())
                                .map(|n| n.starts_with("account_") && n.ends_with(".json"))
                                .unwrap_or(false)
                        })
                        .collect()
                })
                .unwrap_or_default();
            account_files.sort();
            for account_file in account_files {
                let Some(data) = reader.json(&account_file) else {
                    continue;
                };
                result.accounts.push(sync_account(conn, folder, &data, &mut reader)?);
            }
        }
        reader.commit();
        if let Err(err) = crate::accounts::advance_challenges(conn) {
            tracing::warn!("could not advance challenge phases: {err}");
        }
        if result.accounts.is_empty() {
            result.message = Some(if source == "bridge" {
                "Bridge folder found but no account files yet. Is the MT5 terminal running?".into()
            } else {
                "Export folder found but no account files yet. Is the EA running?".into()
            });
        }
        Ok(result)
    })?
}

/// A deleted account keeps its row as a tombstone so the EA cannot bring it back.
fn hidden_account(conn: &Connection, login: &str, server: Option<&str>) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT name FROM accounts
             WHERE source = 'mt5' AND login = ?1 AND server IS ?2 AND hidden_at IS NOT NULL
             LIMIT 1",
            rusqlite::params![login, server],
            |r| r.get(0),
        )
        .optional()?)
}

fn sync_account(conn: &Connection, folder: &Path, data: &Value, reader: &mut Reader) -> Result<AccountSync> {
    let login = login_string(&data["login"]);
    if let Some(name) = hidden_account(conn, &login, str_opt(data.get("server")).as_deref())? {
        return Ok(AccountSync {
            login,
            name,
            new_deals: 0,
            trades_rebuilt: 0,
            ea_seen_at: None,
        });
    }
    // The bridge leaves the offset out while it cannot read the server clock, so
    // keep the last known one instead of re-reading its files as UTC.
    let stored_offset: i64 = conn
        .query_row(
            "SELECT utc_offset_sec FROM accounts WHERE source = 'mt5' AND login = ?1 AND server IS ?2 LIMIT 1",
            rusqlite::params![login, str_opt(data.get("server"))],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(0);
    let offset = match int(data.get("server_utc_offset")) {
        // A bridge that could not read the clock wrote 0 in older versions.
        Some(0) if data.get("ea_version").and_then(Value::as_str) == Some("bridge") => stored_offset,
        Some(value) => value,
        None => stored_offset,
    };
    let account_id = upsert_account(conn, data, offset)?;
    let (name, ea_seen_at): (String, Option<String>) = conn.query_row(
        "SELECT name, ea_seen_at FROM accounts WHERE id = ?1",
        [account_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let mode = get_setting(conn, "broker_time_mode")
        .as_str()
        .unwrap_or("auto")
        .to_string();
    if stored_offset == 0 && offset != 0 {
        // Files read before the offset was known were stored as UTC; re-time them.
        retime_deals(conn, account_id, offset, &mode)?;
        reader.force = true;
    }
    let mut status = AccountSync {
        login: login.clone(),
        name,
        new_deals: 0,
        trades_rebuilt: 0,
        ea_seen_at: ea_seen_at.and_then(|s| parse_dt(&s)),
    };

    let symbols_path = folder.join(format!("symbols_{login}.json"));
    if reader.changed(&symbols_path) {
        if let Some(symbols) = reader.json(&symbols_path) {
            if let Some(items) = symbols.get("symbols").and_then(|v| v.as_array()) {
                upsert_symbols(conn, account_id, items)?;
            }
        }
    }

    let mut touched: HashSet<i64> = HashSet::new();
    let deals_path = folder.join(format!("deals_{login}.json"));
    if reader.changed(&deals_path) {
        if let Some(deals) = reader.json(&deals_path) {
            if let Some(items) = deals.get("deals").and_then(|v| v.as_array()) {
                let (positions, added) = insert_deals(conn, account_id, items, offset, &mode)?;
                touched.extend(positions);
                status.new_deals = added;
            }
        }
    }

    let exc_path = folder.join(format!("excursions_{login}.csv"));
    if reader.changed(&exc_path) {
        touched.extend(upsert_excursions(conn, account_id, &exc_path)?);
    }

    let stops_path = folder.join(format!("stops_{login}.csv"));
    if reader.changed(&stops_path) {
        touched.extend(upsert_stops(conn, account_id, &stops_path, offset, &mode)?);
    }

    import_candles(conn, folder, &login, account_id, offset, &mode, &mut *reader)?;

    let mut open_infos: HashMap<i64, OpenPositionInfo> = HashMap::new();
    let positions_path = folder.join(format!("positions_{login}.json"));
    if positions_path.is_file() {
        if let Some(positions) = reader.json(&positions_path) {
            for p in positions.get("positions").and_then(|v| v.as_array()).into_iter().flatten() {
                let Some(pid) = int(p.get("position_id")) else {
                    continue;
                };
                open_infos.insert(
                    pid,
                    OpenPositionInfo {
                        sl: num(p.get("sl")).filter(|v| *v != 0.0),
                        tp: num(p.get("tp")).filter(|v| *v != 0.0),
                        floating_pnl: round_n(
                            num(p.get("profit")).unwrap_or(0.0) + num(p.get("swap")).unwrap_or(0.0),
                            2,
                        ),
                    },
                );
            }
        }
    }
    touched.extend(open_infos.keys().copied());
    // Trades still marked open whose position has since gone also need a rebuild.
    {
        let mut stmt = conn.prepare(
            "SELECT position_id FROM trades WHERE account_id = ?1 AND status = 'open' AND position_id IS NOT NULL",
        )?;
        let rows = stmt.query_map([account_id], |r| r.get::<_, i64>(0))?;
        touched.extend(rows.flatten());
    }

    if reader.force {
        let mut stmt = conn.prepare(
            "SELECT DISTINCT position_id FROM deals WHERE account_id = ?1 AND type IN ('buy', 'sell') AND position_id IS NOT NULL",
        )?;
        let rows = stmt.query_map([account_id], |r| r.get::<_, i64>(0))?;
        touched.extend(rows.flatten());
    }
    status.trades_rebuilt = rebuild_positions(conn, account_id, &touched, &open_infos)?;
    conn.execute(
        "UPDATE accounts SET last_sync_at = ?1 WHERE id = ?2",
        rusqlite::params![db_dt(&now()), account_id],
    )?;
    Ok(status)
}

fn upsert_account(conn: &Connection, data: &Value, offset: i64) -> Result<i64> {
    let login = login_string(&data["login"]);
    let server = str_opt(data.get("server"));
    let existing: Option<i64> = conn
        .query_row(
            "SELECT id FROM accounts WHERE source = 'mt5' AND login = ?1 AND server IS ?2 LIMIT 1",
            rusqlite::params![login, server],
            |r| r.get(0),
        )
        .optional()?;
    let id = match existing {
        Some(id) => id,
        None => {
            conn.execute(
                "INSERT INTO accounts (source, login, server, name, currency, utc_offset_sec, created_at)
                 VALUES ('mt5', ?1, ?2, ?3, 'USD', ?4, ?5)",
                rusqlite::params![login, server, login, offset, db_dt(&now())],
            )?;
            conn.last_insert_rowid()
        }
    };
    let company = str_opt(data.get("company"));
    let name = format!("{} · {}", company.clone().unwrap_or_else(|| "MT5".into()), login);
    let trade_mode = {
        let value = enum_value(data.get("trade_mode"), "ACCOUNT_TRADE_MODE_");
        if value.is_empty() {
            None
        } else {
            Some(value)
        }
    };
    let ea_seen_at =
        int(data.get("exported_at")).map(|secs| DateTime::<Utc>::from_timestamp(secs, 0).unwrap_or_else(Utc::now));
    conn.execute(
        "UPDATE accounts SET broker = :broker, name = :name, currency = :currency, leverage = :leverage,
            utc_offset_sec = :offset, margin_mode = :margin_mode, trade_mode = :trade_mode,
            balance = :balance, equity = :equity, ea_seen_at = :ea_seen_at
         WHERE id = :id",
        named_params! {
            ":broker": company,
            ":name": name,
            ":currency": str_opt(data.get("currency")).unwrap_or_else(|| "USD".into()),
            ":leverage": int(data.get("leverage")),
            ":offset": offset,
            ":margin_mode": str_opt(data.get("margin_mode")),
            ":trade_mode": trade_mode,
            ":balance": num(data.get("balance")),
            ":equity": num(data.get("equity")),
            ":ea_seen_at": ea_seen_at.map(|d| db_dt(&d)),
            ":id": id,
        },
    )?;
    Ok(id)
}

/// Re-time a known account after its server offset becomes known: `time_msc`
/// keeps the raw server timestamp, so the UTC time is recomputed exactly.
fn retime_deals(conn: &Connection, account_id: i64, offset: i64, mode: &str) -> Result<()> {
    let rows: Vec<(i64, i64)> = {
        let mut stmt = conn.prepare("SELECT id, time_msc FROM deals WHERE account_id = ?1 AND time_msc > 0")?;
        let rows = stmt
            .query_map([account_id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        rows
    };
    let mut stmt = conn.prepare("UPDATE deals SET time = ?2 WHERE id = ?1")?;
    for (id, ms) in rows {
        stmt.execute(rusqlite::params![id, db_dt(&server_ms_to_utc(ms, offset, mode))])?;
    }
    conn.execute(
        "UPDATE cash_flows SET time = (SELECT d.time FROM deals d
            WHERE d.account_id = cash_flows.account_id AND d.ticket = cash_flows.ticket)
         WHERE account_id = ?1 AND ticket IN (SELECT ticket FROM deals WHERE account_id = ?1)",
        [account_id],
    )?;
    Ok(())
}

fn upsert_symbols(conn: &Connection, account_id: i64, items: &[Value]) -> Result<()> {
    for item in items {
        let Some(name) = str_opt(item.get("name")) else {
            continue;
        };
        conn.execute(
            "INSERT INTO symbols (account_id, symbol, canonical, description, digits, point, tick_size,
                tick_value, contract_size, base_ccy, profit_ccy, asset_class)
             VALUES (:account_id, :symbol, :canonical, :description, :digits, :point, :tick_size,
                :tick_value, :contract_size, :base_ccy, :profit_ccy, :asset_class)
             ON CONFLICT(account_id, symbol) DO UPDATE SET
                canonical = excluded.canonical, description = excluded.description, digits = excluded.digits,
                point = excluded.point, tick_size = excluded.tick_size, tick_value = excluded.tick_value,
                contract_size = excluded.contract_size, base_ccy = excluded.base_ccy,
                profit_ccy = excluded.profit_ccy, asset_class = excluded.asset_class",
            named_params! {
                ":account_id": account_id,
                ":symbol": name,
                ":canonical": canonical_symbol(&name),
                ":description": str_opt(item.get("description")),
                ":digits": int(item.get("digits")),
                ":point": num(item.get("point")),
                ":tick_size": num(item.get("tick_size")),
                ":tick_value": num(item.get("tick_value")),
                ":contract_size": num(item.get("contract_size")),
                ":base_ccy": str_opt(item.get("base")),
                ":profit_ccy": str_opt(item.get("profit_ccy")),
                ":asset_class": asset_class(&name, item.get("path").and_then(|v| v.as_str())),
            },
        )?;
    }
    Ok(())
}

fn insert_deals(
    conn: &Connection,
    account_id: i64,
    items: &[Value],
    offset: i64,
    mode: &str,
) -> Result<(HashSet<i64>, i64)> {
    let mut known: HashSet<i64> = HashSet::new();
    // The stored stop/target, so an already imported deal is touched only when
    // the new source has a value it lacks. Rewriting them every sync would make
    // a big account write thousands of rows a minute.
    let mut stored: HashMap<i64, (Option<f64>, Option<f64>)> = HashMap::new();
    {
        let mut stmt = conn.prepare("SELECT ticket, sl, tp FROM deals WHERE account_id = ?1")?;
        let rows = stmt.query_map([account_id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, Option<f64>>(1)?,
                r.get::<_, Option<f64>>(2)?,
            ))
        })?;
        for (ticket, sl, tp) in rows.flatten() {
            known.insert(ticket);
            stored.insert(ticket, (sl, tp));
        }
    }
    let mut touched: HashSet<i64> = HashSet::new();
    let mut added = 0;
    for item in items {
        let Some(ticket) = int(item.get("ticket")) else {
            continue;
        };
        if known.contains(&ticket) {
            // The bridge has no per-deal SL/TP. When both sources run, the EA's
            // row must gain them and the bridge must not blank them.
            let (have_sl, have_tp) = stored.get(&ticket).copied().unwrap_or_default();
            let sl = num(item.get("sl")).filter(|_| have_sl.is_none());
            let tp = num(item.get("tp")).filter(|_| have_tp.is_none());
            if sl.is_some() || tp.is_some() {
                conn.execute(
                    "UPDATE deals SET sl = COALESCE(sl, ?3), tp = COALESCE(tp, ?4)
                     WHERE account_id = ?1 AND ticket = ?2",
                    rusqlite::params![account_id, ticket, sl, tp],
                )?;
                stored.insert(ticket, (have_sl.or(sl), have_tp.or(tp)));
            }
            continue;
        }
        let time_msc = int(item.get("time_msc"))
            .filter(|v| *v != 0)
            .or_else(|| int(item.get("time")).map(|t| t * 1000))
            .unwrap_or(0);
        let deal_type = enum_value(item.get("type"), "DEAL_TYPE_");
        let position_id = int(item.get("position_id")).filter(|v| *v != 0);
        let time = server_ms_to_utc(time_msc, offset, mode);
        let commission = num(item.get("commission")).unwrap_or(0.0);
        let fee = num(item.get("fee")).unwrap_or(0.0);
        let swap = num(item.get("swap")).unwrap_or(0.0);
        let profit = num(item.get("profit")).unwrap_or(0.0);
        let comment = str_opt(item.get("comment"));
        let reason = {
            let value = enum_value(item.get("reason"), "DEAL_REASON_");
            if value.is_empty() {
                None
            } else {
                Some(value)
            }
        };
        conn.execute(
            "INSERT INTO deals (account_id, ticket, \"order\", position_id, time, time_msc, type, entry,
                symbol, volume, price, sl, tp, commission, fee, swap, profit, reason, magic, comment)
             VALUES (:account_id, :ticket, :order, :position_id, :time, :time_msc, :type, :entry,
                :symbol, :volume, :price, :sl, :tp, :commission, :fee, :swap, :profit, :reason, :magic, :comment)",
            named_params! {
                ":account_id": account_id,
                ":ticket": ticket,
                ":order": int(item.get("order")).filter(|v| *v != 0),
                ":position_id": position_id,
                ":time": db_dt(&time),
                ":time_msc": time_msc,
                ":type": deal_type,
                ":entry": enum_value(item.get("entry"), "DEAL_ENTRY_"),
                ":symbol": str_opt(item.get("symbol")),
                ":volume": num(item.get("volume")).unwrap_or(0.0),
                ":price": num(item.get("price")).unwrap_or(0.0),
                ":sl": num(item.get("sl")),
                ":tp": num(item.get("tp")),
                ":commission": commission,
                ":fee": fee,
                ":swap": swap,
                ":profit": profit,
                ":reason": reason,
                ":magic": int(item.get("magic")),
                ":comment": comment,
            },
        )?;
        known.insert(ticket);
        added += 1;
        if TRADE_TYPES.contains(&deal_type.as_str()) {
            if let Some(pid) = position_id {
                touched.insert(pid);
            }
        } else {
            conn.execute(
                "INSERT INTO cash_flows (account_id, ticket, time, amount, type, comment)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                rusqlite::params![
                    account_id,
                    ticket,
                    db_dt(&time),
                    round_n(profit + commission + swap + fee, 2),
                    deal_type,
                    comment
                ],
            )?;
        }
    }
    Ok((touched, added))
}

/// Minimal CSV split; the EA writes plain values without embedded commas or quotes.
/// shortcut: no escaped-quote handling, add a real CSV parser if exports ever quote values.
fn split_csv(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for ch in line.chars() {
        match ch {
            '"' => quoted = !quoted,
            ',' if !quoted => out.push(std::mem::take(&mut cur)),
            _ => cur.push(ch),
        }
    }
    out.push(cur);
    out
}

fn csv_rows(path: &Path) -> Vec<HashMap<String, String>> {
    let Ok(bytes) = std::fs::read(path) else {
        return vec![];
    };
    let text = String::from_utf8_lossy(strip_bom(&bytes));
    let mut lines = text.lines();
    let Some(header) = lines.next() else {
        return vec![];
    };
    let cols: Vec<String> = split_csv(header).iter().map(|s| s.trim().to_string()).collect();
    let mut out = Vec::new();
    for line in lines {
        if line.trim().is_empty() {
            continue;
        }
        let values = split_csv(line);
        let mut row = HashMap::new();
        for (i, col) in cols.iter().enumerate() {
            row.insert(
                col.clone(),
                values.get(i).map(|v| v.trim().to_string()).unwrap_or_default(),
            );
        }
        out.push(row);
    }
    out
}

fn upsert_excursions(conn: &Connection, account_id: i64, path: &Path) -> Result<HashSet<i64>> {
    let mut known: HashSet<i64> = HashSet::new();
    {
        let mut stmt = conn.prepare("SELECT position_id FROM position_excursions WHERE account_id = ?1")?;
        let rows = stmt.query_map([account_id], |r| r.get::<_, i64>(0))?;
        known.extend(rows.flatten());
    }
    let mut touched = HashSet::new();
    for row in csv_rows(path) {
        let pid = row.get("position_id").and_then(|v| v.parse::<i64>().ok());
        let high = row.get("high").and_then(|v| v.parse::<f64>().ok());
        let low = row.get("low").and_then(|v| v.parse::<f64>().ok());
        let (Some(pid), Some(high), Some(low)) = (pid, high, low) else {
            continue;
        };
        if known.contains(&pid) {
            continue;
        }
        conn.execute(
            "INSERT OR IGNORE INTO position_excursions (account_id, position_id, high, low) VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![account_id, pid, high, low],
        )?;
        known.insert(pid);
        touched.insert(pid);
    }
    Ok(touched)
}

fn upsert_stops(
    conn: &Connection,
    account_id: i64,
    path: &Path,
    offset: i64,
    mode: &str,
) -> Result<HashSet<i64>> {
    let mut known: HashSet<i64> = HashSet::new();
    {
        let mut stmt = conn.prepare("SELECT position_id FROM position_stops WHERE account_id = ?1")?;
        let rows = stmt.query_map([account_id], |r| r.get::<_, i64>(0))?;
        known.extend(rows.flatten());
    }
    let mut touched = HashSet::new();
    for row in csv_rows(path) {
        let Some(pid) = row.get("position_id").and_then(|v| v.parse::<i64>().ok()) else {
            continue;
        };
        let Some(sl) = row.get("first_sl").and_then(|v| v.parse::<f64>().ok()) else {
            continue;
        };
        let Some(t) = row.get("first_sl_time").and_then(|v| v.parse::<i64>().ok()) else {
            continue;
        };
        if known.contains(&pid) {
            continue;
        }
        conn.execute(
            "INSERT OR IGNORE INTO position_stops (account_id, position_id, first_sl, first_sl_time)
             VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![account_id, pid, sl, db_dt(&server_ms_to_utc(t * 1000, offset, mode))],
        )?;
        known.insert(pid);
        touched.insert(pid);
    }
    Ok(touched)
}

/// `candles_<login>_<position>.json`: the bars around one position, in server
/// time, stored in UTC like every other timestamp.
fn upsert_candles(
    conn: &Connection,
    account_id: i64,
    data: &Value,
    offset: i64,
    mode: &str,
) -> Result<()> {
    let Some(pid) = int(data.get("position_id")) else {
        return Ok(());
    };
    let Some(period) = data.get("period").and_then(Value::as_str) else {
        return Ok(());
    };
    let bars: Vec<Value> = data
        .get("rates")
        .and_then(Value::as_array)
        .map(|rates| rates.iter().filter_map(|r| candle_bar(r, offset, mode)).collect())
        .unwrap_or_default();
    if bars.is_empty() {
        return Ok(());
    }
    conn.execute(
        "INSERT INTO position_candles (account_id, position_id, period, candles) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (account_id, position_id, period) DO UPDATE SET candles = excluded.candles",
        rusqlite::params![account_id, pid, period, Value::Array(bars).to_string()],
    )?;
    Ok(())
}

/// One file per closed position and timeframe:
/// `candles_<login>_<position>_<tf>.json`. Old EA builds wrote a single
/// `candles_<login>_<position>.json` with the timeframe inside; it is never
/// refreshed, so once the per-timeframe files exist it is skipped and its row
/// dropped, otherwise an outdated chart stays on the trade forever.
///
/// shortcut: the folder is scanned on every sync; fine at journal sizes,
/// prune the files or index them if thousands of trades ever feel slow.
fn import_candles(
    conn: &Connection,
    folder: &Path,
    login: &str,
    account_id: i64,
    offset: i64,
    mode: &str,
    reader: &mut Reader,
) -> Result<()> {
    let prefix = format!("candles_{login}_");
    let mut files: Vec<(PathBuf, i64, Option<String>)> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(folder) {
        for path in entries.flatten().map(|e| e.path()) {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            let Some(rest) = name.strip_prefix(&prefix).and_then(|r| r.strip_suffix(".json")) else {
                continue;
            };
            let parsed = match rest.split_once('_') {
                Some((pid, tf)) => pid.parse().ok().map(|pid| (pid, Some(tf.to_string()))),
                None => rest.parse().ok().map(|pid| (pid, None)),
            };
            if let Some((pid, tf)) = parsed {
                files.push((path, pid, tf));
            }
        }
    }
    let mut timed: HashMap<i64, HashSet<String>> = HashMap::new();
    for (_, pid, tf) in &files {
        if let Some(tf) = tf {
            timed.entry(*pid).or_default().insert(tf.clone());
        }
    }
    for (path, pid, tf) in files {
        if tf.is_none() {
            if let Some(periods) = timed.get(&pid) {
                if reader.changed(&path) {
                    if let Some(data) = reader.json(&path) {
                        let period = data.get("period").and_then(Value::as_str).unwrap_or_default();
                        // Only a timeframe the current files no longer carry is
                        // stale; one that is still exported is left to them.
                        if !periods.contains(period) {
                            conn.execute(
                                "DELETE FROM position_candles WHERE account_id = ?1 AND position_id = ?2 AND period = ?3",
                                rusqlite::params![account_id, pid, period],
                            )?;
                        }
                    }
                }
                continue;
            }
        }
        if reader.changed(&path) {
            if let Some(data) = reader.json(&path) {
                upsert_candles(conn, account_id, &data, offset, mode)?;
            }
        }
    }
    Ok(())
}

/// `[server seconds, open, high, low, close]` → `[utc seconds, o, h, l, c]`.
fn candle_bar(rate: &Value, offset: i64, mode: &str) -> Option<Value> {
    let items = rate.as_array()?;
    let t = items.first()?.as_i64()?;
    let nums: Vec<f64> = items.iter().skip(1).filter_map(Value::as_f64).collect();
    let (open, high, low, close) = (nums.first()?, nums.get(1)?, nums.get(2)?, nums.get(3)?);
    let utc = server_ms_to_utc(t * 1000, offset, mode);
    Some(json!([utc.timestamp(), open, high, low, close]))
}

fn write_trade(    conn: &Connection,
    existing: Option<i64>,
    account_id: i64,
    position_id: i64,
    leg: i64,
    symbol: &str,
    fields: &TradeFields,
    session: Option<String>,
) -> Result<()> {
    let stamp = db_dt(&now());
    let instrument = canonical_symbol(symbol);
    let close_time = fields.close_time.map(|d| db_dt(&d));
    match existing {
        Some(id) => {
            conn.execute(
                "UPDATE trades SET symbol = :symbol, instrument = :instrument, direction = :direction,
                status = :status, volume = :volume, open_time = :open_time, close_time = :close_time,
                entry_price = :entry_price, exit_price = :exit_price, initial_sl = :initial_sl,
                initial_tp = :initial_tp, final_sl = :final_sl, final_tp = :final_tp, risk_sl = :risk_sl,
                sl_source = :sl_source, sl_delay_seconds = :sl_delay, close_reason = :close_reason,
                commission = :commission, swap = :swap, gross_pnl = :gross_pnl, net_pnl = :net_pnl,
                floating_pnl = :floating_pnl, r_multiple = :r_multiple, points = :points,
                mfe_points = :mfe, mae_points = :mae, holding_seconds = :holding, session = :session,
                updated_at = :stamp
             WHERE id = :id",
            named_params! {
                ":symbol": symbol,
                ":instrument": instrument,
                ":direction": fields.direction,
                ":status": fields.status,
                ":volume": fields.volume,
                ":open_time": db_dt(&fields.open_time),
                ":close_time": close_time,
                ":entry_price": fields.entry_price,
                ":exit_price": fields.exit_price,
                ":initial_sl": fields.initial_sl,
                ":initial_tp": fields.initial_tp,
                ":final_sl": fields.final_sl,
                ":final_tp": fields.final_tp,
                ":risk_sl": fields.risk_sl,
                ":sl_source": fields.sl_source,
                ":sl_delay": fields.sl_delay_seconds,
                ":close_reason": fields.close_reason,
                ":commission": fields.commission,
                ":swap": fields.swap,
                ":gross_pnl": fields.gross_pnl,
                ":net_pnl": fields.net_pnl,
                ":floating_pnl": fields.floating_pnl,
                ":r_multiple": fields.r_multiple,
                ":points": fields.points,
                ":mfe": fields.mfe_points,
                ":mae": fields.mae_points,
                ":holding": fields.holding_seconds,
                ":session": session,
                ":stamp": stamp,
                ":id": id,
            },
            )?;
        }
        None => {
            conn.execute(
            "INSERT INTO trades (symbol, instrument, direction, status, volume, open_time, close_time,
                entry_price, exit_price, initial_sl, initial_tp, final_sl, final_tp, risk_sl, sl_source,
                sl_delay_seconds, close_reason, commission, swap, gross_pnl, net_pnl, floating_pnl,
                r_multiple, points, mfe_points, mae_points, holding_seconds, session, updated_at,
                account_id, position_id, leg, source, created_at)
             VALUES (:symbol, :instrument, :direction, :status, :volume, :open_time, :close_time,
                :entry_price, :exit_price, :initial_sl, :initial_tp, :final_sl, :final_tp, :risk_sl,
                :sl_source, :sl_delay, :close_reason, :commission, :swap, :gross_pnl, :net_pnl,
                :floating_pnl, :r_multiple, :points, :mfe, :mae, :holding, :session, :stamp,
                :account_id, :position_id, :leg, 'mt5', :stamp)",
            named_params! {
                ":symbol": symbol,
                ":instrument": instrument,
                ":direction": fields.direction,
                ":status": fields.status,
                ":volume": fields.volume,
                ":open_time": db_dt(&fields.open_time),
                ":close_time": close_time,
                ":entry_price": fields.entry_price,
                ":exit_price": fields.exit_price,
                ":initial_sl": fields.initial_sl,
                ":initial_tp": fields.initial_tp,
                ":final_sl": fields.final_sl,
                ":final_tp": fields.final_tp,
                ":risk_sl": fields.risk_sl,
                ":sl_source": fields.sl_source,
                ":sl_delay": fields.sl_delay_seconds,
                ":close_reason": fields.close_reason,
                ":commission": fields.commission,
                ":swap": fields.swap,
                ":gross_pnl": fields.gross_pnl,
                ":net_pnl": fields.net_pnl,
                ":floating_pnl": fields.floating_pnl,
                ":r_multiple": fields.r_multiple,
                ":points": fields.points,
                ":mfe": fields.mfe_points,
                ":mae": fields.mae_points,
                ":holding": fields.holding_seconds,
                ":session": session,
                ":stamp": stamp,
                ":account_id": account_id,
                ":position_id": position_id,
                ":leg": leg,
            },
            )?;
        }
    }
    Ok(())
}

/// Recompute the trades of the given positions from their deals. Returns trades written.
pub fn rebuild_positions(
    conn: &Connection,
    account_id: i64,
    position_ids: &HashSet<i64>,
    open_infos: &HashMap<i64, OpenPositionInfo>,
) -> Result<i64> {
    if position_ids.is_empty() {
        return Ok(0);
    }
    let sessions_cfg = get_setting(conn, "sessions");
    let mut symbols: HashMap<String, Symbol> = HashMap::new();
    {
        let mut stmt = conn.prepare("SELECT * FROM symbols WHERE account_id = ?1")?;
        let rows = stmt.query_map([account_id], Symbol::from_row)?;
        for sym in rows.flatten() {
            symbols.insert(sym.symbol.clone(), sym);
        }
    }

    let mut ids: Vec<i64> = position_ids.iter().copied().collect();
    ids.sort_unstable();
    let mut written = 0;
    for chunk in ids.chunks(500) {
        let list = chunk.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");

        let mut deals_by_pos: HashMap<i64, Vec<crate::model::Deal>> = HashMap::new();
        {
            let sql = format!(
                "SELECT * FROM deals WHERE account_id = ?1 AND position_id IN ({list})
                 AND type IN ('buy', 'sell') ORDER BY time_msc, ticket"
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map([account_id], crate::model::Deal::from_row)?;
            for deal in rows.flatten() {
                if let Some(pid) = deal.position_id {
                    deals_by_pos.entry(pid).or_default().push(deal);
                }
            }
        }

        let mut excursions: HashMap<i64, (f64, f64)> = HashMap::new();
        {
            let sql = format!(
                "SELECT position_id, high, low FROM position_excursions
                 WHERE account_id = ?1 AND position_id IN ({list})"
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map([account_id], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?, r.get::<_, f64>(2)?))
            })?;
            for (pid, high, low) in rows.flatten() {
                excursions.insert(pid, (high, low));
            }
        }

        let mut first_stops: HashMap<i64, FirstStop> = HashMap::new();
        {
            let sql = format!(
                "SELECT position_id, first_sl, first_sl_time FROM position_stops
                 WHERE account_id = ?1 AND position_id IN ({list})"
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map([account_id], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?, r.get::<_, String>(2)?))
            })?;
            for (pid, sl, time) in rows.flatten() {
                first_stops.insert(
                    pid,
                    FirstStop {
                        sl,
                        time: parse_dt(&time).unwrap_or_else(Utc::now),
                    },
                );
            }
        }

        let mut existing: HashMap<(i64, i64), i64> = HashMap::new();
        {
            let sql = format!(
                "SELECT id, position_id, leg FROM trades WHERE account_id = ?1 AND position_id IN ({list})"
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map([account_id], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
            })?;
            for (id, pid, leg) in rows.flatten() {
                existing.insert((pid, leg), id);
            }
        }

        for pid in chunk {
            let deals = deals_by_pos.get(pid).cloned().unwrap_or_default();
            let legs = build_legs(&deals);
            let symbol = deals.first().and_then(|d| d.symbol.clone());
            let spec = symbol.as_ref().and_then(|s| symbols.get(s)).map(|s| SymbolSpec {
                point: s.point,
                tick_size: s.tick_size,
                tick_value: s.tick_value,
            });
            for (idx, leg) in legs.iter().enumerate() {
                let idx = idx as i64;
                let fields = leg_to_trade_fields(
                    leg,
                    spec.as_ref(),
                    if legs.len() == 1 { excursions.get(pid).copied() } else { None },
                    if idx == legs.len() as i64 - 1 {
                        open_infos.get(pid)
                    } else {
                        None
                    },
                    if idx == 0 { first_stops.get(pid) } else { None },
                );
                let session = session_for_time(&fields.open_time, &sessions_cfg);
                write_trade(
                    conn,
                    existing.get(&(*pid, idx)).copied(),
                    account_id,
                    *pid,
                    idx,
                    symbol.as_deref().unwrap_or("?"),
                    &fields,
                    session,
                )?;
                written += 1;
            }
            conn.execute(
                "DELETE FROM trades WHERE account_id = ?1 AND position_id = ?2 AND leg >= ?3",
                rusqlite::params![account_id, pid, legs.len() as i64],
            )?;
        }
    }
    Ok(written)
}

static LAST_RESULT: OnceLock<Mutex<Option<SyncResult>>> = OnceLock::new();
static LAST_SYNC: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();

pub fn last_result() -> Option<SyncResult> {
    LAST_RESULT
        .get_or_init(|| Mutex::new(None))
        .lock()
        .ok()
        .and_then(|guard| guard.clone())
}

fn last_sync_instant() -> Option<Instant> {
    LAST_SYNC
        .get_or_init(|| Mutex::new(None))
        .lock()
        .ok()
        .and_then(|guard| *guard)
}

/// Sync and remember the outcome; failures are surfaced in the status, never fatal.
pub fn run_sync(cfg: &Config, force: bool) -> SyncResult {
    let result = match crate::db::open(cfg) {
        Ok(conn) => {
            // A full rebuild re-exports the bridge's charts with the current
            // timeframes and candle counts. Their old rows go first, so a
            // timeframe removed from Settings disappears from old charts too.
            if force && get_setting(&conn, "mt5_source").as_str() != Some("ea") {
                match crate::bridge::export_once(cfg, true) {
                    Ok((login, pids)) => {
                        for pid in pids {
                            let _ = conn.execute(
                                "DELETE FROM position_candles WHERE position_id = ?1 AND account_id IN (SELECT id FROM accounts WHERE login = ?2)",
                                rusqlite::params![pid, login],
                            );
                        }
                    }
                    Err(err) => tracing::warn!("MT5 bridge: {err:#}"),
                }
            }
            match sync_mt5(cfg, &conn, force) {
                Ok(result) => result,
                Err(err) => {
                    tracing::error!("MT5 sync failed: {err:#}");
                    let mut failed =
                        SyncResult::new("error", discover_mt5_dir(cfg).map(|p| p.to_string_lossy().to_string()));
                    failed.message = Some(format!("{err:#}"));
                    failed
                }
            }
        }
        Err(err) => {
            let mut failed = SyncResult::new("error", None);
            failed.message = Some(format!("{err:#}"));
            failed
        }
    };
    if let Ok(mut guard) = LAST_SYNC.get_or_init(|| Mutex::new(None)).lock() {
        *guard = Some(Instant::now());
    }
    if let Ok(mut guard) = LAST_RESULT.get_or_init(|| Mutex::new(None)).lock() {
        *guard = Some(result.clone());
    }
    for acc in &result.accounts {
        if acc.new_deals != 0 || acc.trades_rebuilt != 0 {
            tracing::info!(
                "MT5 {}: {} new deals, {} trades updated",
                acc.login,
                acc.new_deals,
                acc.trades_rebuilt
            );
        }
    }
    result
}

/// Sync unless one ran recently (used before answering MCP tool calls).
pub fn maybe_sync(cfg: &Config) -> Option<SyncResult> {
    if last_sync_instant()
        .map(|t| t.elapsed().as_secs_f64() < cfg.sync_throttle_seconds)
        .unwrap_or(false)
    {
        return None;
    }
    Some(run_sync(cfg, false))
}

/// Sync on start, then every 60 s (30 s while nothing is there yet).
///
/// shortcut: polling instead of filesystem events; the mtime cache keeps unchanged files free.
pub async fn watch_forever(cfg: Config, mut stop: tokio::sync::watch::Receiver<bool>) {
    loop {
        if *stop.borrow() {
            return;
        }
        let folder = discover_mt5_dir(&cfg);
        let missing = folder.as_ref().map(|f| !f.is_dir()).unwrap_or(true);
        let task_cfg = cfg.clone();
        let _ = tokio::task::spawn_blocking(move || run_sync(&task_cfg, false)).await;
        let wait = if missing { 30 } else { 60 };
        tokio::select! {
            _ = tokio::time::sleep(std::time::Duration::from_secs(wait)) => {}
            _ = stop.changed() => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_split_plain() {
        assert_eq!(split_csv("a,b,c"), vec!["a", "b", "c"]);
        assert_eq!(split_csv("\"x,y\",2"), vec!["x,y", "2"]);
    }

    #[test]
    fn enum_and_number_helpers() {
        assert_eq!(enum_value(Some(&json!("DEAL_TYPE_BUY")), "DEAL_TYPE_"), "buy");
        assert_eq!(enum_value(None, "DEAL_TYPE_"), "");
        assert_eq!(num(Some(&json!("1.5"))), Some(1.5));
        assert_eq!(num(Some(&json!(null))), None);
        assert_eq!(login_string(&json!(20978530)), "20978530");
    }

    #[test]
    fn candles_are_stored_in_utc_and_upserted_once() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("schema.sql")).unwrap();
        conn.execute(
            "INSERT INTO accounts (source, login, name, currency, utc_offset_sec, created_at)
             VALUES ('mt5', '42', 'Test', 'USD', 7200, ?1)",
            [db_dt(&now())],
        )
        .unwrap();
        let file = json!({
            "position_id": 7,
            "period": "M15",
            "rates": [[1764300000, 1.1, 1.2, 1.0, 1.15], [1764300900, 1.15, 1.3, 1.1, 1.25], ["x", 1.0]]
        });
        upsert_candles(&conn, 1, &file, 7200, "fixed").unwrap();
        upsert_candles(&conn, 1, &file, 7200, "fixed").unwrap();
        let rows: Vec<String> = conn
            .prepare("SELECT candles FROM position_candles WHERE account_id = 1 AND position_id = 7")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .flatten()
            .collect();
        assert_eq!(rows.len(), 1, "the same position is stored once");
        let bars: Value = serde_json::from_str(&rows[0]).unwrap();
        assert_eq!(bars.as_array().unwrap().len(), 2, "the broken bar is dropped");
        // Server time is two hours ahead of UTC in this account.
        assert_eq!(bars[0][0], json!(1764292800));
        assert_eq!(bars[1][4], json!(1.25));
    }

    #[test]
    fn a_stale_single_timeframe_file_is_dropped_once_per_timeframe_files_exist() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("schema.sql")).unwrap();
        conn.execute(
            "INSERT INTO accounts (source, login, name, currency, utc_offset_sec, created_at)
             VALUES ('mt5', '42', 'Test', 'USD', 0, ?1)",
            [db_dt(&now())],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO position_candles (account_id, position_id, period, candles) VALUES (1, 7, 'M3', '[]')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO position_candles (account_id, position_id, period, candles) VALUES (1, 9, 'M3', '[]')",
            [],
        )
        .unwrap();

        let dir = std::env::temp_dir().join(format!("tj-legacy-candles-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let body = |pid: i64, period: &str| {
            json!({"position_id": pid, "period": period, "rates": [[1764300000, 1.1, 1.2, 1.0, 1.15]]}).to_string()
        };
        std::fs::write(dir.join("candles_42_7.json"), body(7, "M3")).unwrap();
        std::fs::write(dir.join("candles_42_7_M5.json"), body(7, "M5")).unwrap();
        std::fs::write(dir.join("candles_42_8.json"), body(8, "M3")).unwrap();
        std::fs::write(dir.join("candles_42_9.json"), body(9, "M3")).unwrap();
        std::fs::write(dir.join("candles_42_9_M3.json"), body(9, "M3")).unwrap();

        let mut reader = Reader::new(Path::new("test.db"), true);
        import_candles(&conn, &dir, "42", 1, 0, "fixed", &mut reader).unwrap();

        let periods = |pid: i64| -> Vec<String> {
            conn.prepare("SELECT period FROM position_candles WHERE account_id = 1 AND position_id = ?1")
                .unwrap()
                .query_map([pid], |r| r.get(0))
                .unwrap()
                .flatten()
                .collect()
        };
        assert_eq!(periods(7), vec!["M5"], "the stale M3 chart is gone, the fresh one stays");
        assert_eq!(periods(8), vec!["M3"], "a legacy file without per-timeframe files still imports");
        assert_eq!(periods(9), vec!["M3"], "a timeframe the current files still export is kept");
        let kept: String = conn
            .query_row(
                "SELECT candles FROM position_candles WHERE account_id = 1 AND position_id = 9 AND period = 'M3'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_ne!(kept, "[]", "the per-timeframe file refills it");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_late_server_offset_re_times_stored_deals() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("schema.sql")).unwrap();
        conn.execute(
            "INSERT INTO accounts (source, login, name, currency, utc_offset_sec, created_at)
             VALUES ('mt5', '42', 'Test', 'USD', 0, ?1)",
            [db_dt(&now())],
        )
        .unwrap();
        // 17:08 server, stored as if it were UTC before the offset was known.
        let server_ms = 1795626495560_i64;
        let wrong = db_dt(&DateTime::<Utc>::from_timestamp_millis(server_ms).unwrap());
        conn.execute(
            "INSERT INTO deals (account_id, ticket, time, time_msc, type, entry, volume, price, commission, fee, swap, profit)
             VALUES (1, 7, ?1, ?2, 'balance', 'in', 0, 1.1, 0, 0, 0, 0)",
            rusqlite::params![wrong, server_ms],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO cash_flows (account_id, ticket, time, amount, type) VALUES (1, 7, ?1, 10, 'balance')",
            [wrong],
        )
        .unwrap();
        retime_deals(&conn, 1, 7200, "fixed").unwrap();
        let time: String = conn.query_row("SELECT time FROM deals WHERE ticket = 7", [], |r| r.get(0)).unwrap();
        assert_eq!(time, db_dt(&server_ms_to_utc(server_ms, 7200, "fixed")));
        let flow: String = conn.query_row("SELECT time FROM cash_flows WHERE ticket = 7", [], |r| r.get(0)).unwrap();
        assert_eq!(flow, time);
    }

    #[test]
    fn hidden_accounts_are_found_by_login_and_server() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("schema.sql")).unwrap();
        conn.execute(
            "INSERT INTO accounts (source, login, server, name, currency, utc_offset_sec, created_at, hidden_at)
             VALUES ('mt5', '42', 'S', 'Gone', 'USD', 0, ?1, ?1)",
            [db_dt(&now())],
        )
        .unwrap();
        assert_eq!(hidden_account(&conn, "42", Some("S")).unwrap().as_deref(), Some("Gone"));
        assert!(hidden_account(&conn, "42", Some("Other")).unwrap().is_none());
        assert!(hidden_account(&conn, "43", Some("S")).unwrap().is_none());
    }

    #[test]
    fn the_richer_stop_wins_when_both_sources_report_a_deal() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("schema.sql")).unwrap();
        conn.execute(
            "INSERT INTO accounts (source, login, name, currency, utc_offset_sec, created_at)
             VALUES ('mt5', '42', 'Test', 'USD', 0, ?1)",
            [db_dt(&now())],
        )
        .unwrap();
        // The bridge has no per-deal SL/TP; the EA's row must fill them in.
        let bridge = json!([{"ticket": 7, "type": "buy", "entry": "in", "volume": 1.0, "price": 1.1}]);
        insert_deals(&conn, 1, bridge.as_array().unwrap(), 0, "fixed").unwrap();
        let ea = json!([{"ticket": 7, "type": "buy", "entry": "in", "volume": 1.0, "price": 1.1, "sl": 1.09, "tp": 1.13}]);
        let (_, added) = insert_deals(&conn, 1, ea.as_array().unwrap(), 0, "fixed").unwrap();
        assert_eq!(added, 0);
        let (sl, tp): (Option<f64>, Option<f64>) = conn
            .query_row("SELECT sl, tp FROM deals WHERE ticket = 7", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!(sl, Some(1.09));
        assert_eq!(tp, Some(1.13));
        // And the bridge's empty row must not blank them again.
        insert_deals(&conn, 1, bridge.as_array().unwrap(), 0, "fixed").unwrap();
        let sl: Option<f64> = conn
            .query_row("SELECT sl FROM deals WHERE ticket = 7", [], |r| r.get(0))
            .unwrap();
        assert_eq!(sl, Some(1.09));
    }
}
