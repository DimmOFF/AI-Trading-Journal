//! Bundles of numbers for the UI and for Claude's coaching reviews.

use std::collections::HashSet;

use chrono::{Datelike, Duration, NaiveDate, Utc};
use chrono_tz::Tz;
use rusqlite::Connection;
use serde_json::{json, Map, Value};

use crate::accounts::{account_overview, balance_curve};
use crate::analytics::{
    compact_summary, daily_pnl, day_stat_json, drawdown_stats, equity_curve, excursion_stats, group_stats,
    heatmap, instrument_verdict, macro_window, r_histogram, summarize, TradeRow,
};
use crate::behavior::{detect, mistake_cost};
use crate::insights::{insights_for, instrument_insights, overall_insights};
use crate::journal::{day_note_dict, day_notes_between};
use crate::model::Trade;
use crate::reports::{latest_instrument_section, list_reports};
use crate::settings::get_all_settings;
use crate::trades::{account_clause, get_tz, load_rows, local_day_start, query_trades, TradeFilter};
use crate::util::{db_date, round_n};

const PERIODS: [(&str, i64); 4] = [("week", 7), ("month", 30), ("quarter", 91), ("year", 365)];

/// Explicit dates win; otherwise 'week'/'month'/... ending today; 'all' or None means everything.
pub fn resolve_period(
    period: Option<&str>,
    date_from: Option<NaiveDate>,
    date_to: Option<NaiveDate>,
    today: NaiveDate,
) -> (Option<NaiveDate>, Option<NaiveDate>) {
    if date_from.is_some() || date_to.is_some() {
        return (date_from, date_to.or(Some(today)));
    }
    if let Some(period) = period {
        if let Some((_, days)) = PERIODS.iter().find(|(name, _)| *name == period) {
            return (Some(today - Duration::days(days - 1)), Some(today));
        }
    }
    (None, None)
}

pub fn instrument_breakdown(conn: &Connection, f: &TradeFilter) -> Result<Vec<Value>, String> {
    let tz = get_tz(conn);
    let rows = load_rows(conn, Some(f))?;
    let settings = get_all_settings(conn);
    let per = instrument_insights(&rows, tz);
    let mut out = Vec::new();
    for g in group_stats(&rows, "instrument", tz)? {
        let key = g["key"].as_str().unwrap_or("").to_string();
        let inst_rows: Vec<TradeRow> = rows.iter().filter(|r| r.instrument == key).cloned().collect();
        let s = summarize(&inst_rows);
        let insights: Vec<Value> = per
            .get(&key)
            .map(|items| items.iter().take(6).map(|i| i.to_dict()).collect())
            .unwrap_or_default();
        let flags: Vec<Value> = detect(&inst_rows, &settings, tz)
            .iter()
            .take(5)
            .map(|fl| fl.to_dict(10))
            .collect();
        out.push(json!({
            "instrument": key,
            "verdict": instrument_verdict(&s),
            "stats": s,
            "sessions": group_stats(&inst_rows, "session", tz)?,
            "directions": group_stats(&inst_rows, "direction", tz)?,
            "insights": insights,
            "flags": flags,
        }));
    }
    Ok(out)
}

/// What the position size calculator needs for this instrument: the value of
/// one point for one lot from the broker's tick value
/// (`tick_value * point / tick_size`) and the balance of the selected account.
fn size_spec(conn: &Connection, canonical: &str, f: &TradeFilter) -> Value {
    let account_id = f.account_ids.as_ref().and_then(|ids| ids.first()).copied();
    let spec = conn
        .query_row(
            "SELECT point, tick_size, tick_value, profit_ccy FROM symbols
             WHERE canonical = ?1 AND point > 0 AND tick_size > 0 AND tick_value > 0
               AND (?2 IS NULL OR account_id = ?2)
             ORDER BY id DESC LIMIT 1",
            rusqlite::params![canonical, account_id],
            |r| {
                Ok((
                    r.get::<_, f64>(0)?,
                    r.get::<_, f64>(1)?,
                    r.get::<_, f64>(2)?,
                    r.get::<_, Option<String>>(3)?,
                ))
            },
        )
        .ok();
    let Some((point, tick_size, tick_value, currency)) = spec else {
        return Value::Null;
    };
    let balance = account_id.and_then(|id| {
        conn.query_row("SELECT balance FROM accounts WHERE id = ?1", [id], |r| r.get::<_, Option<f64>>(0))
            .ok()
            .flatten()
    });
    json!({
        "point": point,
        "tick_size": tick_size,
        "tick_value": tick_value,
        "point_value": round_n(tick_value * point / tick_size, 4),
        "currency": currency,
        "balance": balance,
    })
}

