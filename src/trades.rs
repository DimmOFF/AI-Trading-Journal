//! Querying, serialising and manually logging trades.

use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, Utc};
use chrono_tz::Tz;
use rusqlite::types::Value as SqlValue;
use rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Value};

use crate::analytics::{rows_from_trades, TradeRow};
use crate::instruments::canonical_symbol;
use crate::model::{Journal, Symbol, Trade, TRADE_SELECT};
use crate::settings::{get_setting, session_for_time};
use crate::util::{db_dt, iso, local_midnight, local_to_utc, now, parse_dt, round_n};

pub fn get_tz(conn: &Connection) -> Tz {
    get_setting(conn, "display_timezone")
        .as_str()
        .and_then(|name| name.parse::<Tz>().ok())
        .unwrap_or(chrono_tz::UTC)
}

pub fn local_day_start(d: NaiveDate, tz: Tz) -> DateTime<Utc> {
    local_midnight(d, tz)
}

/// ISO string or datetime; naive values are read in the display timezone.
pub fn parse_local_datetime(value: Option<&str>, tz: Tz) -> Option<DateTime<Utc>> {
    let s = value?.trim();
    if s.is_empty() {
        return None;
    }
    let normalized = s.replace('Z', "+00:00");
    if let Ok(dt) = DateTime::parse_from_rfc3339(&normalized) {
        return Some(dt.with_timezone(&Utc));
    }
    for fmt in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%dT%H:%M", "%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%d %H:%M"] {
        if let Ok(naive) = NaiveDateTime::parse_from_str(s, fmt) {
            return Some(local_to_utc(tz, naive));
        }
    }
    if let Ok(d) = NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        return d.and_hms_opt(0, 0, 0).map(|n| local_to_utc(tz, n));
    }
    None
}

pub fn normalise_direction(value: &str) -> Result<&'static str, String> {
    match value.trim().to_lowercase().as_str() {
        "buy" | "long" | "b" | "l" => Ok("long"),
        "sell" | "short" | "s" => Ok("short"),
        _ => Err(format!("direction must be long/buy or short/sell, got '{value}'")),
    }
}

#[derive(Clone, Debug, Default)]
pub struct TradeFilter {
    pub date_from: Option<NaiveDate>,
    pub date_to: Option<NaiveDate>,
    pub instrument: Option<String>,
    pub direction: Option<String>,
    pub status: Option<String>,
    pub outcome: Option<String>,
    pub setup: Option<String>,
    pub emotion: Option<String>,
    pub mistake: Option<String>,
    pub source: Option<String>,
    pub session: Option<String>,
    pub weekday: Option<u32>,
    pub hour: Option<u32>,
    pub account_ids: Option<Vec<i64>>,
    pub search: Option<String>,
}

fn text(value: impl Into<String>) -> SqlValue {
    SqlValue::Text(value.into())
}

/// `AND <col> IN (...)` for an account scope. `None` means every account; an
/// empty scope matches none, so a stale selection never falls back to all.
pub fn account_clause(col: &str, ids: Option<&[i64]>) -> (String, Vec<SqlValue>) {
    match ids {
        None => (String::new(), Vec::new()),
        Some([]) => (" AND 0".to_string(), Vec::new()),
        Some(ids) => {
            let marks = vec!["?"; ids.len()].join(", ");
            (
                format!(" AND {col} IN ({marks})"),
                ids.iter().map(|id| SqlValue::Integer(*id)).collect(),
            )
        }
    }
}

