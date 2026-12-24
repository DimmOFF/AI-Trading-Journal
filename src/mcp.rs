//! MCP server on stdio: lets Claude log, annotate, query and coach from the journal.
//!
//! Tools that read trades first sync new MT5 fills (at most once every
//! `sync_throttle_seconds`), so answers include the latest fills even when the
//! web app is not running.

use std::io::{self, BufRead, Write};

use base64::Engine as _;
use chrono::{Datelike, Duration, NaiveDate};
use chrono_tz::Tz;
use rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Map, Value};

use crate::accounts::account_overview;
use crate::analytics::{group_stats, summarize, GROUPINGS};
use crate::behavior::detect;
use crate::coaching::{coaching_context, instrument_breakdown, resolve_period};
use crate::config::Config;
use crate::db;
use crate::ingest;
use crate::journal::{
    day_note_dict, day_notes_between, get_day_note, list_tags, set_ai_feedback, update_journal, upsert_day_note,
};
use crate::model::{Trade, TRADE_SELECT};
use crate::reports::save_report;
use crate::settings::{get_all_settings, update_settings};
use crate::trades::{
    get_tz, load_rows, log_manual_trade, query_trades, screenshots_for, trade_to_dict, ManualTrade, TradeFilter,
};
use crate::util::{db_date, round_n, today};

const INSTRUCTIONS: &str = "\
This is the user's personal trading journal. Trades from their MetaTrader 5 account arrive automatically;
they can also dictate trades that happened elsewhere.

How to help:
- When the user describes a trade that MT5 already has (most of them), do NOT log it again: use
  annotate_trade (trade=\"last\", or a symbol/date, or an id) to add setup, emotions, mistakes, notes, rating.
- Use log_trade only for trades MT5 doesn't know about. If it warns about a likely duplicate, tell the user.
- Use list_tags and reuse existing tag names so statistics group cleanly.
- For analysis, call get_coaching_context (or the narrower tools), reason from the numbers, cite them,
  then save the result with save_ai_report so it appears in the web app's AI Coach page.
- Be specific per instrument: what works, what leaks money, and concrete rules to fix it.
- Times are in the user's display timezone. Money is in the account currency.
- You are not a licensed financial adviser: coach on process, discipline and the trader's own statistics,
  never recommend specific trades to take.
";

/// Tools that should see fresh MT5 fills before answering.
fn needs_sync(tool: &str) -> bool {
    matches!(
        tool,
        "log_trade"
            | "annotate_trade"
            | "find_trades"
            | "get_performance"
            | "get_instrument_breakdown"
            | "get_calendar"
            | "get_behavior_report"
            | "get_coaching_context"
            | "get_accounts"
    )
}

struct Server {
    cfg: Config,
    /// Tests switch this off so they never touch a real MetaTrader folder.
    sync: bool,
}

/// Read JSON-RPC requests from stdin, answer on stdout. One message per line.
pub fn serve(cfg: Config) -> anyhow::Result<()> {
    db::init(&cfg)?;
    let server = Server { cfg, sync: true };
    let stdin = io::stdin();
    let mut out = io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let Some(reply) = server.handle(&message) else {
            continue;
        };
        serde_json::to_writer(&mut out, &reply)?;
        out.write_all(b"\n")?;
        out.flush()?;
    }
    Ok(())
}

impl Server {
    fn handle(&self, message: &Value) -> Option<Value> {
        // Notifications carry no id and expect no reply.
        let id = message.get("id")?.clone();
        let method = message["method"].as_str().unwrap_or_default();
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        let result = match method {
            "initialize" => Ok(json!({
                "protocolVersion": params["protocolVersion"].as_str().unwrap_or("2025-06-18"),
                "capabilities": {"tools": {"listChanged": false}, "prompts": {"listChanged": false}},
                "serverInfo": {"name": "trading-journal-x", "version": env!("CARGO_PKG_VERSION")},
                "instructions": INSTRUCTIONS,
            })),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({"tools": tools()})),
            "tools/call" => self.call_tool(&params),
            "prompts/list" => Ok(json!({"prompts": prompts()})),
            "prompts/get" => prompt_get(&params),
            _ => Err((-32601, format!("Method not found: {method}"))),
        };
        Some(match result {
            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            Err((code, message)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}),
        })
    }

    fn call_tool(&self, params: &Value) -> Result<Value, (i32, String)> {
        let name = params["name"].as_str().unwrap_or_default();
        let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
        if name == "get_screenshot" {
            return self.screenshot_content(&args);
        }
        Ok(match self.dispatch(name, &args) {
            Ok(value) => json!({"content": [{"type": "text", "text": value.to_string()}], "isError": false}),
            Err(detail) => json!({"content": [{"type": "text", "text": detail}], "isError": true}),
        })
    }

    /// Screenshots go back as image blocks so the model can look at the chart.
    fn screenshot_content(&self, args: &Value) -> Result<Value, (i32, String)> {
        let trade_id = int_arg(args, "trade_id").ok_or((-32602, "trade_id is required".to_string()))?;
        let conn = db::open(&self.cfg).map_err(|e| (-32603, format!("{e:#}")))?;
        let only = int_arg(args, "screenshot_id");
        let mut content = Vec::new();
        for shot in screenshots_for(&conn, trade_id) {
            if only.is_some() && only != Some(shot.id) {
                continue;
            }
            let path = self.cfg.screenshots_dir().join(&shot.filename);
            let bytes = std::fs::read(&path).map_err(|e| (-32603, format!("reading {}: {e}", path.display())))?;
            content.push(json!({
                "type": "image",
                "data": base64::engine::general_purpose::STANDARD.encode(bytes),
                "mimeType": mime_of(&shot.filename),
            }));
            content.push(json!({"type": "text", "text": shot.caption.unwrap_or_else(|| shot.filename.clone())}));
        }
        if content.is_empty() {
            content.push(json!({"type": "text", "text": format!("Trade {trade_id} has no screenshots")}));
        }
        Ok(json!({"content": content, "isError": false}))
    }

    fn dispatch(&self, name: &str, args: &Value) -> Result<Value, String> {
        if self.sync && needs_sync(name) {
            ingest::maybe_sync(&self.cfg);
        }
        let conn = db::open(&self.cfg).map_err(|e| format!("{e:#}"))?;
        match name {
            "log_trade" => log_trade(&conn, &self.cfg, args),
            "annotate_trade" => annotate_trade(&conn, &self.cfg, args),
            "delete_trade" => delete_trade(&conn, &self.cfg, args),
            "write_day_note" => write_day_note(&conn, args),
            "list_tags" => Ok(list_tags(&conn)),
            "set_trading_rules" => set_trading_rules(&conn, args),
            "find_trades" => find_trades(&conn, args),
            "get_trade" => get_trade_detail(&conn, args),
            "get_performance" => get_performance(&conn, args),
            "get_instrument_breakdown" => get_instrument_breakdown(&conn, args),
            "get_calendar" => get_calendar(&conn, args),
            "get_behavior_report" => get_behavior_report(&conn, args),
            "get_coaching_context" => get_coaching_context(&conn, args),
            "get_accounts" => Ok(account_overview(&conn, None)),
            "get_day_notes" => get_day_notes(&conn, args),
            "save_ai_report" => save_ai_report(&conn, &self.cfg, args),
            "save_trade_feedback" => save_trade_feedback(&conn, &self.cfg, args),
            "sync_mt5" => Ok(ingest::run_sync(&self.cfg, bool_arg(args, "force").unwrap_or(false)).as_dict()),
            _ => Err(format!("Unknown tool: {name}")),
        }
    }
}