pub fn instrument_detail(conn: &Connection, symbol: &str, f: &TradeFilter) -> Result<Value, String> {
    let tz = get_tz(conn);
    let mut f = f.clone();
    f.instrument = Some(symbol.to_string());
    let rows = load_rows(conn, Some(&f))?;
    let settings = get_all_settings(conn);
    let s = summarize(&rows);
    let instrument = rows
        .first()
        .map(|r| r.instrument.clone())
        .unwrap_or_else(|| symbol.to_uppercase());
    let mut breakdowns = Map::new();
    for by in ["session", "weekday", "direction", "setup", "close_reason", "hold", "emotion", "mistake"] {
        breakdowns.insert(by.into(), Value::Array(group_stats(&rows, by, tz)?));
    }
    let insight_scope = rows.first().map(|r| r.instrument.clone()).unwrap_or_else(|| symbol.to_string());
    Ok(json!({
        "instrument": instrument,
        "verdict": instrument_verdict(&s),
        "stats": s,
        "equity": equity_curve(&rows),
        "breakdowns": Value::Object(breakdowns),
        "insights": insights_for(&insight_scope, &rows, tz).iter().map(|i| i.to_dict()).collect::<Vec<_>>(),
        "flags": detect(&rows, &settings, tz).iter().map(|fl| fl.to_dict(50)).collect::<Vec<_>>(),
        "size": size_spec(conn, &instrument, &f),
        "ai": latest_instrument_section(conn, symbol),
    }))
}

fn digest(t: &Trade, tz: Tz) -> Value {
    let j = t.journal.as_ref();
    json!({
        "id": t.id,
        "instrument": t.instrument,
        "direction": t.direction,
        "closed": t.close_time.map(|d| d.with_timezone(&tz).format("%Y-%m-%d %H:%M").to_string()),
        "net": t.net_pnl,
        "r": t.r_multiple.map(|v| round_n(v, 2)),
        "setup": j.and_then(|j| j.setup.clone()),
        "emotions": j.map(|j| j.emotions.clone()).unwrap_or_default(),
        "mistakes": j.map(|j| j.mistakes.clone()).unwrap_or_default(),
        "notes": j
            .and_then(|j| j.notes.clone())
            .map(|n| n.chars().take(240).collect::<String>())
            .unwrap_or_default(),
        "rating": j.and_then(|j| j.rating),
        "followed_plan": j.and_then(|j| j.followed_plan),
    })
}