fn where_clause(f: &TradeFilter, tz: Tz) -> Result<(String, Vec<SqlValue>), String> {
    let mut clauses: Vec<String> = Vec::new();
    let mut params: Vec<SqlValue> = Vec::new();
    macro_rules! push {
        ($clause:expr, $value:expr) => {{
            clauses.push($clause.to_string());
            params.push($value);
        }};
    }
    let when = "COALESCE(t.close_time, t.open_time)";
    if let Some(from) = f.date_from {
        push!(format!("{when} >= ?"), text(db_dt(&local_day_start(from, tz))));
    }
    if let Some(to) = f.date_to {
        let next = to.succ_opt().unwrap_or(to);
        push!(format!("{when} < ?"), text(db_dt(&local_day_start(next, tz))));
    }
    if let Some(instrument) = f.instrument.as_deref().filter(|s| !s.is_empty()) {
        push!("t.instrument = ?", text(canonical_symbol(instrument)));
    }
    if let Some(direction) = f.direction.as_deref().filter(|s| !s.is_empty()) {
        push!("t.direction = ?", text(normalise_direction(direction)?));
    }
    if let Some(status) = f.status.as_deref().filter(|s| !s.is_empty()) {
        push!("t.status = ?", text(status));
    }
    match f.outcome.as_deref() {
        Some("win") => clauses.push("t.net_pnl > 0".into()),
        Some("loss") => clauses.push("t.net_pnl < 0".into()),
        Some("breakeven") => clauses.push("t.net_pnl = 0".into()),
        _ => {}
    }
    if let Some(source) = f.source.as_deref().filter(|s| !s.is_empty()) {
        push!("t.source = ?", text(source));
    }
    if let Some(session) = f.session.as_deref().filter(|s| !s.is_empty()) {
        push!("t.session = ?", text(session));
    }
    if let Some(weekday) = f.weekday {
        // %w is Sunday=0; the journal counts Monday=0 like the heatmap.
        clauses.push("(CAST(strftime('%w', tj_local(t.open_time, ?)) AS INTEGER) + 6) % 7 = ?".into());
        params.push(text(tz.name()));
        params.push(SqlValue::Integer(i64::from(weekday)));
    }
    if let Some(hour) = f.hour {
        clauses.push("CAST(strftime('%H', tj_local(t.open_time, ?)) AS INTEGER) = ?".into());
        params.push(text(tz.name()));
        params.push(SqlValue::Integer(i64::from(hour)));
    }
    if let Some(ids) = f.account_ids.as_deref() {
        let (clause, values) = account_clause("t.account_id", Some(ids));
        clauses.push(clause.trim_start_matches(" AND ").to_string());
        params.extend(values);
    }
    if let Some(setup) = f.setup.as_deref().filter(|s| !s.is_empty()) {
        push!("LOWER(j.setup) = ?", text(setup.to_lowercase()));
    }
    if let Some(emotion) = f.emotion.as_deref().filter(|s| !s.is_empty()) {
        push!("CAST(j.emotions AS TEXT) LIKE ?", text(format!("%\"{emotion}\"%")));
    }
    if let Some(mistake) = f.mistake.as_deref().filter(|s| !s.is_empty()) {
        push!("CAST(j.mistakes AS TEXT) LIKE ?", text(format!("%\"{mistake}\"%")));
    }
    if let Some(search) = f.search.as_deref().filter(|s| !s.is_empty()) {
        let like = format!("%{search}%");
        clauses.push("(j.notes LIKE ? OR t.symbol LIKE ? OR j.setup LIKE ?)".into());
        params.push(text(like.clone()));
        params.push(text(like.clone()));
        params.push(text(like));
    }
    let sql = if clauses.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", clauses.join(" AND "))
    };
    Ok((sql, params))
}

pub fn query_trades(
    conn: &Connection,
    f: &TradeFilter,
    sort: &str,
    limit: Option<i64>,
    offset: i64,
) -> Result<(Vec<Trade>, i64), String> {
    let tz = get_tz(conn);
    let (where_sql, params) = where_clause(f, tz)?;
    let total: i64 = conn
        .query_row(
            &format!(
                "SELECT COUNT(*) FROM trades t LEFT JOIN trade_journal j ON j.trade_id = t.id{where_sql}"
            ),
            rusqlite::params_from_iter(params.iter()),
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;

    let desc = sort.starts_with('-');
    let key = sort.trim_start_matches('-');
    let col = match key {
        "open_time" => "t.open_time",
        "instrument" => "t.instrument",
        "net_pnl" => "t.net_pnl",
        "r_multiple" => "t.r_multiple",
        "volume" => "t.volume",
        "holding" => "t.holding_seconds",
        _ => "COALESCE(t.close_time, t.open_time)",
    };
    let dir = if desc { "DESC" } else { "ASC" };
    let mut sql = format!("{TRADE_SELECT}{where_sql} ORDER BY {col} {dir}, t.id {dir}");
    if let Some(limit) = limit.filter(|n| *n != 0) {
        sql.push_str(&format!(" LIMIT {limit} OFFSET {offset}"));
    }
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(params.iter()), crate::model::trade_from_row)
        .map_err(|e| e.to_string())?;
    let trades: Vec<Trade> = rows.filter_map(|r| r.ok()).collect();
    Ok((trades, total))
}