// Argument helpers -----------------------------------------------------------

fn str_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty())
}

fn num_arg(args: &Value, key: &str) -> Option<f64> {
    args.get(key).and_then(|v| v.as_f64())
}

fn int_arg(args: &Value, key: &str) -> Option<i64> {
    args.get(key).and_then(|v| v.as_i64())
}

fn bool_arg(args: &Value, key: &str) -> Option<bool> {
    args.get(key).and_then(|v| v.as_bool())
}

fn list_arg(args: &Value, key: &str) -> Option<Vec<String>> {
    args.get(key).and_then(|v| v.as_array()).map(|items| {
        items.iter().filter_map(|v| v.as_str().map(|s| s.trim().to_string())).filter(|s| !s.is_empty()).collect()
    })
}

fn date_arg(args: &Value, key: &str) -> Result<Option<NaiveDate>, String> {
    match str_arg(args, key) {
        Some(value) => NaiveDate::parse_from_str(value, "%Y-%m-%d")
            .map(Some)
            .map_err(|_| format!("{key} must be YYYY-MM-DD")),
        None => Ok(None),
    }
}

fn view(cfg: &Config, path: &str) -> String {
    format!("http://{}:{}{path}", cfg.host, cfg.port)
}

/// Screenshots keep their type in the file extension.
fn mime_of(filename: &str) -> &'static str {
    match filename.rsplit('.').next() {
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        _ => "image/jpeg",
    }
}

fn period_filter(conn: &Connection, args: &Value, default: Option<&str>) -> Result<TradeFilter, String> {
    let tz = get_tz(conn);
    let (from, to) = resolve_period(
        str_arg(args, "period").or(default),
        date_arg(args, "date_from")?,
        date_arg(args, "date_to")?,
        today(tz),
    );
    Ok(TradeFilter {
        date_from: from,
        date_to: to,
        instrument: str_arg(args, "symbol").map(str::to_string),
        ..Default::default()
    })
}

fn period_json(filter: &TradeFilter) -> Value {
    json!({"from": filter.date_from.map(db_date), "to": filter.date_to.map(db_date)})
}

fn find_trade(conn: &Connection, id: i64) -> Result<Option<Trade>, String> {
    conn.query_row(&format!("{TRADE_SELECT} WHERE t.id = ?1"), [id], crate::model::trade_from_row)
        .optional()
        .map_err(|e| e.to_string())
}

/// Find a trade by id, or the latest one (optionally for a symbol and/or local date).
fn resolve_trade(
    conn: &Connection,
    reference: &str,
    symbol: Option<&str>,
    on_date: Option<NaiveDate>,
) -> Result<Option<Trade>, String> {
    if let Ok(id) = reference.trim().parse::<i64>() {
        return find_trade(conn, id);
    }
    let filter = TradeFilter {
        instrument: symbol.map(str::to_string),
        date_from: on_date,
        date_to: on_date,
        ..Default::default()
    };
    Ok(query_trades(conn, &filter, "-time", Some(1), 0)?.0.into_iter().next())
}

fn reference_arg(args: &Value) -> String {
    match args.get("trade") {
        Some(Value::String(s)) if !s.trim().is_empty() => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => "last".into(),
    }
}

/// Short form used in lists: what a coach needs, without the deal ledger.
fn compact(t: &Trade, tz: Tz) -> Value {
    let j = t.journal.as_ref();
    let when = t.close_time.unwrap_or(t.open_time);
    json!({
        "id": t.id,
        "time": when.with_timezone(&tz).format("%Y-%m-%d %H:%M").to_string(),
        "instrument": t.instrument,
        "direction": t.direction,
        "status": t.status,
        "volume": t.volume,
        "entry": t.entry_price,
        "exit": t.exit_price.map(|v| round_n(v, 6)),
        "sl": t.risk_sl,
        "sl_set": t.sl_source,
        "net": if t.status == "closed" { json!(t.net_pnl) } else { json!(t.floating_pnl) },
        "r": t.r_multiple.map(|v| round_n(v, 2)),
        "close_reason": t.close_reason,
        "session": t.session,
        "source": t.source,
        "setup": j.and_then(|j| j.setup.clone()),
        "emotions": j.map(|j| j.emotions.clone()).unwrap_or_default(),
        "mistakes": j.map(|j| j.mistakes.clone()).unwrap_or_default(),
        "notes": j
            .and_then(|j| j.notes.clone())
            .map(|n| n.chars().take(120).collect::<String>())
            .unwrap_or_default(),
    })
}

// Logging and annotating -----------------------------------------------------