/// Everything a coach needs to review a period, kept compact for an LLM.
pub fn coaching_context(
    conn: &Connection,
    period: Option<&str>,
    date_from: Option<NaiveDate>,
    date_to: Option<NaiveDate>,
    symbol: Option<&str>,
) -> Result<Value, String> {
    let tz = get_tz(conn);
    let today = Utc::now().with_timezone(&tz).date_naive();
    let (start, end) = resolve_period(period, date_from, date_to, today);
    let scope = TradeFilter {
        date_from: start,
        date_to: end,
        instrument: symbol.map(str::to_string),
        ..Default::default()
    };
    let rows = load_rows(conn, Some(&scope))?;
    let settings = get_all_settings(conn);

    let previous = match (start, end) {
        (Some(start), Some(end)) => {
            let span = (end - start).num_days() + 1;
            let prev = TradeFilter {
                date_from: Some(start - Duration::days(span)),
                date_to: Some(start - Duration::days(1)),
                instrument: symbol.map(str::to_string),
                ..Default::default()
            };
            Value::Object(compact_summary(&load_rows(conn, Some(&prev))?))
        }
        _ => Value::Null,
    };

    let (trades, _) = query_trades(conn, &scope, "-time", Some(400), 0)?;
    let annotated: Vec<&Trade> = trades
        .iter()
        .filter(|t| {
            t.journal.as_ref().map_or(false, |j| {
                j.notes.as_deref().map_or(false, |n| !n.is_empty())
                    || !j.emotions.is_empty()
                    || !j.mistakes.is_empty()
                    || j.setup.is_some()
            })
        })
        .collect();
    let mut by_pnl = trades.clone();
    by_pnl.sort_by(|a, b| a.net_pnl.partial_cmp(&b.net_pnl).unwrap_or(std::cmp::Ordering::Equal));
    let best: Vec<Value> = by_pnl
        .iter()
        .rev()
        .take(5)
        .filter(|t| t.net_pnl > 0.0)
        .map(|t| digest(t, tz))
        .collect();
    let worst: Vec<Value> = by_pnl
        .iter()
        .take(5)
        .filter(|t| t.net_pnl < 0.0)
        .map(|t| digest(t, tz))
        .collect();

    let mut notes = day_notes_between(
        conn,
        start.unwrap_or_else(|| NaiveDate::from_ymd_opt(1970, 1, 1).unwrap()),
        end.unwrap_or(today),
    );
    notes.sort_by_key(|n| n.date);
    let skip = notes.len().saturating_sub(14);
    let day_notes: Vec<Value> = notes[skip..]
        .iter()
        .map(|n| day_note_dict(Some(n), n.date))
        .collect();

    let previous_report = match list_reports(conn, 1, None).into_iter().next() {
        Some(r) => json!({
            "id": r.id,
            "kind": r.kind,
            "title": r.title,
            "created_at": crate::util::iso(r.created_at, chrono_tz::UTC),
            "period_start": r.period_start.map(db_date),
            "period_end": r.period_end.map(db_date),
            "symbol": r.symbol,
            "summary": r.summary,
            "strengths": r.content.get("strengths").cloned().unwrap_or_else(|| json!([])),
            "weaknesses": r.content.get("weaknesses").cloned().unwrap_or_else(|| json!([])),
            "discipline_score": r.content.get("discipline_score").cloned().unwrap_or(Value::Null),
            "progress_vs_previous": r.content.get("progress_vs_previous").cloned().unwrap_or(Value::Null),
            "action_plan": r.content.get("action_plan").cloned().unwrap_or_else(|| json!([])),
        }),
        None => Value::Null,
    };

    let instruments: Vec<Value> = instrument_breakdown(conn, &scope)?
        .into_iter()
        .map(|item| {
            let mut item = item;
            if let Some(map) = item.as_object_mut() {
                map.remove("sessions");
                map.remove("directions");
            }
            item
        })
        .collect();

    let mut out = Map::new();
    out.insert(
        "period".into(),
        json!({"from": start.map(db_date), "to": end.map(db_date), "timezone": tz.to_string()}),
    );
    out.insert(
        "scope".into(),
        json!(symbol.map(|s| s.to_uppercase()).unwrap_or_else(|| "all instruments".into())),
    );
    out.insert("summary".into(), summarize(&rows));
    out.insert("previous_period".into(), previous);
    out.insert("instruments".into(), Value::Array(instruments));
    for by in ["session", "weekday", "direction", "setup", "close_reason", "hold", "emotion", "mistake"] {
        out.insert(format!("by_{by}"), json!(group_stats(&rows, by, tz)?));
    }
    out.insert(
        "behaviour_flags".into(),
        json!(detect(&rows, &settings, tz)
            .iter()
            .map(|f| f.to_dict(15))
            .collect::<Vec<_>>()),
    );
    out.insert(
        "insights".into(),
        json!(overall_insights(&rows, tz, 20)
            .iter()
            .map(|i| i.to_dict())
            .collect::<Vec<_>>()),
    );
    out.insert("best_trades".into(), Value::Array(best));
    out.insert("worst_trades".into(), Value::Array(worst));
    out.insert(
        "journal_notes".into(),
        json!(annotated.iter().take(40).map(|t| digest(t, tz)).collect::<Vec<_>>()),
    );
    out.insert(
        "untagged_trades".into(),
        json!(trades
            .iter()
            .filter(|t| t.journal.as_ref().and_then(|j| j.setup.as_ref()).is_none())
            .count()),
    );
    out.insert("day_notes".into(), Value::Array(day_notes));
    let rules = settings.get("trading_rules").and_then(|v| v.as_str()).unwrap_or("").trim();
    out.insert(
        "trading_rules".into(),
        json!(if rules.is_empty() { "(none written yet — suggest some)" } else { rules }),
    );
    out.insert("previous_report".into(), previous_report);
    Ok(Value::Object(out))
}

