//! MT5 data through the terminal's local named pipe, written in the EA's file
//! format so `ingest` reads both sources the same way.
//!
//! The pipe is the one the Python `MetaTrader5` package uses; `mt5-rs` speaks it
//! directly. Read-only: nothing here can place an order.

use std::path::PathBuf;

use crate::config::Config;

/// Where the bridge writes its copy of the EA files.
pub fn folder(cfg: &Config) -> PathBuf {
    cfg.data_dir.join("mt5-bridge")
}

/// MT5 timeframe codes are not minutes above M15 (H1 is 16385), so the bar
/// length in seconds is kept next to each code. Names match the EA's export.
pub const PERIODS: [(i32, &str, i64); 21] = [
    (1, "M1", 60),
    (2, "M2", 120),
    (3, "M3", 180),
    (4, "M4", 240),
    (5, "M5", 300),
    (6, "M6", 360),
    (10, "M10", 600),
    (12, "M12", 720),
    (15, "M15", 900),
    (20, "M20", 1200),
    (30, "M30", 1800),
    (16385, "H1", 3600),
    (16386, "H2", 7200),
    (16387, "H3", 10800),
    (16388, "H4", 14400),
    (16390, "H6", 21600),
    (16392, "H8", 28800),
    (16396, "H12", 43200),
    (16408, "D1", 86400),
    (32769, "W1", 604_800),
    (49153, "MN1", 2_592_000),
];

/// The EA's chart inputs, for the bridge: which timeframes and how many bars.
pub struct CandlePrefs {
    pub periods: Vec<(i32, &'static str, i64)>,
    pub before: i64,
    pub after: i64,
    /// Positions closed before this many days are skipped; 0 = all history.
    pub days: i64,
}

impl Default for CandlePrefs {
    fn default() -> Self {
        Self {
            periods: pick_periods(&["M1", "M5", "M15", "H1"]),
            before: 60,
            after: 30,
            days: 30,
        }
    }
}

/// The EA's `InpTf1..4` slots: repeats and blanks export nothing extra.
fn pick_periods(names: &[&str]) -> Vec<(i32, &'static str, i64)> {
    let mut seen = std::collections::HashSet::new();
    names
        .iter()
        .filter_map(|name| PERIODS.iter().find(|(_, n, _)| n == name).copied())
        .filter(|(code, _, _)| seen.insert(*code))
        .collect()
}

pub fn candle_prefs(conn: &rusqlite::Connection) -> CandlePrefs {
    let wanted = crate::settings::get_setting(conn, "mt5_timeframes");
    let names: Vec<&str> = wanted
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str())
        .collect();
    CandlePrefs {
        periods: pick_periods(&names),
        before: crate::settings::as_i64(&crate::settings::get_setting(conn, "mt5_candles_before"))
            .clamp(1, 1000),
        after: crate::settings::as_i64(&crate::settings::get_setting(conn, "mt5_candles_after"))
            .clamp(0, 1000),
        days: crate::settings::as_i64(&crate::settings::get_setting(conn, "mt5_sync_days"))
            .clamp(0, 3650),
    }
}

/// Unix seconds before which the bridge stops rebuilding charts and MFE/MAE.
/// `0` means all history.
fn depth_cutoff(days: i64, now: i64) -> i64 {
    if days > 0 {
        now - days * 86_400
    } else {
        0
    }
}

#[cfg(not(windows))]
pub fn spawn(_cfg: &Config) {}

#[cfg(not(windows))]
pub fn export_once(_cfg: &Config, _refresh_candles: bool) -> anyhow::Result<(i64, Vec<i64>)> {
    Ok((0, Vec::new()))
}

#[cfg(not(windows))]
pub fn status() -> serde_json::Value {
    serde_json::json!({"supported": false})
}

#[cfg(windows)]
mod imp {
    use std::collections::{BTreeSet, HashMap, HashSet};
    use std::fs;
    use std::io;
    use std::path::Path;
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use anyhow::{Context, Result};
    use mt5_rs::{AccountInfo, Mt5Client, TradeDeal, TradeOrder, TradePosition};
    use serde_json::{json, Value};

    use crate::config::Config;