pub fn load_rows(conn: &Connection, f: Option<&TradeFilter>) -> Result<Vec<TradeRow>, String> {
    let mut f = f.cloned().unwrap_or_default();
    f.status = Some("closed".into());
    let (trades, _) = query_trades(conn, &f, "time", None, 0)?;
    Ok(rows_from_trades(&trades))
}

pub fn journal_dict(j: Option<&Journal>, tz: Tz) -> Value {
    json!({
        "setup": j.and_then(|j| j.setup.clone()),
        "emotions": j.map(|j| j.emotions.clone()).unwrap_or_default(),
        "mistakes": j.map(|j| j.mistakes.clone()).unwrap_or_default(),
        "notes": j.and_then(|j| j.notes.clone()),
        "rating": j.and_then(|j| j.rating),
        "followed_plan": j.and_then(|j| j.followed_plan),
        "ai_feedback": j.and_then(|j| j.ai_feedback.clone()),
        "ai_feedback_at": j.and_then(|j| j.ai_feedback_at.map(|d| iso(d, tz))),
    })
}

fn screenshot_count(conn: &Connection, trade_id: i64) -> i64 {
    conn.query_row("SELECT COUNT(*) FROM screenshots WHERE trade_id = ?1", [trade_id], |r| r.get(0))
        .unwrap_or(0)
}

pub fn trade_to_dict(conn: &Connection, t: &Trade, tz: Tz, detail: bool) -> Result<Value, String> {
    let mut d = json!({
        "id": t.id,
        "account_id": t.account_id,
        "source": t.source,
        "symbol": t.symbol,
        "instrument": t.instrument,
        "direction": t.direction,
        "status": t.status,
        "volume": t.volume,
        "open_time": iso(t.open_time, tz),
        "close_time": t.close_time.map(|d| iso(d, tz)),
        "entry_price": t.entry_price,
        "exit_price": t.exit_price.map(|v| round_n(v, 6)),
        "initial_sl": t.initial_sl,
        "initial_tp": t.initial_tp,
        "final_sl": t.final_sl,
        "final_tp": t.final_tp,
        "risk_sl": t.risk_sl,
        "sl_source": t.sl_source,
        "sl_delay_seconds": t.sl_delay_seconds,
        "close_reason": t.close_reason,
        "commission": t.commission,
        "swap": t.swap,
        "gross_pnl": t.gross_pnl,
        "net_pnl": t.net_pnl,
        "floating_pnl": t.floating_pnl,
        "r_multiple": t.r_multiple.map(|v| round_n(v, 2)),
        "points": t.points.map(|v| round_n(v, 1)),
        "mfe_points": t.mfe_points.map(|v| round_n(v, 1)),
        "mae_points": t.mae_points.map(|v| round_n(v, 1)),
        "holding_seconds": t.holding_seconds,
        "session": t.session,
        "journal": journal_dict(t.journal.as_ref(), tz),
        "screenshot_count": screenshot_count(conn, t.id),
    });
    if detail {
        let shots = screenshots_for(conn, t.id);
        d["screenshots"] = Value::Array(
            shots
                .iter()
                .map(|s| {
                    json!({
                        "id": s.id,
                        "url": format!("/screenshots/{}", s.filename),
                        "caption": s.caption,
                        "created_at": iso(s.created_at, tz),
                    })
                })
                .collect(),
        );
        let account = conn
            .query_row("SELECT name, currency, login FROM accounts WHERE id = ?1", [t.account_id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?))
            })
            .optional()
            .ok()
            .flatten();
        d["account"] = match account {
            Some((name, currency, login)) => json!({"id": t.account_id, "name": name, "currency": currency, "login": login}),
            None => Value::Null,
        };
        d["deals"] = Value::Array(match t.position_id {
            Some(position_id) => deals_for(conn, t.account_id, position_id, tz),
            None => vec![],
        });
    }
    Ok(d)
}