/// Summary of the equally long period just before this one, for deltas.
fn _previous(conn: &Connection, f: &TradeFilter) -> Result<Option<Value>, String> {
    let (Some(from), Some(to)) = (f.date_from, f.date_to) else {
        return Ok(None);
    };
    let span = (to - from).num_days() + 1;
    let prev = TradeFilter {
        date_from: Some(from - Duration::days(span)),
        date_to: Some(from - Duration::days(1)),
        account_ids: f.account_ids.clone(),
        ..Default::default()
    };
    let rows = load_rows(conn, Some(&prev))?;
    if rows.is_empty() {
        return Ok(None);
    }
    let mut out = Map::new();
    out.insert("from".into(), json!(db_date(prev.date_from.unwrap())));
    out.insert("to".into(), json!(db_date(prev.date_to.unwrap())));
    if let Value::Object(summary) = summarize(&rows) {
        out.extend(summary);
    }
    out.insert("by_setup".into(), json!(group_stats(&rows, "setup", get_tz(conn))?));
    Ok(Some(Value::Object(out)))
}

/// The daily stop from settings. A zero count or percentage turns that limit
/// off; the loss limit is a negative amount, so `net <= limit_loss` is a lost day.
fn daily_limits(trades: usize, net: f64, balance: Option<f64>, settings: &Value) -> Value {
    let limit_trades = crate::settings::as_i64(&settings["max_trades_per_day"]);
    let pct = crate::settings::as_f64(&settings["max_daily_loss_pct"]);
    let limit_loss = match balance {
        Some(b) if pct > 0.0 && b > 0.0 => Some(round_n(-pct / 100.0 * b, 2)),
        _ => None,
    };
    json!({
        "limit_trades": limit_trades,
        "limit_loss": limit_loss,
        "trade_limit_hit": limit_trades > 0 && trades as i64 >= limit_trades,
        "loss_limit_hit": limit_loss.is_some_and(|l| net <= l),
    })
}

fn note_streak(dates: &HashSet<NaiveDate>, today: NaiveDate) -> i64 {
    // Today may not be written yet, so the streak may end yesterday.
    let mut day = if dates.contains(&today) { today } else { today - Duration::days(1) };
    let mut streak = 0;
    while dates.contains(&day) {
        streak += 1;
        day -= Duration::days(1);
    }
    streak
}

/// This week's numbers against the goals in settings (a zero goal is off) and
/// the run of consecutive days with a day note. The profit target is a share
/// of the balance before this week's trading.
fn week_progress(
    conn: &Connection,
    f: &TradeFilter,
    balance: Option<f64>,
    settings: &Value,
) -> Result<Value, String> {
    let tz = get_tz(conn);
    let today = Utc::now().with_timezone(&tz).date_naive();
    let monday = today - Duration::days(today.weekday().num_days_from_monday() as i64);
    let rows = load_rows(
        conn,
        Some(&TradeFilter {
            date_from: Some(monday),
            date_to: Some(today),
            account_ids: f.account_ids.clone(),
            ..Default::default()
        }),
    )?;
    let s = summarize(&rows);
    let net = s["net_pnl"].as_f64().unwrap_or(0.0);
    let goal_pct = crate::settings::as_f64(&settings["weekly_goal_pct"]);
    let goal_money = match balance {
        Some(b) if goal_pct > 0.0 && b - net > 0.0 => Some(round_n(goal_pct / 100.0 * (b - net), 2)),
        _ => None,
    };
    let dates: HashSet<NaiveDate> = day_notes_between(conn, today - Duration::days(365), today)
        .iter()
        .map(|n| n.date)
        .collect();
    Ok(json!({
        "from": db_date(monday),
        "net_pnl": s["net_pnl"],
        "trades": rows.len(),
        "avg_r": s["avg_r"],
        "goal_pct": goal_pct,
        "goal_money": goal_money,
        "trade_goal": crate::settings::as_i64(&settings["weekly_trade_goal"]),
        "min_avg_r": crate::settings::as_f64(&settings["weekly_min_avg_r"]),
        "note_streak": note_streak(&dates, today),
    }))
}