fn log_trade(conn: &Connection, cfg: &Config, args: &Value) -> Result<Value, String> {
    let input = ManualTrade {
        symbol: str_arg(args, "symbol").ok_or("symbol is required")?.to_string(),
        direction: str_arg(args, "direction").ok_or("direction is required")?.to_string(),
        entry_price: num_arg(args, "entry_price").ok_or("entry_price is required")?,
        exit_price: num_arg(args, "exit_price"),
        volume: num_arg(args, "volume"),
        open_time: str_arg(args, "open_time").map(str::to_string),
        close_time: str_arg(args, "close_time").map(str::to_string),
        stop_loss: num_arg(args, "stop_loss"),
        take_profit: num_arg(args, "take_profit"),
        pnl: num_arg(args, "pnl"),
        commission: num_arg(args, "commission").unwrap_or(0.0),
    };
    let (trade, warnings) = log_manual_trade(conn, &input)?;
    let journal = json!({
        "setup": args.get("setup").cloned().unwrap_or(Value::Null),
        "emotions": args.get("emotions").cloned().unwrap_or_else(|| json!([])),
        "mistakes": args.get("mistakes").cloned().unwrap_or_else(|| json!([])),
        "notes": args.get("notes").cloned().unwrap_or(Value::Null),
        "rating": args.get("rating").cloned().unwrap_or(Value::Null),
        "followed_plan": args.get("followed_plan").cloned().unwrap_or(Value::Null),
    });
    update_journal(conn, trade.id, journal.as_object().unwrap())?;
    let trade = find_trade(conn, trade.id)?.ok_or("the trade disappeared")?;
    Ok(json!({
        "trade": trade_to_dict(conn, &trade, get_tz(conn), false)?,
        "warnings": warnings,
        "view": view(cfg, &format!("/trades/{}", trade.id)),
    }))
}

fn merge(existing: Vec<String>, new: &[String], replace: bool) -> Vec<String> {
    if replace {
        return new.to_vec();
    }
    let mut out = existing;
    for name in new {
        if !out.iter().any(|x| x.eq_ignore_ascii_case(name)) {
            out.push(name.clone());
        }
    }
    out
}

fn annotate_trade(conn: &Connection, cfg: &Config, args: &Value) -> Result<Value, String> {
    let reference = reference_arg(args);
    let trade = resolve_trade(conn, &reference, str_arg(args, "symbol"), date_arg(args, "on_date")?)?;
    let Some(trade) = trade else {
        return Ok(json!({"error": "No matching trade found. Try find_trades to locate it."}));
    };
    let journal = trade.journal.clone();
    let replace_tags = bool_arg(args, "replace_tags").unwrap_or(false);
    let mut patch = Map::new();
    if let Some(setup) = str_arg(args, "setup") {
        patch.insert("setup".into(), json!(setup));
    }
    for (key, existing) in [
        ("emotions", journal.as_ref().map(|j| j.emotions.clone()).unwrap_or_default()),
        ("mistakes", journal.as_ref().map(|j| j.mistakes.clone()).unwrap_or_default()),
    ] {
        if let Some(new) = list_arg(args, key) {
            patch.insert(key.into(), json!(merge(existing, &new, replace_tags)));
        }
    }
    if let Some(notes) = str_arg(args, "notes") {
        let current = journal.as_ref().and_then(|j| j.notes.clone()).unwrap_or_default();
        let replace_notes = bool_arg(args, "replace_notes").unwrap_or(false);
        let merged = if !replace_notes && !current.is_empty() {
            format!("{current}\n\n{notes}")
        } else {
            notes.to_string()
        };
        patch.insert("notes".into(), json!(merged));
    }
    if let Some(rating) = int_arg(args, "rating") {
        patch.insert("rating".into(), json!(rating));
    }
    if let Some(followed) = bool_arg(args, "followed_plan") {
        patch.insert("followed_plan".into(), json!(followed));
    }
    update_journal(conn, trade.id, &patch)?;
    let trade = find_trade(conn, trade.id)?.ok_or("the trade disappeared")?;
    Ok(json!({
        "trade": compact(&trade, get_tz(conn)),
        "view": view(cfg, &format!("/trades/{}", trade.id)),
    }))
}

fn delete_trade(conn: &Connection, cfg: &Config, args: &Value) -> Result<Value, String> {
    let id = int_arg(args, "trade_id").ok_or("trade_id is required")?;
    let Some(trade) = find_trade(conn, id)? else {
        return Ok(json!({"error": format!("Trade {id} not found")}));
    };
    if trade.source != "manual" {
        return Ok(json!({
            "error": "Only manually logged trades can be deleted; MT5 trades mirror your account history."
        }));
    }
    for shot in screenshots_for(conn, id) {
        let _ = std::fs::remove_file(cfg.screenshots_dir().join(&shot.filename));
    }
    conn.execute("DELETE FROM trades WHERE id = ?1", [id]).map_err(|e| e.to_string())?;
    Ok(json!({"deleted": id}))
}

fn write_day_note(conn: &Connection, args: &Value) -> Result<Value, String> {
    let tz = get_tz(conn);
    let day = date_arg(args, "day")?.unwrap_or_else(|| today(tz));
    let existing = get_day_note(conn, day);
    let mut patch = Map::new();
    for (key, current) in [
        ("pre_session_plan", existing.as_ref().and_then(|n| n.pre_session_plan.clone())),
        ("post_session_review", existing.as_ref().and_then(|n| n.post_session_review.clone())),
    ] {
        if let Some(text) = str_arg(args, key) {
            let merged = match current.filter(|c| !c.is_empty()) {
                Some(c) => format!("{c}\n\n{text}"),
                None => text.to_string(),
            };
            patch.insert(key.into(), json!(merged));
        }
    }
    if let Some(mood) = str_arg(args, "mood") {
        patch.insert("mood".into(), json!(mood));
    }
    if let Some(followed) = bool_arg(args, "rules_followed") {
        patch.insert("rules_followed".into(), json!(followed));
    }
    let note = upsert_day_note(conn, day, &patch)?;
    Ok(day_note_dict(Some(&note), day))
}

fn set_trading_rules(conn: &Connection, args: &Value) -> Result<Value, String> {
    let rules = str_arg(args, "rules").ok_or("rules is required")?;
    let mut changes = Map::new();
    changes.insert("trading_rules".into(), json!(rules));
    update_settings(conn, &changes)?;
    Ok(json!({"saved": "ok"}))
}