pub fn screenshots_for(conn: &Connection, trade_id: i64) -> Vec<crate::model::Screenshot> {
    let Ok(mut stmt) = conn.prepare("SELECT * FROM screenshots WHERE trade_id = ?1 ORDER BY id") else {
        return vec![];
    };
    let rows = stmt.query_map([trade_id], crate::model::Screenshot::from_row);
    rows.map(|r| r.flatten().collect()).unwrap_or_default()
}

fn deals_for(conn: &Connection, account_id: i64, position_id: i64, tz: Tz) -> Vec<Value> {
    let Ok(mut stmt) = conn.prepare(
        "SELECT * FROM deals WHERE account_id = ?1 AND position_id = ?2 ORDER BY time_msc, ticket",
    ) else {
        return vec![];
    };
    let rows = stmt.query_map([account_id, position_id], crate::model::Deal::from_row);
    rows.map(|rows| {
        rows.flatten()
            .map(|x| {
                json!({
                    "ticket": x.ticket,
                    "time": iso(x.time, tz),
                    "type": x.r#type,
                    "entry": x.entry,
                    "volume": x.volume,
                    "price": x.price,
                    "sl": x.sl,
                    "tp": x.tp,
                    "profit": x.profit,
                    "commission": x.commission + x.fee,
                    "swap": x.swap,
                    "reason": x.reason,
                })
            })
            .collect()
    })
    .unwrap_or_default()
}

pub fn find_symbol_spec(conn: &Connection, instrument: &str) -> Option<Symbol> {
    conn.query_row(
        "SELECT * FROM symbols WHERE canonical = ?1 LIMIT 1",
        [canonical_symbol(instrument)],
        Symbol::from_row,
    )
    .optional()
    .ok()
    .flatten()
}

#[derive(Clone, Debug, Default)]
pub struct ManualTrade {
    pub symbol: String,
    pub direction: String,
    pub entry_price: f64,
    pub exit_price: Option<f64>,
    pub volume: Option<f64>,
    pub open_time: Option<String>,
    pub close_time: Option<String>,
    pub stop_loss: Option<f64>,
    pub take_profit: Option<f64>,
    pub pnl: Option<f64>,
    pub commission: f64,
}

/// Derived values shared by logging and correcting a manual trade.
struct ManualFields {
    instrument: String,
    side: &'static str,
    opened_at: DateTime<Utc>,
    closed_at: Option<DateTime<Utc>>,
    pnl: Option<f64>,
    net: f64,
    points: Option<f64>,
    r_multiple: Option<f64>,
    holding_seconds: Option<i64>,
    session: Option<String>,
    warnings: Vec<String>,
}