/// Sync health for the dashboard: hours since any MT5 account last reported
/// (the latest one wins, since one terminal can serve several accounts) and
/// closed trades from the last 30 days with no journal entry.
fn sync_health(conn: &Connection, f: &TradeFilter) -> Value {
    let (scope, params) = account_clause("id", f.account_ids.as_deref());
    let silent_hours: Option<f64> = conn
        .query_row(
            &format!(
                "SELECT (julianday('now') - julianday(MAX(ea_seen_at))) * 24 FROM accounts
                 WHERE source = 'mt5' AND ea_seen_at IS NOT NULL{scope}"
            ),
            rusqlite::params_from_iter(params.iter()),
            |r| r.get(0),
        )
        .ok()
        .flatten();
    let (scope, params) = account_clause("t.account_id", f.account_ids.as_deref());
    let unnoted: i64 = conn
        .query_row(
            &format!(
                "SELECT COUNT(*) FROM trades t LEFT JOIN trade_journal j ON j.trade_id = t.id
                 WHERE t.status = 'closed' AND j.trade_id IS NULL
                   AND t.close_time >= datetime('now', '-30 days'){scope}"
            ),
            rusqlite::params_from_iter(params.iter()),
            |r| r.get(0),
        )
        .unwrap_or(0);
    json!({
        "ea_silent_hours": silent_hours.map(|h| round_n(h.max(0.0), 1)),
        "unnoted_trades": unnoted,
    })
}

/// Sessions with no trades in the period still get a row, so a configured market
/// never drops off the dashboard because its hours had no trades.
fn session_breakdown(rows: &[TradeRow], tz: Tz, settings: &Value) -> Result<Vec<Value>, String> {
    let mut groups = group_stats(rows, "session", tz)?;
    for s in settings["sessions"].as_array().into_iter().flatten() {
        let Some(name) = s["name"].as_str() else { continue };
        if groups.iter().any(|g| g["key"].as_str() == Some(name)) {
            continue;
        }
        let mut zero = compact_summary(&[]);
        zero.insert("key".into(), json!(name));
        groups.push(Value::Object(zero));
    }
    Ok(groups)
}

