//! Monthly P&L calendar, bucketed by close date in the display timezone.

use std::collections::HashMap;

use chrono::{Datelike, Duration, NaiveDate};
use rusqlite::Connection;
use serde_json::{json, Value};

use crate::analytics::{compact_summary, daily_pnl, DayStat};
use crate::journal::day_notes_between;
use crate::model::DayNote;
use crate::trades::{get_tz, load_rows, TradeFilter};
use crate::util::{db_date, round_n};

pub fn month_bounds(year: i32, month: u32) -> (NaiveDate, NaiveDate) {
    let first = NaiveDate::from_ymd_opt(year, month, 1).unwrap_or_else(|| NaiveDate::from_ymd_opt(1970, 1, 1).unwrap());
    let (ny, nm) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    let next = NaiveDate::from_ymd_opt(ny, nm, 1).unwrap_or(first);
    let last = next.pred_opt().unwrap_or(first);
    (first, last)
}

pub fn month_calendar(
    conn: &Connection,
    year: i32,
    month: u32,
    account_ids: Option<Vec<i64>>,
) -> Result<Value, String> {
    let tz = get_tz(conn);
    let (first, last) = month_bounds(year, month);
    let grid_start = first - Duration::days(first.weekday().num_days_from_monday() as i64); // Monday
    let grid_end = last + Duration::days(6 - last.weekday().num_days_from_monday() as i64); // Sunday

    let rows = load_rows(
        conn,
        Some(&TradeFilter {
            date_from: Some(grid_start),
            date_to: Some(grid_end),
            account_ids,
            ..Default::default()
        }),
    )?;
    let days = daily_pnl(&rows, tz);
    let day_map: HashMap<String, &DayStat> = days.iter().map(|d| (d.date.clone(), d)).collect();
    let notes = day_notes_between(conn, grid_start, grid_end);
    let note_map: HashMap<String, &DayNote> = notes.iter().map(|n| (db_date(n.date), n)).collect();
    let month_rows: Vec<crate::analytics::TradeRow> = rows
        .iter()
        .filter(|r| {
            let local = r.close_time.with_timezone(&tz).date_naive();
            first <= local && local <= last
        })
        .cloned()
        .collect();

    let mut weeks: Vec<Value> = Vec::new();
    let mut traded: Vec<Value> = Vec::new();
    let mut d = grid_start;
    while d <= grid_end {
        let mut week_days: Vec<Value> = Vec::new();
        for _ in 0..7 {
            let key = db_date(d);
            let info = day_map.get(&key);
            let note = note_map.get(&key);
            let net_pnl = info.map(|i| i.net_pnl).unwrap_or(0.0);
            let trades = info.map(|i| i.trades).unwrap_or(0);
            let wins = info.map(|i| i.wins).unwrap_or(0);
            let losses = info.map(|i| i.losses).unwrap_or(0);
            let win_rate = if trades > 0 {
                json!(round_n(wins as f64 / trades as f64, 3))
            } else {
                Value::Null
            };
            let has_note = note.map_or(false, |n| {
                n.pre_session_plan.as_deref().map_or(false, |s| !s.is_empty())
                    || n.post_session_review.as_deref().map_or(false, |s| !s.is_empty())
            });
            let day = json!({
                "date": key,
                "in_month": d.month() == month,
                "net_pnl": net_pnl,
                "trades": trades,
                "wins": wins,
                "losses": losses,
                "win_rate": win_rate,
                "has_note": has_note,
                "mood": note.and_then(|n| n.mood.clone()),
            });
            if d.month() == month && trades > 0 {
                traded.push(day.clone());
            }
            week_days.push(day);
            d += Duration::days(1);
        }
        let in_month: Vec<&Value> = week_days
            .iter()
            .filter(|x| x["in_month"].as_bool().unwrap_or(false))
            .collect();
        let net_pnl = round_n(in_month.iter().map(|x| x["net_pnl"].as_f64().unwrap_or(0.0)).sum(), 2);
        let trades: i64 = in_month.iter().map(|x| x["trades"].as_i64().unwrap_or(0)).sum();
        let trading_days = in_month.iter().filter(|x| x["trades"].as_i64().unwrap_or(0) > 0).count();
        weeks.push(json!({
            "week_start": week_days[0]["date"],
            "days": week_days,
            "net_pnl": net_pnl,
            "trades": trades,
            "trading_days": trading_days,
        }));
    }

    let best_day = traded
        .iter()
        .reduce(|best, x| {
            if x["net_pnl"].as_f64().unwrap_or(0.0) > best["net_pnl"].as_f64().unwrap_or(0.0) {
                x
            } else {
                best
            }
        })
        .cloned();
    let worst_day = traded
        .iter()
        .reduce(|worst, x| {
            if x["net_pnl"].as_f64().unwrap_or(0.0) < worst["net_pnl"].as_f64().unwrap_or(0.0) {
                x
            } else {
                worst
            }
        })
        .cloned();
    let max_abs_day = traded
        .iter()
        .map(|x| x["net_pnl"].as_f64().unwrap_or(0.0).abs())
        .reduce(f64::max);
    let summary = Value::Object(compact_summary(&month_rows));

    Ok(json!({
        "year": year,
        "month": month,
        "timezone": tz.to_string(),
        "summary": summary,
        "trading_days": traded.len(),
        "green_days": traded.iter().filter(|x| x["net_pnl"].as_f64().unwrap_or(0.0) > 0.0).count(),
        "red_days": traded.iter().filter(|x| x["net_pnl"].as_f64().unwrap_or(0.0) < 0.0).count(),
        "best_day": best_day,
        "worst_day": worst_day,
        "max_abs_day": max_abs_day.map(|v| json!(v)).unwrap_or_else(|| json!(0)),
        "weeks": weeks,
    }))
}