fn manual_fields(conn: &Connection, input: &ManualTrade) -> Result<ManualFields, String> {
    let tz = get_tz(conn);
    let mut warnings: Vec<String> = Vec::new();
    let side = normalise_direction(&input.direction)?;
    let sign = if side == "long" { 1.0 } else { -1.0 };
    let instrument = canonical_symbol(&input.symbol);
    let closed = input.exit_price.is_some() || input.pnl.is_some();
    let current = now();
    let mut opened = parse_local_datetime(input.open_time.as_deref(), tz);
    let mut closed_at = if closed {
        parse_local_datetime(input.close_time.as_deref(), tz)
    } else {
        None
    };
    let duration_known = opened.is_some() && closed_at.is_some();
    if closed && closed_at.is_none() {
        closed_at = Some(opened.unwrap_or(current));
        warnings.push(
            "Close time not given; using the open time. Tell me when you closed it to fix holding time."
                .into(),
        );
    }
    opened = opened.or(closed_at).or(Some(current));

    let spec = find_symbol_spec(conn, &instrument);
    let mut pnl = input.pnl;
    if pnl.is_none() && input.exit_price.is_some() && input.volume.unwrap_or(0.0) != 0.0 {
        if let Some(spec) = &spec {
            if let (Some(tick_size), Some(tick_value)) = (spec.tick_size, spec.tick_value) {
                if tick_size != 0.0 && tick_value != 0.0 {
                    pnl = Some(
                        (input.exit_price.unwrap() - input.entry_price) * sign / tick_size * tick_value
                            * input.volume.unwrap(),
                    );
                    warnings.push(
                        "P&L estimated from your broker's tick value; tell me the exact figure to override it."
                            .into(),
                    );
                }
            }
        }
    }
    if closed && pnl.is_none() {
        warnings.push(
            "P&L unknown — give the money result (or the lot size) so stats stay accurate.".into(),
        );
    }

    let mut points = None;
    let mut r_mult = None;
    if let Some(exit_price) = input.exit_price {
        let movement = (exit_price - input.entry_price) * sign;
        if let Some(point) = spec.as_ref().and_then(|s| s.point).filter(|p| *p != 0.0) {
            points = Some(movement / point);
        }
        if let Some(stop_loss) = input.stop_loss.filter(|s| *s != 0.0) {
            let risk = (input.entry_price - stop_loss).abs();
            if risk > 0.0 {
                r_mult = Some(movement / risk);
            }
        }
    }

    let opened_at = opened.unwrap();
    let dupe = conn
        .query_row(
            "SELECT id, instrument, direction, open_time FROM trades
             WHERE source = 'mt5' AND instrument = ?1 AND direction = ?2 AND open_time BETWEEN ?3 AND ?4
             LIMIT 1",
            rusqlite::params![
                instrument,
                side,
                db_dt(&(opened_at - Duration::minutes(10))),
                db_dt(&(opened_at + Duration::minutes(10)))
            ],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            },
        )
        .optional()
        .ok()
        .flatten();
    if let Some((id, dupe_instrument, dupe_direction, open_time)) = dupe {
        let opened_iso = parse_dt(&open_time).map(|d| iso(d, tz)).unwrap_or(open_time);
        warnings.push(format!(
            "MT5 trade #{id} looks like the same trade ({dupe_instrument} {dupe_direction} opened {opened_iso}). If so, delete this one and annotate #{id} instead."
        ));
    }

    let holding_seconds = if closed_at.is_some() && duration_known {
        closed_at.map(|d| (d - opened_at).num_seconds())
    } else {
        None
    };
    let session = session_for_time(&opened_at, &get_setting(conn, "sessions"));
    Ok(ManualFields {
        instrument,
        side,
        opened_at,
        closed_at,
        pnl,
        net: round_n(pnl.unwrap_or(0.0) + input.commission, 2),
        points,
        r_multiple: r_mult,
        holding_seconds,
        session,
        warnings,
    })
}

pub fn log_manual_trade(conn: &Connection, input: &ManualTrade) -> Result<(Trade, Vec<String>), String> {
    let f = manual_fields(conn, input)?;
    let closed = f.closed_at.is_some();
    let account_id = crate::db::manual_account(conn).map_err(|e| e.to_string())?;
    let created = db_dt(&now());
    conn.execute(
        "INSERT INTO trades (account_id, source, position_id, leg, symbol, instrument, direction, status, volume,
            open_time, close_time, entry_price, exit_price, initial_sl, initial_tp, final_sl, final_tp,
            risk_sl, sl_source, sl_delay_seconds, close_reason, commission, swap, gross_pnl, net_pnl,
            floating_pnl, r_multiple, points, mfe_points, mae_points, holding_seconds, session, created_at, updated_at)
         VALUES (?1, 'manual', NULL, 0, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?11, ?12,
            ?11, ?13, NULL, ?14, ?15, 0.0, ?16, ?17, NULL, ?18, ?19, NULL, NULL, ?20, ?21, ?22, ?22)",
        rusqlite::params![
            account_id,
            input.symbol.to_uppercase(),
            f.instrument,
            f.side,
            if closed { "closed" } else { "open" },
            input.volume.unwrap_or(0.0),
            db_dt(&f.opened_at),
            f.closed_at.map(|d| db_dt(&d)),
            input.entry_price,
            input.exit_price,
            input.stop_loss,
            input.take_profit,
            if input.stop_loss.filter(|s| *s != 0.0).is_some() { Some("entry") } else { None },
            if closed { Some("manual") } else { None },
            input.commission,
            round_n(f.pnl.unwrap_or(0.0), 2),
            f.net,
            f.r_multiple,
            f.points,
            f.holding_seconds,
            f.session,
            created,
        ],
    )
    .map_err(|e| e.to_string())?;
    let id = conn.last_insert_rowid();
    let trade = conn
        .query_row(&format!("{TRADE_SELECT} WHERE t.id = ?1"), [id], crate::model::trade_from_row)
        .map_err(|e| e.to_string())?;
    Ok((trade, f.warnings))
}