// Reading --------------------------------------------------------------------

fn find_trades(conn: &Connection, args: &Value) -> Result<Value, String> {
    let mut filter = period_filter(conn, args, None)?;
    filter.direction = str_arg(args, "direction").map(str::to_string);
    filter.outcome = str_arg(args, "outcome").map(str::to_string);
    filter.setup = str_arg(args, "setup").map(str::to_string);
    filter.emotion = str_arg(args, "emotion").map(str::to_string);
    filter.mistake = str_arg(args, "mistake").map(str::to_string);
    filter.source = str_arg(args, "source").map(str::to_string);
    filter.status = match str_arg(args, "status").unwrap_or("all") {
        "all" => None,
        other => Some(other.to_string()),
    };
    let sort = str_arg(args, "sort").unwrap_or("-time");
    let limit = int_arg(args, "limit").unwrap_or(20).clamp(1, 200);
    let (trades, total) = query_trades(conn, &filter, sort, Some(limit), 0)?;
    let tz = get_tz(conn);
    Ok(json!({
        "total": total,
        "shown": trades.len(),
        "trades": trades.iter().map(|t| compact(t, tz)).collect::<Vec<_>>(),
    }))
}

fn get_trade_detail(conn: &Connection, args: &Value) -> Result<Value, String> {
    let id = int_arg(args, "trade_id").ok_or("trade_id is required")?;
    let Some(trade) = find_trade(conn, id)? else {
        return Ok(json!({"error": format!("Trade {id} not found")}));
    };
    let tz = get_tz(conn);
    let mut detail = trade_to_dict(conn, &trade, tz, true)?;
    let rows = load_rows(conn, None)?;
    let flags: Vec<String> = detect(&rows, &get_all_settings(conn), tz)
        .iter()
        .filter(|flag| flag.trade_ids.contains(&id))
        .map(|flag| flag.title.clone())
        .collect();
    detail["flags"] = json!(flags);
    Ok(detail)
}

fn get_performance(conn: &Connection, args: &Value) -> Result<Value, String> {
    let filter = period_filter(conn, args, Some("month"))?;
    let rows = load_rows(conn, Some(&filter))?;
    let tz = get_tz(conn);
    let mut out = Map::new();
    out.insert("period".into(), period_json(&filter));
    out.insert(
        "scope".into(),
        json!(filter.instrument.clone().unwrap_or_else(|| "all instruments".into())),
    );
    out.insert("summary".into(), summarize(&rows));
    for by in args.get("group_by").and_then(|v| v.as_array()).into_iter().flatten().filter_map(|v| v.as_str()) {
        out.insert(format!("by_{by}"), json!(group_stats(&rows, by, tz)?));
    }
    Ok(Value::Object(out))
}

fn get_instrument_breakdown(conn: &Connection, args: &Value) -> Result<Value, String> {
    let filter = period_filter(conn, args, Some("month"))?;
    Ok(json!({
        "period": period_json(&filter),
        "instruments": instrument_breakdown(conn, &filter)?,
    }))
}