    use super::CandlePrefs;

    const POLL: Duration = Duration::from_secs(5);
    const RETRY: Duration = Duration::from_secs(30);
    const FULL_EVERY_SECS: i64 = 60;
    /// A tick older than this says nothing about the server's clock.
    const LIVE_WINDOW_MS: i64 = 300_000;
    const EXCURSIONS_PER_PASS: usize = 200;
    const MAX_FAILS: u8 = 3;

    #[derive(Default)]
    struct State {
        client: Option<Mt5Client>,
        offset: i64,
        offset_known: bool,
        last_full: i64,
        fails: HashMap<i64, u8>,
        positions_body: String,
    }

    #[derive(Clone)]
    struct Closed {
        symbol: String,
        open: i64,
        close: i64,
        in_volume: f64,
        out_volume: f64,
        reversed: bool,
    }

    fn cell() -> &'static Mutex<Value> {
        static STATUS: OnceLock<Mutex<Value>> = OnceLock::new();
        STATUS.get_or_init(|| Mutex::new(json!({"supported": true, "running": false})))
    }

    pub fn status() -> Value {
        cell().lock().map(|v| v.clone()).unwrap_or(Value::Null)
    }

    fn set_status(value: Value) {
        if let Ok(mut guard) = cell().lock() {
            *guard = value;
        }
    }

    pub fn spawn(cfg: &Config) {
        let cfg = cfg.clone();        std::thread::spawn(move || {
            let mut state = State::default();
            let mut conn: Option<rusqlite::Connection> = None;
            loop {
                if conn.is_none() {
                    conn = crate::db::open(&cfg).ok();
                }
                let enabled = conn
                    .as_ref()
                    .map(|c| crate::settings::get_setting(c, "mt5_source").as_str() != Some("ea"))
                    .unwrap_or(false);
                if !enabled {
                    state.client = None;
                    std::thread::sleep(POLL);
                    continue;
                }
                if state.client.is_none() {
                    state.client = connect();
                    if state.client.is_none() {
                        set_status(json!({
                            "supported": true,
                            "running": false,
                            "message": "MT5 terminal not found",
                        }));
                        std::thread::sleep(RETRY);
                        continue;
                    }
                }
                let full = now_sec() - state.last_full >= FULL_EVERY_SECS;
                let prefs = conn.as_ref().map(super::candle_prefs).unwrap_or_default();
                match pass(&cfg, &mut state, full, &prefs, false) {
                    Ok(_) => {
                        if full {
                            state.last_full = now_sec();
                        }
                        set_status(json!({
                            "supported": true,
                            "running": true,
                            "offset": state.offset,
                            "last_pass": now_sec(),
                        }));
                    }
                    Err(err) => {
                        tracing::warn!("MT5 bridge: {err:#}");
                        set_status(json!({
                            "supported": true,
                            "running": false,
                            "message": format!("{err:#}"),
                        }));
                        state.client = None;
                    }
                }
                std::thread::sleep(POLL);
            }
        });
    }

    /// One full export, for `TradingJournalX.exe sync` and for a future standalone poller.
    /// With `refresh_candles`, the charts in the window are rewritten with the
    /// current timeframes and candle counts; returns the account and the
    /// positions whose charts were rewritten.
    pub fn export_once(cfg: &Config, refresh_candles: bool) -> Result<(i64, Vec<i64>)> {
        let mut state = State {
            client: Some(connect().context("MT5 terminal not found")?),
            ..State::default()
        };
        let prefs = crate::db::open(cfg).map(|c| super::candle_prefs(&c)).unwrap_or_default();
        pass(cfg, &mut state, true, &prefs, refresh_candles)
    }

    fn connect() -> Option<Mt5Client> {
        // The crate panics instead of answering nothing; that is the normal
        // no-terminal case, not a reason to kill the thread.
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let found = std::panic::catch_unwind(mt5_rs::discover_mt5_pipe).ok();
        std::panic::set_hook(previous);
        let mut client = Mt5Client::new();
        client.initialize(Some(&found?)).ok()?;
        Some(client)
    }

    fn pass(cfg: &Config, state: &mut State, full: bool, prefs: &CandlePrefs, refresh_candles: bool) -> Result<(i64, Vec<i64>)> {
        let client = state.client.as_ref().context("terminal not connected")?;
        let account = client.account_info()?;
        let login = account.login;
        let folder = super::folder(cfg);
        fs::create_dir_all(&folder)?;
        if !state.offset_known {
            if let Some(offset) = saved_offset(&folder, login) {
                state.offset = offset;
                state.offset_known = true;
            }
        }

        let positions = client.positions_get(None)?;
        let mut deals = Vec::new();
        let mut orders = Vec::new();
        if full {
            // A day of slack keeps the range from clipping the newest deals
            // while the offset is still unknown.
            let to = now_sec() + 86_400;
            deals = client.history_deals_get(0, to)?;
            orders = client.history_orders_get(0, to)?;
            if let Some(offset) = measure_offset(client, &positions, &deals) {
                state.offset = offset;
                state.offset_known = true;
            }
        }
        let offset = state.offset_known.then_some(state.offset);
        write_positions(&folder, login, &positions, &mut state.positions_body)?;
        write_stops(&folder, login, &positions, offset)?;
        if !full {
            return Ok((login, Vec::new()));
        }

        write_account(&folder, login, &account, offset)?;
        write_symbols(&folder, login, client, &deals, &positions)?;
        write_deals(&folder, login, &deals, &orders)?;
        let closed = closed_positions(&deals);
        let cutoff = super::depth_cutoff(prefs.days, now_sec());
        write_excursions(&folder, login, client, &closed, cutoff, &mut state.fails)?;
        let server_now = now_sec() + state.offset;
        let refreshed = write_candles(&folder, login, client, &closed, prefs, cutoff, refresh_candles, server_now);
        Ok((login, refreshed))
    }

    fn write_account(folder: &Path, login: i64, a: &AccountInfo, offset: Option<i64>) -> io::Result<()> {
        let mut body = json!({
            "ea_version": "bridge",
            "exported_at": now_sec(),
            "login": login,
            "name": a.name,
            "server": a.server,
            "company": a.company,
            "currency": a.currency,
            "leverage": a.leverage,
            "trade_mode": match a.trade_mode {
                0 => "demo",
                1 => "contest",
                2 => "real",
                _ => "",
            },
            "margin_mode": if a.margin_mode == 1 { "hedging" } else { "netting" },
            "balance": a.balance,
            "equity": a.equity,
        });
        // No offset until the terminal shows a fresh tick; the journal keeps its
        // last known value instead of reading server time as UTC.
        if let Some(offset) = offset {
            body["server_utc_offset"] = json!(offset);
        }
        write_atomic(&folder.join(format!("account_{login}.json")), &body.to_string())
    }

    fn write_symbols(
        folder: &Path,
        login: i64,
        client: &Mt5Client,
        deals: &[TradeDeal],
        positions: &[TradePosition],
    ) -> io::Result<()> {
        // The EA exports the symbols it traded, not the whole Market Watch.
        let mut names: BTreeSet<&str> = BTreeSet::new();
        for d in deals.iter().filter(|d| d.r#type == 0 || d.r#type == 1) {
            names.insert(d.symbol.as_str());
        }
        for p in positions {
            names.insert(p.symbol.as_str());
        }
        let mut items = Vec::new();
        for name in names {
            let Ok(Some(s)) = client.symbol_info(name) else {
                continue;
            };
            items.push(json!({
                "name": s.name,
                "description": s.description,
                "path": s.path,
                "digits": s.digits,
                "point": s.point,
                "tick_size": s.trade_tick_size,
                "tick_value": s.trade_tick_value,
                "contract_size": s.trade_contract_size,
                "base": s.currency_base,
                "profit_ccy": s.currency_profit,
            }));
        }
        let body = json!({"login": login, "exported_at": now_sec(), "symbols": items});
        write_atomic(&folder.join(format!("symbols_{login}.json")), &body.to_string())
    }

    fn write_deals(folder: &Path, login: i64, deals: &[TradeDeal], orders: &[TradeOrder]) -> io::Result<()> {
        // The pipe has no per-deal SL/TP. The entry order keeps the stop that was
        // set with it; a stop-out closes at the stop, so its price is the level.
        let order_stops: HashMap<i64, (f64, f64)> =
            orders.iter().map(|o| (o.ticket, (o.price_sl, o.price_tp))).collect();
        let items: Vec<Value> = deals
            .iter()
            .map(|d| {
                let (mut sl, mut tp) = (None, None);
                if d.entry == 0 {
                    if let Some((s, t)) = order_stops.get(&d.order) {
                        if *s != 0.0 {
                            sl = Some(*s);
                        }
                        if *t != 0.0 {
                            tp = Some(*t);
                        }
                    }
                } else if d.reason == 4 {
                    sl = Some(d.price);
                }
                json!({
                    "ticket": d.ticket,
                    "order": d.order,
                    "position_id": d.position_id,
                    "time": d.time,
                    "time_msc": d.time_msc,
                    "type": deal_type(d.r#type),
                    "entry": deal_entry(d.entry),
                    "symbol": d.symbol,
                    "volume": d.volume,
                    "price": d.price,
                    "sl": sl,
                    "tp": tp,
                    "commission": d.commission,
                    "fee": d.fee,
                    "swap": d.swap,
                    "profit": d.profit,
                    "reason": deal_reason(d.reason),
                    "magic": d.magic,
                    "comment": d.comment,
                })
            })
            .collect();
        let body = json!({"login": login, "exported_at": now_sec(), "deals": items});
        write_atomic(&folder.join(format!("deals_{login}.json")), &body.to_string())
    }

    fn write_positions(
        folder: &Path,
        login: i64,
        positions: &[TradePosition],
        last: &mut String,
    ) -> io::Result<()> {
        let items: Vec<Value> = positions
            .iter()
            .map(|p| {
                json!({
                    "position_id": position_id(p),
                    "symbol": p.symbol,
                    "type": if p.r#type == 0 { "POSITION_TYPE_BUY" } else { "POSITION_TYPE_SELL" },
                    "volume": p.volume,
                    "price_open": p.price_open,
                    "price_current": p.price_current,
                    "sl": p.price_sl,
                    "tp": p.price_tp,
                    "profit": p.profit,
                    "swap": p.swap,
                    "time_msc": p.time_msc,
                })
            })
            .collect();
        let items = json!(items).to_string();
        if items == *last {
            return Ok(());
        }
        let body = format!(
            "{{\"login\":{login},\"exported_at\":{},\"positions\":{items}}}",
            now_sec()
        );
        write_atomic(&folder.join(format!("positions_{login}.json")), &body)?;
        *last = items;
        Ok(())
    }

    /// The first stop seen on an open position, exactly what the EA's timer records.
    fn write_stops(folder: &Path, login: i64, positions: &[TradePosition], offset: Option<i64>) -> io::Result<()> {
        // Without the server clock the stamp would be wrong; the next pass catches it.
        let Some(offset) = offset else {
            return Ok(());
        };
        let path = folder.join(format!("stops_{login}.csv"));
        let known = read_ids(&path);
        let now = now_sec() + offset;
        let rows: Vec<String> = positions
            .iter()
            .filter(|p| p.price_sl != 0.0)
            .map(|p| (position_id(p), p.price_sl))
            .filter(|(id, _)| !known.contains(id))
            .map(|(id, sl)| format!("{id},{sl},{now}"))
            .collect();
        append_rows(&path, "position_id,first_sl,first_sl_time", &rows)
    }

    fn write_excursions(
        folder: &Path,
        login: i64,
        client: &Mt5Client,
        closed: &HashMap<i64, Closed>,
        cutoff: i64,
        fails: &mut HashMap<i64, u8>,
    ) -> io::Result<()> {
        let path = folder.join(format!("excursions_{login}.csv"));
        let known = read_ids(&path);
        let mut rows = Vec::new();
        let mut tried = 0;
        for (pid, pos) in closed {
            if pos.close < cutoff {
                continue;
            }
            if known.contains(pid) || fails.get(pid).copied().unwrap_or(0) >= MAX_FAILS {
                continue;
            }
            if tried >= EXCURSIONS_PER_PASS {
                break;
            }
            tried += 1;
            match client.copy_rates_range(&pos.symbol, 1, pos.open, pos.close) {
                Ok(rates) if !rates.is_empty() => {
                    let high = rates.iter().map(|r| r.high).fold(f64::MIN, f64::max);
                    let low = rates.iter().map(|r| r.low).fold(f64::MAX, f64::min);
                    rows.push(format!("{pid},{high},{low}"));
                }
                _ => {
                    *fails.entry(*pid).or_insert(0) += 1;
                }
            }
        }
        append_rows(&path, "position_id,high,low", &rows)
    }

    /// Charts already written for one position, whichever timeframe.
    fn remove_candle_files(folder: &Path, login: i64, pid: i64) {
        let prefix = format!("candles_{login}_{pid}_");
        let Ok(entries) = fs::read_dir(folder) else {
            return;
        };
        for path in entries.flatten().map(|e| e.path()) {
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.starts_with(&prefix) && name.ends_with(".json") {
                let _ = fs::remove_file(&path);
            }
        }
    }

    fn write_candles(
        folder: &Path,
        login: i64,
        client: &Mt5Client,
        closed: &HashMap<i64, Closed>,
        prefs: &CandlePrefs,
        cutoff: i64,
        refresh: bool,
        server_now: i64,
    ) -> Vec<i64> {
        let mut refreshed = Vec::new();
        for (pid, pos) in closed {
            if pos.close < cutoff {
                continue;
            }
            if refresh {
                // A timeframe removed from Settings must not survive as a stale file.
                remove_candle_files(folder, login, *pid);
            }
            let mut wrote = false;
            for &(code, name, step) in &prefs.periods {
                let path = folder.join(format!("candles_{login}_{pid}_{name}.json"));
                let to = pos.close + prefs.after * step;
                if !refresh && path.exists() && skip_existing_candle(&path, to, server_now) {
                    continue;
                }
                let from = pos.open - prefs.before * step;
                let Ok(rates) = client.copy_rates_range(&pos.symbol, code, from, to) else {
                    continue;
                };
                if rates.is_empty() {
                    continue;
                }
                let bars: Vec<Value> = rates
                    .iter()
                    .map(|r| json!([r.time, r.open, r.high, r.low, r.close]))
                    .collect();
                let body = json!({
                    "position_id": *pid,
                    "symbol": pos.symbol,
                    "period": name,
                    "exported_at": server_now,
                    "rates": bars,
                });
                wrote |= write_atomic(&path, &body.to_string()).is_ok();
            }
            if refresh && wrote {
                refreshed.push(*pid);
            }
        }
        refreshed
    }

    /// The server time a chart was written at; older files have no stamp.
    fn candle_exported_at(path: &Path) -> Option<i64> {
        let text = fs::read_to_string(path).ok()?;
        let body: Value = serde_json::from_str(&text).ok()?;
        body.get("exported_at").and_then(Value::as_i64)
    }

    /// True while an existing chart needs no rewrite: it was already written
    /// after its after-exit window closed, or that window is still open.
    fn skip_existing_candle(path: &Path, to: i64, server_now: i64) -> bool {
        match candle_exported_at(path) {
            Some(at) if at >= to => true,
            _ => server_now < to,
        }
    }

    /// Deals folded into positions the way the EA does it: partial closes count
    /// as one position, reversals are skipped, unfinished history is skipped.
    fn closed_positions(deals: &[TradeDeal]) -> HashMap<i64, Closed> {
        let mut order: Vec<&TradeDeal> = deals
            .iter()
            .filter(|d| d.position_id != 0 && (d.r#type == 0 || d.r#type == 1))
            .collect();
        order.sort_by_key(|d| (d.time_msc, d.ticket));
        let mut out: HashMap<i64, Closed> = HashMap::new();
        for d in order {
            let pos = out.entry(d.position_id).or_insert_with(|| Closed {
                symbol: d.symbol.clone(),
                open: d.time,
                close: 0,
                in_volume: 0.0,
                out_volume: 0.0,
                reversed: false,
            });
            match d.entry {
                0 => pos.in_volume += d.volume,
                1 | 3 => {
                    pos.out_volume += d.volume;
                    pos.close = d.time;
                }
                2 => pos.reversed = true,
                _ => {}
            }
        }
        out.retain(|_, p| !p.reversed && p.in_volume > 0.0 && p.out_volume + 1e-8 >= p.in_volume);
        out
    }

    /// Broker server time minus UTC, from a fresh tick: an open position, else
    /// any symbol traded recently, so a flat account still measures it.
    fn measure_offset(client: &Mt5Client, positions: &[TradePosition], deals: &[TradeDeal]) -> Option<i64> {
        let now = now_ms();
        let mut seen = HashSet::new();
        let symbols = positions
            .iter()
            .map(|p| p.symbol.as_str())
            .chain(deals.iter().rev().take(20).map(|d| d.symbol.as_str()));
        for symbol in symbols {
            if !seen.insert(symbol) {
                continue;
            }
            let Ok(Some(tick)) = client.symbol_info_tick(symbol) else {
                continue;
            };
            if tick.time_msc > 0 && (now - tick.time_msc).abs() <= LIVE_WINDOW_MS {
                let delta = (tick.time_msc - now) / 1000;
                return Some((delta as f64 / 900.0).round() as i64 * 900);
            }
        }
        None
    }

    /// The last offset written to the account file, so a weekend restart keeps
    /// it. Zero means the bridge could not read the clock and must measure again.
    fn saved_offset(folder: &Path, login: i64) -> Option<i64> {
        fs::read_to_string(folder.join(format!("account_{login}.json")))
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .and_then(|v| v.get("server_utc_offset").and_then(|v| v.as_i64()))
            .filter(|offset| *offset != 0)
    }

    fn position_id(p: &TradePosition) -> i64 {
        if p.identifier != 0 {
            p.identifier
        } else {
            p.ticket
        }
    }

    fn deal_type(value: i32) -> &'static str {
        match value {
            0 => "buy",
            1 => "sell",
            2 => "balance",
            3 => "credit",
            4 => "charge",
            5 => "correction",
            6 => "bonus",
            7 => "commission",
            8 => "commission_daily",
            9 => "commission_monthly",
            10 => "commission_agent",
            11 => "interest",
            12 => "buy_canceled",
            13 => "sell_canceled",
            14 => "dividend",
            15 => "dividend_franked",
            16 => "tax",
            _ => "other",
        }
    }

    fn deal_entry(value: i32) -> &'static str {
        match value {
            0 => "in",
            1 => "out",
            2 => "inout",
            3 => "out_by",
            _ => "",
        }
    }

    fn deal_reason(value: i32) -> &'static str {
        match value {
            0 => "client",
            1 => "mobile",
            2 => "web",
            3 => "expert",
            4 => "sl",
            5 => "tp",
            6 => "so",
            7 => "rollover",
            8 => "vmargin",
            9 => "split",
            _ => "",
        }
    }

    fn now_sec() -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0)
    }

    fn now_ms() -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0)
    }

    fn write_atomic(path: &Path, body: &str) -> io::Result<()> {
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, body)?;
        fs::rename(&tmp, path)
    }

    fn read_ids(path: &Path) -> HashSet<i64> {
        fs::read_to_string(path)
            .map(|text| {
                text.lines()
                    .skip(1)
                    .filter_map(|line| line.split(',').next()?.trim().parse().ok())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn append_rows(path: &Path, header: &str, rows: &[String]) -> io::Result<()> {
        if rows.is_empty() {
            return Ok(());
        }
        let mut body = fs::read_to_string(path).unwrap_or_else(|_| format!("{header}\r\n"));
        if !body.ends_with('\n') {
            body.push_str("\r\n");
        }
        for row in rows {
            body.push_str(row);
            body.push_str("\r\n");
        }
        write_atomic(path, &body)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn deal(ticket: i64, position: i64, entry: i32, volume: f64, time: i64) -> TradeDeal {
            TradeDeal {
                ticket,
                order: ticket,
                time,
                time_msc: time * 1000,
                r#type: 0,
                entry,
                magic: 0,
                position_id: position,
                reason: 0,
                volume,
                price: 1.1,
                commission: 0.0,
                swap: 0.0,
                profit: 0.0,
                fee: 0.0,
                symbol: "EURUSD".into(),
                comment: String::new(),
                external_id: String::new(),
            }
        }

        #[test]
        fn pipe_enums_become_the_ea_names() {
            assert_eq!(deal_type(0), "buy");
            assert_eq!(deal_type(2), "balance");
            assert_eq!(deal_entry(3), "out_by");
            assert_eq!(deal_reason(4), "sl");
            assert_eq!(deal_reason(99), "");
        }

        #[test]
        fn partial_closes_make_one_position_and_reversals_are_skipped() {
            let deals = vec![
                deal(1, 10, 0, 0.5, 100),
                deal(2, 10, 0, 0.5, 110),
                deal(3, 10, 1, 0.4, 120),
                deal(4, 10, 1, 0.6, 130),
                deal(5, 11, 2, 1.0, 140),
            ];
            let closed = closed_positions(&deals);
            let pos = closed.get(&10).expect("partial closes close the position");
            assert_eq!(pos.open, 100);
            assert_eq!(pos.close, 130);
            assert_eq!(pos.in_volume, 1.0);
            assert!(!closed.contains_key(&11), "a reversal has no single open/close pair");
        }

        #[test]
        fn refreshing_a_position_drops_all_its_timeframes() {
            let dir = std::env::temp_dir().join(format!("tj-candles-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            for name in ["candles_7_42_M5.json", "candles_7_42_H1.json", "candles_7_43_M5.json"] {
                fs::write(dir.join(name), "{}").unwrap();
            }

            remove_candle_files(&dir, 7, 42);
            let left: Vec<String> = fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .map(|e| e.file_name().to_string_lossy().to_string())
                .collect();
            assert_eq!(left, vec!["candles_7_43_M5.json"], "other positions keep their charts");
            let _ = fs::remove_dir_all(&dir);
        }

        #[test]
        fn a_chart_is_rewritten_once_its_after_window_closes() {
            let dir = std::env::temp_dir().join(format!("tj-candle-stamp-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            let path = dir.join("candles_7_42_M5.json");
            fs::write(&path, json!({"exported_at": 100, "rates": []}).to_string()).unwrap();

            assert!(skip_existing_candle(&path, 200, 150), "the window is still open");
            assert!(!skip_existing_candle(&path, 200, 250), "the window closed, so refill it");

            fs::write(&path, json!({"exported_at": 260, "rates": []}).to_string()).unwrap();
            assert!(skip_existing_candle(&path, 200, 300), "a chart written after the window is final");
            let _ = fs::remove_dir_all(&dir);
        }
    }
}

#[cfg(windows)]
pub use imp::{export_once, spawn, status};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bridge_exports_the_chosen_timeframes_and_window() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("schema.sql")).unwrap();
        let all = candle_prefs(&conn);
        assert_eq!(all.periods.len(), 4, "the defaults match the EA");
        assert_eq!((all.before, all.after), (60, 30));
        assert_eq!(all.days, 30, "the bridge matches the EA's InpCandleDays");

        conn.execute_batch(
            "INSERT INTO settings (key, value) VALUES
             ('mt5_timeframes', '[\"M5\",\"H1\",\"M5\",\"\"]'),
             ('mt5_candles_before', '10'),
             ('mt5_candles_after', '0'),
             ('mt5_sync_days', '0');",
        )
        .unwrap();
        let picked = candle_prefs(&conn);
        let names: Vec<&str> = picked.periods.iter().map(|(_, name, _)| *name).collect();
        assert_eq!(names, vec!["M5", "H1"], "repeats and blanks export one chart");
        assert_eq!(picked.before, 10);
        assert_eq!(picked.after, 0);
        assert_eq!(picked.days, 0, "0 keeps all history");
    }

    #[test]
    fn zero_depth_keeps_every_closed_position() {
        assert_eq!(depth_cutoff(0, 1_000_000), 0);
        assert_eq!(depth_cutoff(30, 1_000_000), 1_000_000 - 30 * 86_400);
        assert_eq!(depth_cutoff(3650, 1_000_000), 1_000_000 - 3650 * 86_400);
    }
}