pub fn dashboard(conn: &Connection, f: &TradeFilter) -> Result<Value, String> {
    let tz = get_tz(conn);
    let rows = load_rows(conn, Some(f))?;
    let latest = list_reports(conn, 1, None).into_iter().next();
    let today = Utc::now().with_timezone(&tz).date_naive();
    let today_rows = load_rows(
        conn,
        Some(&TradeFilter {
            date_from: Some(today),
            date_to: Some(today),
            account_ids: f.account_ids.clone(),
            ..Default::default()
        }),
    )?;
    let start = f.date_from.map(|d| local_day_start(d, tz));
    let end = f.date_to.map(|d| local_day_start(d.succ_opt().unwrap_or(d), tz));
    let (scope, scope_params) = account_clause("account_id", f.account_ids.as_deref());
    let (open_trades, floating): (i64, f64) = conn
        .query_row(
            &format!(
                "SELECT COUNT(*), COALESCE(SUM(floating_pnl), 0.0) FROM trades
                 WHERE status = 'open'{scope}"
            ),
            rusqlite::params_from_iter(scope_params.iter()),
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or((0, 0.0));
    let today_net: f64 = today_rows.iter().map(|r| r.net_pnl).sum();
    let account = account_overview(conn, f.account_ids.as_deref());
    let balance = account["total"]["balance"].as_f64();
    let settings = get_all_settings(conn);
    let mut today = daily_limits(today_rows.len(), today_net, balance, &settings);
    today["net_pnl"] = json!(crate::util::round_n(today_net, 2));
    today["trades"] = json!(today_rows.len());
    today["floating"] = json!(crate::util::round_n(floating, 2));
    let mut daily: Vec<Value> = daily_pnl(&rows, tz).iter().map(day_stat_json).collect();
    daily.sort_by(|a, b| a["date"].as_str().unwrap_or("").cmp(b["date"].as_str().unwrap_or("")));
    let flags = detect(&rows, &settings, tz);

    Ok(json!({
        "period": {
            "from": f.date_from.map(db_date),
            "to": f.date_to.map(db_date),
        },
        "account": account,
        "balance": balance_curve(conn, start, end, f.account_ids.as_deref()),
        "previous": _previous(conn, f)?,
        "today": today,
        "week": week_progress(conn, f, balance, &settings)?,
        "health": sync_health(conn, f),
        "summary": summarize(&rows),
        "equity": equity_curve(&rows),
        "daily": daily,
        "by_instrument": group_stats(&rows, "instrument", tz)?,
        "by_session": session_breakdown(&rows, tz, &settings)?,
        "by_setup": group_stats(&rows, "setup", tz)?,
        "heatmap": heatmap(&rows, tz),
        "macro": macro_window(&rows, tz),
        "r_histogram": r_histogram(&rows),
        "drawdown": drawdown_stats(&rows, tz),
        "excursions": excursion_stats(&rows),
        "insights": overall_insights(&rows, tz, 6).iter().map(|i| i.to_dict()).collect::<Vec<_>>(),
        "flags": flags.iter().take(5).map(|fl| fl.to_dict(10)).collect::<Vec<_>>(),
        "mistake_cost": mistake_cost(&flags, &rows, tz),
        "open_trades": open_trades,
        "latest_report": latest.map(|r| json!({
            "id": r.id,
            "title": r.title,
            "created_at": crate::util::iso(r.created_at, chrono_tz::UTC),
            "summary": r.summary,
            "action_plan": r.content.get("action_plan").cloned().unwrap_or_else(|| json!([])),
        })),
    }))
}

#[allow(dead_code)]
fn _compact(rows: &[TradeRow]) -> Value {
    Value::Object(compact_summary(rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_spec_reads_the_point_value_of_the_selected_account() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("schema.sql")).unwrap();
        conn.execute(
            "INSERT INTO accounts (id, source, login, server, name, currency, utc_offset_sec, created_at, balance)
             VALUES (1, 'mt5', '1', 'S', 'a', 'USD', 0, '2026-01-01', 5000.0)",
            [],
        )
        .unwrap();
        // XAUUSD: a 0.01 move is one point and one tick worth $1 on one lot.
        conn.execute(
            "INSERT INTO symbols (id, account_id, symbol, canonical, point, tick_size, tick_value, profit_ccy)
             VALUES (1, 1, 'XAUUSD.m', 'XAUUSD', 0.01, 0.01, 1.0, 'USD')",
            [],
        )
        .unwrap();
        // A second account with another contract size must not leak in.
        conn.execute(
            "INSERT INTO accounts (id, source, login, server, name, currency, utc_offset_sec, created_at, balance)
             VALUES (2, 'mt5', '2', 'S', 'b', 'USD', 0, '2026-01-01', 9000.0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO symbols (id, account_id, symbol, canonical, point, tick_size, tick_value, profit_ccy)
             VALUES (2, 2, 'XAUUSD', 'XAUUSD', 0.01, 0.01, 10.0, 'USD')",
            [],
        )
        .unwrap();

        let f = TradeFilter { account_ids: Some(vec![1]), ..Default::default() };
        let size = size_spec(&conn, "XAUUSD", &f);
        assert_eq!(size["point_value"], 1.0);
        assert_eq!(size["balance"], 5000.0);
        assert_eq!(size["currency"], "USD");

        let all = TradeFilter::default();
        assert_eq!(size_spec(&conn, "XAUUSD", &all)["point_value"], 10.0);
        assert!(size_spec(&conn, "EURUSD", &all).is_null());
    }

    #[test]
    fn daily_limits_flag_a_reached_trade_or_loss_limit() {
        let s = json!({"max_trades_per_day": 6, "max_daily_loss_pct": 2.0});
        let ok = daily_limits(5, -10.0, Some(1000.0), &s);
        assert_eq!(ok["limit_trades"], 6);
        assert_eq!(ok["limit_loss"], -20.0);
        assert_eq!(ok["trade_limit_hit"], false);
        assert_eq!(ok["loss_limit_hit"], false);

        // The limit is a stop: reaching it is already the signal.
        let hit = daily_limits(6, -20.0, Some(1000.0), &s);
        assert_eq!(hit["trade_limit_hit"], true);
        assert_eq!(hit["loss_limit_hit"], true);

        // 0 turns both off, and a missing balance leaves no loss limit.
        let off = json!({"max_trades_per_day": 0, "max_daily_loss_pct": 0});
        let none = daily_limits(99, -500.0, None, &off);
        assert_eq!(none["trade_limit_hit"], false);
        assert_eq!(none["loss_limit_hit"], false);
        assert!(none["limit_loss"].is_null());
    }

    #[test]
    fn note_streak_counts_back_from_today_or_yesterday() {
        let today = NaiveDate::from_ymd_opt(2026, 11, 26).unwrap();
        let days = |offsets: &[i64]| -> HashSet<NaiveDate> {
            offsets.iter().map(|n| today - Duration::days(*n)).collect()
        };
        assert_eq!(note_streak(&days(&[0, 1, 2]), today), 3);
        // Nothing written today yet: the streak still ends yesterday.
        assert_eq!(note_streak(&days(&[1, 2]), today), 2);
        assert_eq!(note_streak(&days(&[2, 3]), today), 0);
        assert_eq!(note_streak(&days(&[]), today), 0);
    }

    #[test]
    fn sync_health_counts_silent_hours_and_unnoted_trades() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("schema.sql")).unwrap();
        conn.execute(
            "INSERT INTO accounts (id, source, name, currency, utc_offset_sec, created_at, ea_seen_at)
             VALUES (1, 'mt5', 'a', 'USD', 0, '2026-01-01', datetime('now', '-5 hours'))",
            [],
        )
        .unwrap();
        let trade = "INSERT INTO trades (id, account_id, source, leg, symbol, instrument, direction, status, volume,
             open_time, close_time, entry_price, commission, swap, gross_pnl, net_pnl, created_at, updated_at)
             VALUES (?1, 1, 'mt5', 0, 'EURUSD', 'EURUSD', 'long', 'closed', 1.0,
             datetime('now', '-1 day'), datetime('now', '-1 day'), 1.0, 0, 0, -10, -10, datetime('now'), datetime('now'))";
        conn.execute(trade, [1]).unwrap();
        conn.execute(trade, [2]).unwrap();
        conn.execute(
            "INSERT INTO trade_journal (trade_id, emotions, mistakes, updated_at)
             VALUES (1, '[]', '[]', datetime('now'))",
            [],
        )
        .unwrap();

        let health = sync_health(&conn, &TradeFilter::default());
        let hours = health["ea_silent_hours"].as_f64().unwrap();
        assert!((4.9..=5.1).contains(&hours), "hours {hours}");
        assert_eq!(health["unnoted_trades"], 1);
    }

    #[test]
    fn week_progress_turns_a_percentage_goal_into_money() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("schema.sql")).unwrap();
        let settings = json!({"weekly_goal_pct": 2.0, "weekly_trade_goal": 10, "weekly_min_avg_r": 0.5});
        let week = week_progress(&conn, &TradeFilter::default(), Some(1000.0), &settings).unwrap();
        assert_eq!(week["goal_money"], 20.0);
        assert_eq!(week["trade_goal"], 10);
        assert_eq!(week["min_avg_r"], 0.5);
        assert_eq!(week["trades"], 0);
        assert_eq!(week["note_streak"], 0);
    }

    #[test]
    fn coaching_context_carries_the_previous_reports_scope() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("schema.sql")).unwrap();
        conn.execute(
            "INSERT INTO ai_reports (created_at, kind, period_start, period_end, title, summary, content, source)
             VALUES (datetime('now'), 'weekly', '2026-11-16', '2026-11-22', 'Week 47', 'Solid week.',
                     '{\"action_plan\": [\"Cut the overtrading\"], \"discipline_score\": 7}', 'claude-mcp')",
            [],
        )
        .unwrap();
        let context = coaching_context(&conn, Some("week"), None, None, None).unwrap();
        assert_eq!(context["previous_report"]["period_start"], "2026-11-16");
        assert_eq!(context["previous_report"]["summary"], "Solid week.");
        assert_eq!(context["previous_report"]["discipline_score"], 7);
        assert_eq!(context["previous_report"]["action_plan"][0], "Cut the overtrading");
    }
}