fn get_calendar(conn: &Connection, args: &Value) -> Result<Value, String> {
    let (year, month) = match str_arg(args, "month") {
        Some(text) => {
            let (year, month) = text.split_once('-').ok_or("month must be YYYY-MM")?;
            (
                year.parse::<i32>().map_err(|_| "month must be YYYY-MM")?,
                month.parse::<u32>().map_err(|_| "month must be YYYY-MM")?,
            )
        }
        None => {
            let now = today(get_tz(conn));
            (now.year(), now.month())
        }
    };
    let calendar = crate::calendar::month_calendar(conn, year, month, None)?;
    let days: Vec<Value> = calendar["weeks"]
        .as_array()
        .map(|weeks| {
            weeks
                .iter()
                .flat_map(|w| w["days"].as_array().cloned().unwrap_or_default())
                .filter(|d| d["in_month"].as_bool().unwrap_or(false) && d["trades"].as_i64().unwrap_or(0) > 0)
                .map(|d| {
                    json!({
                        "date": d["date"],
                        "net_pnl": d["net_pnl"],
                        "trades": d["trades"],
                        "win_rate": d["win_rate"],
                        "mood": d["mood"],
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let weeks: Vec<Value> = calendar["weeks"]
        .as_array()
        .map(|weeks| {
            weeks
                .iter()
                .map(|w| json!({"week_start": w["week_start"], "net_pnl": w["net_pnl"], "trades": w["trades"]}))
                .collect()
        })
        .unwrap_or_default();
    Ok(json!({
        "month": format!("{year}-{month:02}"),
        "summary": calendar["summary"],
        "green_days": calendar["green_days"],
        "red_days": calendar["red_days"],
        "days": days,
        "weeks": weeks,
    }))
}

fn get_behavior_report(conn: &Connection, args: &Value) -> Result<Value, String> {
    let filter = period_filter(conn, args, Some("month"))?;
    let rows = load_rows(conn, Some(&filter))?;
    let tz = get_tz(conn);
    Ok(json!({
        "trades_analysed": rows.len(),
        "flags": detect(&rows, &get_all_settings(conn), tz)
            .iter()
            .map(|flag| flag.to_dict(20))
            .collect::<Vec<_>>(),
    }))
}

fn get_coaching_context(conn: &Connection, args: &Value) -> Result<Value, String> {
    coaching_context(
        conn,
        str_arg(args, "period").or(Some("week")),
        date_arg(args, "date_from")?,
        date_arg(args, "date_to")?,
        str_arg(args, "symbol"),
    )
}

/// Day notes are written by the user and by coaching, so the model can read
/// back what was planned and reviewed.
fn get_day_notes(conn: &Connection, args: &Value) -> Result<Value, String> {
    let tz = get_tz(conn);
    let today = today(tz);
    let (from, to) = resolve_period(
        str_arg(args, "period"),
        date_arg(args, "date_from")?,
        date_arg(args, "date_to")?,
        today,
    );
    let from = from.unwrap_or(today - Duration::days(30));
    let to = to.unwrap_or(today);
    let notes: Vec<Value> = day_notes_between(conn, from, to)
        .iter()
        .map(|n| {
            json!({
                "date": db_date(n.date),
                "pre_session_plan": n.pre_session_plan,
                "post_session_review": n.post_session_review,
                "mood": n.mood,
                "rules_followed": n.rules_followed,
            })
        })
        .collect();
    Ok(json!({"from": db_date(from), "to": db_date(to), "notes": notes}))
}

// Writing analysis back ------------------------------------------------------

fn save_ai_report(conn: &Connection, cfg: &Config, args: &Value) -> Result<Value, String> {
    let report = args.get("report").filter(|v| v.is_object()).unwrap_or(args);
    let id = save_report(conn, report)?;
    Ok(json!({"id": id, "view": view(cfg, &format!("/coach/{id}"))}))
}

fn save_trade_feedback(conn: &Connection, cfg: &Config, args: &Value) -> Result<Value, String> {
    let id = int_arg(args, "trade_id").ok_or("trade_id is required")?;
    let feedback = str_arg(args, "feedback").ok_or("feedback is required")?;
    if find_trade(conn, id)?.is_none() {
        return Ok(json!({"error": format!("Trade {id} not found")}));
    }
    set_ai_feedback(conn, id, feedback)?;
    Ok(json!({"saved": id, "view": view(cfg, &format!("/trades/{id}"))}))
}

// Schemas --------------------------------------------------------------------

fn obj(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

fn tool(name: &str, description: &str, properties: Map<String, Value>, required: &[&str]) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": {"type": "object", "properties": properties, "required": required},
    })
}

fn period_props() -> Map<String, Value> {
    obj(json!({
        "period": {
            "type": "string",
            "enum": ["week", "month", "quarter", "year", "all"],
            "description": "Rolling window ending today. Ignored when date_from/date_to are given.",
        },
        "date_from": {"type": "string", "description": "Start date (YYYY-MM-DD), inclusive"},
        "date_to": {"type": "string", "description": "End date (YYYY-MM-DD), inclusive"},
        "symbol": {"type": "string", "description": "Instrument, e.g. EURUSD or XAUUSD (broker suffixes are ignored)"},
    }))
}

fn tools() -> Vec<Value> {
    let mut out = Vec::new();

    out.push(tool(
        "log_trade",
        "Log a trade the user dictates that is NOT in MT5 (other broker, or not synced). Returns the trade and warnings.",
        obj(json!({
            "symbol": {"type": "string", "description": "Instrument, e.g. EURUSD"},
            "direction": {"type": "string", "description": "long/buy or short/sell"},
            "entry_price": {"type": "number"},
            "exit_price": {"type": "number", "description": "Leave empty if the trade is still open"},
            "volume": {"type": "number", "description": "Lots"},
            "open_time": {"type": "string", "description": "ISO datetime, e.g. 2026-10-26T09:30 (local time)"},
            "close_time": {"type": "string", "description": "ISO datetime (local time)"},
            "stop_loss": {"type": "number"},
            "take_profit": {"type": "number"},
            "pnl": {"type": "number", "description": "Money result before commission, if the user said it"},
            "commission": {"type": "number"},
            "setup": {"type": "string"},
            "emotions": {"type": "array", "items": {"type": "string"}},
            "mistakes": {"type": "array", "items": {"type": "string"}},
            "notes": {"type": "string"},
            "rating": {"type": "integer", "minimum": 1, "maximum": 5, "description": "Execution quality 1-5"},
            "followed_plan": {"type": "boolean"},
        })),
        &["symbol", "direction", "entry_price"],
    ));

    out.push(tool(
        "annotate_trade",
        "Add journal details (setup, emotions, mistakes, notes, rating) to a trade, usually one synced from MT5.",
        obj(json!({
            "trade": {
                "type": "string",
                "description": "Trade id, or \"last\" for the most recent trade (optionally narrowed by symbol/date)",
                "default": "last",
            },
            "symbol": {"type": "string"},
            "on_date": {"type": "string", "description": "Narrow 'last' to trades closed on this date (YYYY-MM-DD)"},
            "setup": {"type": "string"},
            "emotions": {
                "type": "array",
                "items": {"type": "string"},
                "description": "Added to existing emotions unless replace_tags is true",
            },
            "mistakes": {
                "type": "array",
                "items": {"type": "string"},
                "description": "Added to existing mistakes unless replace_tags is true",
            },
            "notes": {"type": "string", "description": "Appended to existing notes unless replace_notes is true"},
            "rating": {"type": "integer", "minimum": 1, "maximum": 5},
            "followed_plan": {"type": "boolean"},
            "replace_tags": {"type": "boolean"},
            "replace_notes": {"type": "boolean"},
        })),
        &[],
    ));

    out.push(tool(
        "delete_trade",
        "Delete a manually logged trade (MT5 trades can't be deleted; they come back on sync).",
        obj(json!({"trade_id": {"type": "integer"}})),
        &["trade_id"],
    ));

    out.push(tool(
        "write_day_note",
        "Save the pre-session plan or post-session review for a day (text is appended to what is there).",
        obj(json!({
            "day": {"type": "string", "description": "YYYY-MM-DD, defaults to today"},
            "pre_session_plan": {"type": "string"},
            "post_session_review": {"type": "string"},
            "mood": {"type": "string", "description": "One word, e.g. focused, tired, anxious"},
            "rules_followed": {"type": "boolean"},
        })),
        &[],
    ));

    out.push(tool(
        "list_tags",
        "The user's setup, emotion and mistake vocabularies. Reuse these names when tagging.",
        Map::new(),
        &[],
    ));

    out.push(tool(
        "set_trading_rules",
        "Save the user's written trading rules; coaching reviews check behaviour against them.",
        obj(json!({"rules": {"type": "string", "description": "The user's full trading plan/rules as text"}})),
        &["rules"],
    ));

    let mut props = period_props();
    props.extend(obj(json!({
        "direction": {"type": "string", "enum": ["long", "short"]},
        "outcome": {"type": "string", "enum": ["win", "loss", "breakeven"]},
        "status": {"type": "string", "enum": ["closed", "open", "all"], "default": "all"},
        "setup": {"type": "string"},
        "emotion": {"type": "string"},
        "mistake": {"type": "string"},
        "source": {"type": "string", "enum": ["mt5", "manual"]},
        "sort": {
            "type": "string",
            "description": "time, net_pnl, r_multiple, volume, holding; prefix - for descending",
            "default": "-time",
        },
        "limit": {"type": "integer", "minimum": 1, "maximum": 200, "default": 20},
    })));
    out.push(tool("find_trades", "Search trades. Returns a compact list plus the total count.", props, &[]));

    out.push(tool(
        "get_trade",
        "Full detail of one trade: prices, costs, R, MFE/MAE, deals, journal, and any behaviour flags it triggered.",
        obj(json!({"trade_id": {"type": "integer"}})),
        &["trade_id"],
    ));

    let mut props = period_props();
    props.insert(
        "group_by".into(),
        json!({
            "type": "array",
            "items": {"type": "string", "enum": GROUPINGS},
            "description": format!("Any of: {}", GROUPINGS.join(", ")),
        }),
    );
    out.push(tool(
        "get_performance",
        "Win rate, P&L, profit factor, expectancy, R, drawdown, streaks — optionally broken down by dimension.",
        props,
        &[],
    ));

    out.push(tool(
        "get_instrument_breakdown",
        "Per-instrument stats, verdict (edge/leaking/breakeven/unproven), best/worst sessions, insights and red flags.",
        period_props(),
        &[],
    ));

    out.push(tool(
        "get_calendar",
        "Daily P&L for a month (trading days only), weekly totals and the month summary.",
        obj(json!({"month": {"type": "string", "description": "YYYY-MM, defaults to the current month"}})),
        &[],
    ));

    out.push(tool(
        "get_behavior_report",
        "Behavioural red flags (revenge trading, overtrading, no/widened stops, early exits, sizing up after losses...) with cost.",
        period_props(),
        &[],
    ));

    out.push(tool(
        "get_coaching_context",
        "Everything needed for a coaching review in one call: stats vs previous period, per-instrument verdicts and insights, breakdowns, behaviour flags, best/worst trades, journal notes, day notes, the user's trading rules and the previous report's action plan.",
        period_props(),
        &[],
    ));

    out.push(tool(
        "get_accounts",
        "Accounts with balances, deposits, return, prop rules and their status (target, drawdown, consistency, trading days, open positions, payout) and past attempts.",
        Map::new(),
        &[],
    ));

    out.push(tool(
        "get_day_notes",
        "The day notes in a period: pre-session plan, post-session review, mood and whether the rules were followed.",
        obj(json!({
            "period": {
                "type": "string",
                "enum": ["week", "month", "quarter", "year", "all"],
                "description": "Rolling window ending today; defaults to the last 30 days",
            },
            "date_from": {"type": "string", "description": "YYYY-MM-DD"},
            "date_to": {"type": "string", "description": "YYYY-MM-DD"},
        })),
        &[],
    ));

    out.push(tool(
        "get_screenshot",
        "The chart screenshots of a trade as images, each followed by its caption.",
        obj(json!({
            "trade_id": {"type": "integer"},
            "screenshot_id": {"type": "integer", "description": "Only this screenshot; by default all of the trade's"},
        })),
        &["trade_id"],
    ));

    out.push(tool(
        "save_ai_report",
        "Save a coaching review so it shows in the web app (AI Coach page and each instrument's page). Every claim should be backed by numbers from the journal.",
        obj(json!({
            "report": {
                "type": "object",
                "properties": {
                    "kind": {"type": "string", "enum": ["weekly", "monthly", "instrument", "custom"]},
                    "title": {"type": "string"},
                    "summary": {"type": "string", "description": "3-5 sentence overview of the period in plain language"},
                    "period_start": {"type": "string", "description": "YYYY-MM-DD"},
                    "period_end": {"type": "string", "description": "YYYY-MM-DD"},
                    "symbol": {"type": "string", "description": "Set for instrument reviews"},
                    "strengths": {"type": "array", "items": {"type": "string"}},
                    "weaknesses": {"type": "array", "items": {"type": "string"}},
                    "psychology": {
                        "type": "array",
                        "items": {"type": "string"},
                        "description": "Behavioural/emotional patterns seen in flags and journal notes",
                    },
                    "action_plan": {
                        "type": "array",
                        "items": {"type": "string"},
                        "description": "3-5 concrete actions for the next period",
                    },
                    "instruments": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "symbol": {"type": "string"},
                                "verdict": {"type": "string", "enum": ["edge", "leaking", "breakeven", "unproven"]},
                                "headline": {"type": "string"},
                                "doing_well": {"type": "array", "items": {"type": "string"}},
                                "going_wrong": {"type": "array", "items": {"type": "string"}},
                                "improvements": {"type": "array", "items": {"type": "string"}},
                                "rules": {"type": "array", "items": {"type": "string"}},
                            },
                        },
                    },
                    "progress_vs_previous": {"type": "string"},
                    "discipline_score": {"type": "integer", "minimum": 1, "maximum": 10},
                },
                "required": ["kind", "title", "summary"],
            }
        })),
        &["report"],
    ));

    out.push(tool(
        "save_trade_feedback",
        "Attach AI feedback to a single trade (shown on the trade's page).",
        obj(json!({
            "trade_id": {"type": "integer"},
            "feedback": {"type": "string", "description": "Coaching feedback on this trade"},
        })),
        &["trade_id", "feedback"],
    ));

    out.push(tool(
        "sync_mt5",
        "Pull the latest trades from MT5 right now.",
        obj(json!({"force": {"type": "boolean", "description": "Re-read every file and rebuild all trades"}})),
        &[],
    ));

    out
}

// Prompts --------------------------------------------------------------------

fn prompts() -> Value {
    json!([
        {"name": "weekly_review", "description": "Review the last 7 days and save a coaching report.", "arguments": []},
        {"name": "monthly_review", "description": "Review the last 30 days and save a coaching report.", "arguments": []},
        {
            "name": "instrument_review",
            "description": "Deep-dive one instrument over the last quarter.",
            "arguments": [{"name": "symbol", "description": "Instrument, e.g. EURUSD", "required": true}],
        },
        {
            "name": "trade_review",
            "description": "Review one trade and attach feedback to it.",
            "arguments": [{"name": "trade_id", "description": "Trade id", "required": true}],
        },
        {"name": "log_trades", "description": "Dictate one or more trades or annotations.", "arguments": []},
    ])
}

fn review_prompt(label: &str, scope: &str, args: &str, kind: &str, symbol_arg: &str) -> String {
    format!(
        "Run a {label} trading review{scope}.\n\n\
1. Call get_coaching_context with {args}.\n\
2. Analyse it like a demanding but supportive trading coach:\n\
   - Overall: what changed vs the previous period, and whether the previous action plan was followed.\n\
   - For EVERY instrument traded: verdict, what is working, what is leaking money, specific improvements,\n\
     and 1-3 concrete if/then rules. Quote the numbers (win rate, net, R, sessions, flags).\n\
   - Psychology: patterns in the behaviour flags, emotions/mistakes tags and notes.\n\
   - Compare behaviour against the user's trading rules.\n\
3. Save it with save_ai_report (kind=\"{kind}\"{symbol_arg}), with a 3-5 item action plan for next period.\n\
4. Then give me a short conversational summary and the link to the saved report.\n\
If there are few trades, say so and keep conclusions tentative. Coach process and discipline; do not recommend specific trades.\n"
    )
}

fn prompt_get(params: &Value) -> Result<Value, (i32, String)> {
    let name = params["name"].as_str().unwrap_or_default();
    let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
    let arg = |key: &str| args.get(key).and_then(|v| v.as_str()).unwrap_or_default().to_string();
    let (description, text) = match name {
        "weekly_review" => (
            "Review the last 7 days and save a coaching report.",
            review_prompt("weekly", "", "period=\"week\"", "weekly", ""),
        ),
        "monthly_review" => (
            "Review the last 30 days and save a coaching report.",
            review_prompt("monthly", "", "period=\"month\"", "monthly", ""),
        ),
        "instrument_review" => {
            let symbol = arg("symbol");
            (
                "Deep-dive one instrument over the last quarter.",
                review_prompt(
                    &format!("{symbol} instrument"),
                    &format!(" focused only on {symbol}"),
                    &format!("period=\"quarter\", symbol=\"{symbol}\""),
                    "instrument",
                    &format!(", symbol=\"{symbol}\""),
                ),
            )
        }
        "trade_review" => {
            let id = arg("trade_id");
            (
                "Review one trade and attach feedback to it.",
                format!(
                    "Review trade {id}. Call get_trade({id}), then get_performance for its instrument \
                     (period='quarter', group_by=['session','setup']) for context. Judge entry, stop placement, exit \
                     (use MFE/MAE and close reason), sizing and the journal notes. Save 3-6 sentences of feedback with \
                     save_trade_feedback, then summarise for me."
                ),
            )
        }
        "log_trades" => (
            "Dictate one or more trades or annotations.",
            "I'm going to tell you about my trades. For each one: if it's in MT5 (check with find_trades for that \
             symbol and day), use annotate_trade to add my setup, emotions, mistakes, notes and rating; otherwise use \
             log_trade. Call list_tags first and reuse tag names. Ask me briefly for anything important that's missing \
             (direction, entry, exit or result, stop). Confirm what you saved in one line per trade."
                .to_string(),
        ),
        _ => return Err((-32602, format!("Unknown prompt: {name}"))),
    };
    Ok(json!({
        "description": description,
        "messages": [{"role": "user", "content": {"type": "text", "text": text}}],
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn server(tag: &str) -> Server {
        let dir = std::env::temp_dir().join(format!("tj-mcp-{tag}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = Config {
            data_dir: dir,
            mt5_dir: None,
            web_dist: PathBuf::new(),
            host: "127.0.0.1".into(),
            port: 8000,
            sync_throttle_seconds: 30.0,
        };
        crate::db::init(&cfg).unwrap();
        Server { cfg, sync: false }
    }

    fn call(server: &Server, name: &str, arguments: Value) -> Value {
        let message = json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": name, "arguments": arguments},
        });
        let reply = server.handle(&message).expect("a reply");
        assert_eq!(reply["result"]["isError"], false, "{reply}");
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn initialize_advertises_tools_and_prompts() {
        let server = server("init");
        let reply = server
            .handle(&json!({
                "jsonrpc": "2.0", "id": 1, "method": "initialize",
                "params": {"protocolVersion": "2025-06-18"},
            }))
            .unwrap();
        assert_eq!(reply["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(reply["result"]["serverInfo"]["name"], "trading-journal-x");
        assert!(reply["result"]["capabilities"]["tools"].is_object());
        assert!(reply["result"]["instructions"].as_str().unwrap().contains("annotate_trade"));

        // Notifications expect no answer.
        assert!(server.handle(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).is_none());
    }

    #[test]
    fn tools_and_prompts_match_the_original_server() {
        let names: Vec<String> = tools()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect();
        for name in [
            "log_trade",
            "annotate_trade",
            "delete_trade",
            "write_day_note",
            "list_tags",
            "set_trading_rules",
            "find_trades",
            "get_trade",
            "get_performance",
            "get_instrument_breakdown",
            "get_calendar",
            "get_behavior_report",
            "get_coaching_context",
            "get_accounts",
            "get_day_notes",
            "get_screenshot",
            "save_ai_report",
            "save_trade_feedback",
            "sync_mt5",
        ] {
            assert!(names.iter().any(|n| n == name), "{name} is missing");
        }
        assert_eq!(names.len(), 19);

        let prompts: Vec<String> = prompts()
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["name"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(prompts.len(), 5);
        assert!(prompts.contains(&"instrument_review".to_string()));
    }

    #[test]
    fn prompts_get_renders_the_requested_scope() {
        let reply = prompt_get(&json!({
            "name": "instrument_review",
            "arguments": {"symbol": "XAUUSD"},
        }))
        .unwrap();
        let text = reply["messages"][0]["content"]["text"].as_str().unwrap();
        assert!(text.contains("XAUUSD instrument"));
        assert!(text.contains("symbol=\"XAUUSD\""));
        assert!(prompt_get(&json!({"name": "nope"})).is_err());
    }

    #[test]
    fn logs_annotates_searches_and_reports_a_trade() {
        let server = server("flow");
        let logged = call(
            &server,
            "log_trade",
            json!({
                "symbol": "EURUSD", "direction": "long", "entry_price": 1.1, "exit_price": 1.105,
                "volume": 0.1, "pnl": 50.0, "open_time": "2026-11-20T09:00", "close_time": "2026-11-20T10:00",
            }),
        );
        let id = logged["trade"]["id"].as_i64().unwrap();
        assert!(logged["warnings"].is_array());
        assert_eq!(logged["trade"]["net_pnl"], 50.0);

        let annotated = call(
            &server,
            "annotate_trade",
            json!({"trade": "last", "setup": "Breakout", "emotions": ["Calm"], "notes": "clean entry"}),
        );
        assert_eq!(annotated["trade"]["id"], id);
        assert_eq!(annotated["trade"]["setup"], "Breakout");
        assert_eq!(annotated["trade"]["emotions"], json!(["Calm"]));

        // Notes and tags are appended, not replaced.
        let again = call(
            &server,
            "annotate_trade",
            json!({"trade": id.to_string(), "notes": "held to target", "emotions": ["Confident"]}),
        );
        assert_eq!(again["trade"]["notes"], "clean entry\n\nheld to target");
        assert_eq!(again["trade"]["emotions"], json!(["Calm", "Confident"]));

        let found = call(&server, "find_trades", json!({"period": "all", "symbol": "EURUSD"}));
        assert_eq!(found["total"], 1);
        assert_eq!(found["trades"][0]["setup"], "Breakout");

        let detail = call(&server, "get_trade", json!({"trade_id": id}));
        assert_eq!(detail["id"], id);
        assert!(detail["flags"].is_array());

        let performance = call(&server, "get_performance", json!({"period": "all", "group_by": ["session"]}));
        assert_eq!(performance["summary"]["trades"], 1);
        assert!(performance["by_session"].is_array());

        let context = call(&server, "get_coaching_context", json!({"period": "all"}));
        assert_eq!(context["scope"], "all instruments");
        assert_eq!(context["summary"]["trades"], 1);
        assert_eq!(context["journal_notes"].as_array().unwrap().len(), 1);
        assert!(context["trading_rules"].as_str().unwrap().contains("none written"));

        let note = call(&server, "write_day_note", json!({"day": "2026-11-20", "mood": "focused"}));
        assert_eq!(note["mood"], "focused");
        let notes = call(&server, "get_day_notes", json!({"date_from": "2026-11-01", "date_to": "2026-11-30"}));
        assert_eq!(notes["notes"][0]["mood"], "focused");
        let accounts = call(&server, "get_accounts", json!({}));
        assert!(accounts["accounts"].as_array().unwrap().iter().any(|a| a["source"] == "manual"));

        let report = call(
            &server,
            "save_ai_report",
            json!({"report": {"kind": "weekly", "title": "Week 47", "summary": "Solid week."}}),
        );
        assert!(report["id"].as_i64().unwrap() > 0);

        // The web UI reads these fields, so a report saved without them must still have them.
        let conn = crate::db::open(&server.cfg).unwrap();
        let (content, source): (String, String) = conn
            .query_row("SELECT content, source FROM ai_reports ORDER BY id DESC LIMIT 1", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        let content: Value = serde_json::from_str(&content).unwrap();
        assert_eq!(content["weaknesses"], json!([]));
        assert_eq!(content["discipline_score"], Value::Null);
        assert_eq!(source, "claude-mcp");

        let feedback = call(&server, "save_trade_feedback", json!({"trade_id": id, "feedback": "Good stop."}));
        assert_eq!(feedback["saved"], id);
        let detail = call(&server, "get_trade", json!({"trade_id": id}));
        assert_eq!(detail["journal"]["ai_feedback"], "Good stop.");
    }

    #[test]
    fn screenshots_are_returned_as_images() {
        let server = server("shots");
        let logged = call(
            &server,
            "log_trade",
            json!({"symbol": "EURUSD", "direction": "long", "entry_price": 1.1, "volume": 0.1}),
        );
        let id = logged["trade"]["id"].as_i64().unwrap();

        let empty = server
            .handle(&json!({
                "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": {"name": "get_screenshot", "arguments": {"trade_id": id}},
            }))
            .unwrap();
        assert_eq!(empty["result"]["isError"], false);
        assert!(empty["result"]["content"][0]["text"].as_str().unwrap().contains("no screenshots"));

        let dir = server.cfg.screenshots_dir().join(id.to_string());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("shot.png"), b"png-bytes").unwrap();
        let conn = crate::db::open(&server.cfg).unwrap();
        conn.execute(
            "INSERT INTO screenshots (trade_id, filename, caption, created_at)
             VALUES (?1, ?2, 'Chart', datetime('now'))",
            rusqlite::params![id, format!("{id}/shot.png")],
        )
        .unwrap();

        let reply = server
            .handle(&json!({
                "jsonrpc": "2.0", "id": 2, "method": "tools/call",
                "params": {"name": "get_screenshot", "arguments": {"trade_id": id}},
            }))
            .unwrap();
        let content = reply["result"]["content"].as_array().unwrap();
        assert_eq!(content[0]["type"], "image");
        assert_eq!(content[0]["mimeType"], "image/png");
        assert_eq!(content[0]["data"], "cG5nLWJ5dGVz");
        assert_eq!(content[1]["text"], "Chart");
    }

    #[test]
    fn unknown_tools_and_methods_are_reported() {
        let server = server("errors");
        let message = json!({
            "jsonrpc": "2.0", "id": 7, "method": "tools/call",
            "params": {"name": "nope", "arguments": {}},
        });
        let reply = server.handle(&message).unwrap();
        assert_eq!(reply["result"]["isError"], true);
        assert!(reply["result"]["content"][0]["text"].as_str().unwrap().contains("Unknown tool"));

        let reply = server.handle(&json!({"jsonrpc": "2.0", "id": 8, "method": "nope"})).unwrap();
        assert_eq!(reply["error"]["code"], -32601);
    }
}