/// Correct a manually logged trade; MT5 rows mirror the account and stay read-only.
pub fn update_manual_trade(
    conn: &Connection,
    id: i64,
    input: &ManualTrade,
) -> Result<(Trade, Vec<String>), String> {
    let source: Option<String> = conn
        .query_row("SELECT source FROM trades WHERE id = ?1", [id], |r| r.get(0))
        .optional()
        .map_err(|e| e.to_string())?;
    match source.as_deref() {
        None => return Err("Trade not found".into()),
        Some("manual") => {}
        Some(_) => {
            return Err("MT5 trades mirror your account history and can't be edited.".into());
        }
    }
    let f = manual_fields(conn, input)?;
    let closed = f.closed_at.is_some();
    conn.execute(
        "UPDATE trades SET symbol = ?2, instrument = ?3, direction = ?4, status = ?5, volume = ?6,
            open_time = ?7, close_time = ?8, entry_price = ?9, exit_price = ?10, initial_sl = ?11,
            initial_tp = ?12, final_sl = ?11, final_tp = ?12, risk_sl = ?11, sl_source = ?13,
            close_reason = ?14, commission = ?15, gross_pnl = ?16, net_pnl = ?17, r_multiple = ?18,
            points = ?19, holding_seconds = ?20, session = ?21, updated_at = ?22
         WHERE id = ?1",
        rusqlite::params![
            id,
            input.symbol.to_uppercase(),
            f.instrument,
            f.side,
            if closed { "closed" } else { "open" },
            input.volume.unwrap_or(0.0),
            db_dt(&f.opened_at),
            f.closed_at.map(|d| db_dt(&d)),
            input.entry_price,
            input.exit_price,
            input.stop_loss,
            input.take_profit,
            if input.stop_loss.filter(|s| *s != 0.0).is_some() { Some("entry") } else { None },
            if closed { Some("manual") } else { None },
            input.commission,
            round_n(f.pnl.unwrap_or(0.0), 2),
            f.net,
            f.r_multiple,
            f.points,
            f.holding_seconds,
            f.session,
            db_dt(&now()),
        ],
    )
    .map_err(|e| e.to_string())?;
    let trade = conn
        .query_row(&format!("{TRADE_SELECT} WHERE t.id = ?1"), [id], crate::model::trade_from_row)
        .map_err(|e| e.to_string())?;
    Ok((trade, f.warnings))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("schema.sql")).unwrap();
        conn
    }

    fn input(pnl: f64) -> ManualTrade {
        ManualTrade {
            symbol: "EURUSD".into(),
            direction: "long".into(),
            entry_price: 100.0,
            exit_price: Some(110.0),
            volume: Some(1.0),
            open_time: Some("2026-01-05T10:00:00".into()),
            close_time: Some("2026-01-05T12:00:00".into()),
            stop_loss: Some(95.0),
            take_profit: None,
            pnl: Some(pnl),
            commission: -1.0,
        }
    }

    #[test]
    fn editing_a_manual_trade_recomputes_its_result() {
        let conn = conn();
        let (trade, _) = log_manual_trade(&conn, &input(100.0)).unwrap();
        assert_eq!(trade.net_pnl, 99.0);

        let (updated, _) = update_manual_trade(&conn, trade.id, &input(-40.0)).unwrap();
        assert_eq!(updated.gross_pnl, -40.0);
        assert_eq!(updated.net_pnl, -41.0);
        assert_eq!(updated.r_multiple, Some(2.0));
        assert_eq!(updated.holding_seconds, Some(7200));
        assert_eq!(updated.status, "closed");
    }

    #[test]
    fn mt5_trades_stay_read_only() {
        let conn = conn();
        let account = crate::db::manual_account(&conn).unwrap();
        conn.execute(
            "INSERT INTO trades (account_id, source, leg, symbol, instrument, direction, status, volume,
                open_time, entry_price, commission, swap, gross_pnl, net_pnl, created_at, updated_at)
             VALUES (?1, 'mt5', 0, 'EURUSD', 'EURUSD', 'long', 'closed', 1, '2026-01-05 10:00:00', 1, 0, 0, 0, 0,
                '2026-01-05 10:00:00', '2026-01-05 10:00:00')",
            [account],
        )
        .unwrap();
        let id = conn.last_insert_rowid();
        let err = update_manual_trade(&conn, id, &input(5.0)).unwrap_err();
        assert!(err.contains("can't be edited"), "{err}");
    }

    #[test]
    fn weekday_and_hour_filter_in_the_display_timezone() {
        let conn = conn();
        crate::db::register_functions(&conn).unwrap();
        conn.execute(
            "INSERT INTO settings (key, value) VALUES ('display_timezone', '\"Europe/Berlin\"')",
            [],
        )
        .unwrap();
        let account = crate::db::manual_account(&conn).unwrap();
        // January in Berlin is UTC+1: 08:30 UTC is 09:30 local.
        for open in [
            "2026-01-05 08:30:00", // Monday 09:30
            "2026-01-06 08:30:00", // Tuesday 09:30
            "2026-01-05 12:00:00", // Monday 13:00
        ] {
            conn.execute(
                "INSERT INTO trades (account_id, source, leg, symbol, instrument, direction, status, volume,
                    open_time, entry_price, commission, swap, gross_pnl, net_pnl, created_at, updated_at)
                 VALUES (?1, 'mt5', 0, 'EURUSD', 'EURUSD', 'long', 'closed', 1, ?2, 1, 0, 0, 0, 0, ?2, ?2)",
                rusqlite::params![account, open],
            )
            .unwrap();
        }
        let count = |weekday: Option<u32>, hour: Option<u32>| {
            let f = TradeFilter { weekday, hour, ..Default::default() };
            query_trades(&conn, &f, "time", None, 0).unwrap().1
        };
        assert_eq!(count(Some(0), Some(9)), 1, "Monday 09:00 local only");
        assert_eq!(count(Some(1), Some(9)), 1, "Tuesday 09:00 local only");
        assert_eq!(count(Some(0), Some(13)), 1, "Monday 13:00 local only");
        assert_eq!(count(Some(0), None), 2);
        assert_eq!(count(None, Some(9)), 2);
        assert_eq!(count(None, None), 3);
    }

    #[test]
    fn an_account_group_scope_matches_every_account_in_it() {
        let conn = conn();
        let a = crate::db::manual_account(&conn).unwrap();
        let b = conn
            .execute(
                "INSERT INTO accounts (source, login, server, name, currency, utc_offset_sec, created_at)
                 VALUES ('mt5', '2', 'S', 'Two', 'USD', 0, ?1)",
                [db_dt(&now())],
            )
            .map(|_| conn.last_insert_rowid())
            .unwrap();
        for account in [a, b] {
            conn.execute(
                "INSERT INTO trades (account_id, source, leg, symbol, instrument, direction, status, volume,
                    open_time, entry_price, commission, swap, gross_pnl, net_pnl, created_at, updated_at)
                 VALUES (?1, 'mt5', 0, 'EURUSD', 'EURUSD', 'long', 'closed', 1, ?2, 1, 0, 0, 0, 0, ?2, ?2)",
                rusqlite::params![account, "2026-01-05 10:00:00"],
            )
            .unwrap();
        }
        let count = |ids: Option<Vec<i64>>| {
            let f = TradeFilter { account_ids: ids, ..Default::default() };
            query_trades(&conn, &f, "time", None, 0).unwrap().1
        };
        assert_eq!(count(Some(vec![a, b])), 2);
        assert_eq!(count(Some(vec![a])), 1);
        assert_eq!(count(Some(vec![])), 0, "an empty scope matches nothing");
        assert_eq!(count(None), 2);
    }
}
