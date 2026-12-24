//! Performance statistics over closed trades. Pure functions, no database access.

use std::collections::HashMap;

use chrono::{DateTime, Datelike, Duration, Timelike, Utc};
use chrono_tz::Tz;
use serde_json::{json, Map, Value};

use crate::model::Trade;
use crate::util::{fmean, median, round_n};

pub const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
pub const HOLD_BUCKETS: [(f64, &str); 6] = [
    (5.0 * 60.0, "<5m"),
    (30.0 * 60.0, "5–30m"),
    (2.0 * 3600.0, "30m–2h"),
    (8.0 * 3600.0, "2–8h"),
    (24.0 * 3600.0, "8h–1d"),
    (f64::INFINITY, ">1d"),
];
pub const GROUPINGS: [&str; 12] = [
    "instrument", "direction", "session", "weekday", "hour", "setup", "emotion", "mistake",
    "close_reason", "hold", "month", "source",
];

#[derive(Clone, Debug)]
pub struct TradeRow {
    pub id: i64,
    pub instrument: String,
    pub direction: String,
    pub source: String,
    pub open_time: DateTime<Utc>,
    pub close_time: DateTime<Utc>,
    pub volume: f64,
    pub net_pnl: f64,
    pub entry_price: f64,
    pub exit_price: Option<f64>,
    pub r_multiple: Option<f64>,
    pub points: Option<f64>,
    pub mfe_points: Option<f64>,
    pub mae_points: Option<f64>,
    pub holding_seconds: Option<i64>,
    pub session: Option<String>,
    pub close_reason: Option<String>,
    pub initial_sl: Option<f64>,
    pub final_sl: Option<f64>,
    pub risk_sl: Option<f64>,
    pub sl_source: Option<String>,
    pub sl_delay_seconds: Option<i64>,
    pub setup: Option<String>,
    pub emotions: Vec<String>,
    pub mistakes: Vec<String>,
    pub followed_plan: Option<bool>,
    pub has_notes: bool,
}

impl TradeRow {
    pub fn is_win(&self) -> bool {
        self.net_pnl > 0.0
    }
    pub fn is_loss(&self) -> bool {
        self.net_pnl < 0.0
    }
}

pub fn rows_from_trades(trades: &[Trade]) -> Vec<TradeRow> {
    let mut rows: Vec<TradeRow> = trades
        .iter()
        .filter(|t| t.status == "closed" && t.close_time.is_some())
        .map(|t| TradeRow {
            id: t.id,
            instrument: t.instrument.clone(),
            direction: t.direction.clone(),
            source: t.source.clone(),
            open_time: t.open_time,
            close_time: t.close_time.unwrap(),
            volume: t.volume,
            net_pnl: t.net_pnl,
            entry_price: t.entry_price,
            exit_price: t.exit_price,
            r_multiple: t.r_multiple,
            points: t.points,
            mfe_points: t.mfe_points,
            mae_points: t.mae_points,
            holding_seconds: t.holding_seconds,
            session: t.session.clone(),
            close_reason: t.close_reason.clone(),
            initial_sl: t.initial_sl,
            final_sl: t.final_sl,
            risk_sl: t.risk_sl,
            sl_source: t.sl_source.clone(),
            sl_delay_seconds: t.sl_delay_seconds,
            setup: t.journal.as_ref().and_then(|j| j.setup.clone()),
            emotions: t.journal.as_ref().map(|j| j.emotions.clone()).unwrap_or_default(),
            mistakes: t.journal.as_ref().map(|j| j.mistakes.clone()).unwrap_or_default(),
            followed_plan: t.journal.as_ref().and_then(|j| j.followed_plan),
            has_notes: t.journal.as_ref().map_or(false, |j| j.notes.is_some()),
        })
        .collect();
    rows.sort_by(|a, b| (a.close_time, a.id).cmp(&(b.close_time, b.id)));
    rows
}

fn r(x: f64, nd: usize) -> f64 {
    round_n(x, nd)
}

fn r_opt(x: Option<f64>, nd: usize) -> Value {
    match x {
        Some(v) => json!(r(v, nd)),
        None => Value::Null,
    }
}

fn opt_json(x: Option<f64>) -> Value {
    match x {
        Some(v) => json!(v),
        None => Value::Null,
    }
}

fn _streaks(rows: &[TradeRow]) -> (i64, i64) {
    let (mut best_w, mut best_l, mut cur_w, mut cur_l) = (0, 0, 0, 0);
    for r in rows {
        if r.is_win() {
            cur_w += 1;
            cur_l = 0;
        } else if r.is_loss() {
            cur_w = 0;
            cur_l += 1;
        }
        best_w = best_w.max(cur_w);
        best_l = best_l.max(cur_l);
    }
    (best_w, best_l)
}

pub fn max_drawdown(rows: &[TradeRow]) -> f64 {
    let (mut peak, mut equity, mut dd): (f64, f64, f64) = (0.0, 0.0, 0.0);
    for r in rows {
        equity += r.net_pnl;
        peak = peak.max(equity);
        dd = dd.max(peak - equity);
    }
    r(dd, 2)
}

pub fn summarize(rows: &[TradeRow]) -> Value {
    let n = rows.len();
    let wins: Vec<&TradeRow> = rows.iter().filter(|r| r.is_win()).collect();
    let losses: Vec<&TradeRow> = rows.iter().filter(|r| r.is_loss()).collect();
    let gross_profit: f64 = wins.iter().map(|r| r.net_pnl).sum();
    let gross_loss: f64 = losses.iter().map(|r| r.net_pnl).sum();
    let net = gross_profit + gross_loss;
    let avg_win = if wins.is_empty() { None } else { Some(gross_profit / wins.len() as f64) };
    let avg_loss = if losses.is_empty() { None } else { Some(gross_loss / losses.len() as f64) };
    let rs: Vec<f64> = rows.iter().filter_map(|r| r.r_multiple).collect();
    let hold_w: Vec<f64> = wins.iter().filter_map(|r| r.holding_seconds.map(|h| h as f64)).collect();
    let hold_l: Vec<f64> = losses.iter().filter_map(|r| r.holding_seconds.map(|h| h as f64)).collect();
    let (max_w, max_l) = _streaks(rows);

    let profit_factor = if gross_loss < 0.0 { Some(gross_profit / -gross_loss) } else { None };
    let payoff = match (avg_win, avg_loss) {
        (Some(w), Some(l)) if w != 0.0 && l != 0.0 => Some(w / -l),
        _ => None,
    };

    let mut m = Map::new();
    m.insert("trades".into(), json!(n));
    m.insert("wins".into(), json!(wins.len()));
    m.insert("losses".into(), json!(losses.len()));
    m.insert("breakeven".into(), json!(n - wins.len() - losses.len()));
    m.insert("win_rate".into(), if n > 0 { r_opt(Some(wins.len() as f64 / n as f64), 4) } else { Value::Null });
    m.insert("net_pnl".into(), json!(r(net, 2)));
    m.insert("gross_profit".into(), json!(r(gross_profit, 2)));
    m.insert("gross_loss".into(), json!(r(gross_loss, 2)));
    m.insert("profit_factor".into(), r_opt(profit_factor, 2));
    m.insert("expectancy".into(), if n > 0 { r_opt(Some(net / n as f64), 2) } else { Value::Null });
    m.insert("avg_win".into(), r_opt(avg_win, 2));
    m.insert("avg_loss".into(), r_opt(avg_loss, 2));
    m.insert("payoff_ratio".into(), r_opt(payoff, 2));
    m.insert(
        "largest_win".into(),
        r_opt(wins.iter().map(|r| r.net_pnl).reduce(f64::max), 2),
    );
    m.insert(
        "largest_loss".into(),
        r_opt(losses.iter().map(|r| r.net_pnl).reduce(f64::min), 2),
    );
    m.insert("avg_r".into(), r_opt(fmean(&rs), 2));
    m.insert("total_r".into(), if rs.is_empty() { Value::Null } else { json!(r(rs.iter().sum::<f64>(), 2)) });
    m.insert("trades_with_r".into(), json!(rs.len()));
    m.insert("avg_hold_win_min".into(), r_opt(fmean(&hold_w).map(|v| v / 60.0), 1));
    m.insert("avg_hold_loss_min".into(), r_opt(fmean(&hold_l).map(|v| v / 60.0), 1));
    m.insert("max_consecutive_wins".into(), json!(max_w));
    m.insert("max_consecutive_losses".into(), json!(max_l));
    m.insert("max_drawdown".into(), json!(max_drawdown(rows)));
    m.insert("long_trades".into(), json!(rows.iter().filter(|r| r.direction == "long").count()));
    m.insert("short_trades".into(), json!(rows.iter().filter(|r| r.direction == "short").count()));
    Value::Object(m)
}

pub fn compact_summary(rows: &[TradeRow]) -> Map<String, Value> {
    let s = summarize(rows);
    let keys = [
        "trades", "win_rate", "net_pnl", "profit_factor", "expectancy", "avg_r", "avg_win", "avg_loss",
    ];
    let mut out = Map::new();
    for k in keys {
        out.insert(k.into(), s.get(k).cloned().unwrap_or(Value::Null));
    }
    out
}

fn _hold_bucket(seconds: Option<i64>) -> String {
    let Some(seconds) = seconds else { return "unknown".into() };
    for (limit, label) in HOLD_BUCKETS {
        if (seconds as f64) < limit {
            return label.into();
        }
    }
    ">1d".into()
}

fn keys_for(r: &TradeRow, by: &str, tz: Tz) -> Vec<String> {
    match by {
        "instrument" => vec![r.instrument.clone()],
        "direction" => vec![r.direction.clone()],
        "session" => vec![r.session.clone().unwrap_or_else(|| "unknown".into())],
        "weekday" => vec![WEEKDAYS[r.open_time.with_timezone(&tz).weekday().num_days_from_monday() as usize].into()],
        "hour" => vec![format!("{:02}:00", r.open_time.with_timezone(&tz).hour())],
        "setup" => vec![r.setup.clone().unwrap_or_else(|| "(untagged)".into())],
        "close_reason" => vec![r.close_reason.clone().unwrap_or_else(|| "unknown".into())],
        "hold" => vec![_hold_bucket(r.holding_seconds)],
        "month" => vec![r.close_time.with_timezone(&tz).format("%Y-%m").to_string()],
        "source" => vec![r.source.clone()],
        "emotion" => {
            if r.emotions.is_empty() {
                vec!["(none)".into()]
            } else {
                r.emotions.clone()
            }
        }
        "mistake" => {
            if r.mistakes.is_empty() {
                vec!["(none)".into()]
            } else {
                r.mistakes.clone()
            }
        }
        _ => vec![],
    }
}

pub fn group_stats(rows: &[TradeRow], by: &str, tz: Tz) -> Result<Vec<Value>, String> {
    if !GROUPINGS.contains(&by) {
        return Err(format!("group_by must be one of {}", GROUPINGS.join(", ")));
    }
    // Keep first-seen order so ties sort like Python's stable sort.
    let mut order: Vec<String> = Vec::new();
    let mut groups: HashMap<String, Vec<usize>> = HashMap::new();
    for (idx, r) in rows.iter().enumerate() {
        for key in keys_for(r, by, tz) {
            if !groups.contains_key(&key) {
                order.push(key.clone());
            }
            groups.entry(key).or_default().push(idx);
        }
    }
    let mut out: Vec<Value> = order
        .iter()
        .map(|key| {
            let members: Vec<TradeRow> = groups[key].iter().map(|i| rows[*i].clone()).collect();
            let mut obj = Map::new();
            obj.insert("key".into(), json!(key));
            obj.extend(compact_summary(&members));
            Value::Object(obj)
        })
        .collect();

    match by {
        "weekday" => out.sort_by_key(|g| {
            WEEKDAYS
                .iter()
                .position(|d| g["key"].as_str() == Some(d))
                .unwrap_or(usize::MAX)
        }),
        "hour" | "month" => out.sort_by(|a, b| {
            a["key"].as_str().unwrap_or("").cmp(b["key"].as_str().unwrap_or(""))
        }),
        "hold" => {
            let order: Vec<String> = HOLD_BUCKETS.iter().map(|(_, l)| l.to_string()).chain(["unknown".to_string()]).collect();
            out.sort_by_key(|g| {
                order
                    .iter()
                    .position(|l| g["key"].as_str() == Some(l))
                    .unwrap_or(usize::MAX)
            });
        }
        _ => out.sort_by(|a, b| {
            b["net_pnl"]
                .as_f64()
                .unwrap_or(0.0)
                .partial_cmp(&a["net_pnl"].as_f64().unwrap_or(0.0))
                .unwrap_or(std::cmp::Ordering::Equal)
        }),
    }
    Ok(out)
}

/// One cell per weekday and hour that has trades, in the display timezone.
pub fn heatmap(rows: &[TradeRow], tz: Tz) -> Vec<Value> {
    let mut cells: HashMap<(usize, u32), Vec<&TradeRow>> = HashMap::new();
    for r in rows {
        let local = r.open_time.with_timezone(&tz);
        let key = (local.weekday().num_days_from_monday() as usize, local.hour());
        cells.entry(key).or_default().push(r);
    }
    let mut out: Vec<Value> = cells
        .into_iter()
        .map(|((weekday, hour), members)| {
            let n = members.len();
            let wins = members.iter().filter(|r| r.is_win()).count();
            let net: f64 = members.iter().map(|r| r.net_pnl).sum();
            json!({
                "weekday": weekday,
                "hour": hour,
                "trades": n,
                "wins": wins,
                "win_rate": if n > 0 { json!(r(wins as f64 / n as f64, 4)) } else { Value::Null },
                "net_pnl": r(net, 2),
            })
        })
        .collect();
    out.sort_by_key(|c| (c["weekday"].as_u64(), c["hour"].as_u64()));
    out
}

/// How trades opened in the first and the last ten minutes of an hour perform,
/// in the display timezone. Those edges are where scheduled macro flows hit.
pub fn macro_window(rows: &[TradeRow], tz: Tz) -> Value {
    let pick = |first: bool| -> Vec<TradeRow> {
        rows.iter()
            .filter(|row| {
                let minute = row.open_time.with_timezone(&tz).minute();
                if first { minute < 10 } else { minute >= 50 }
            })
            .cloned()
            .collect()
    };
    json!({
        "first": summarize(&pick(true)),
        "last": summarize(&pick(false)),
    })
}

const R_BUCKETS: [(&str, f64, f64); 8] = [
    ("< −3R", f64::NEG_INFINITY, -3.0),
    ("−3…−2R", -3.0, -2.0),
    ("−2…−1R", -2.0, -1.0),
    ("−1…0R", -1.0, 0.0),
    ("0…1R", 0.0, 1.0),
    ("1…2R", 1.0, 2.0),
    ("2…3R", 2.0, 3.0),
    ("≥ 3R", 3.0, f64::INFINITY),
];

/// How many trades landed in each R-multiple bucket; trades without a stop are left out.
pub fn r_histogram(rows: &[TradeRow]) -> Vec<Value> {
    R_BUCKETS
        .iter()
        .map(|(key, lo, hi)| {
            let trades = rows
                .iter()
                .filter(|r| r.r_multiple.is_some_and(|v| v >= *lo && v < *hi))
                .count();
            json!({"key": key, "trades": trades})
        })
        .collect()
}

/// Underwater curve plus the recovery time of the deepest drawdown and the
/// longest stretch spent below a peak.
pub fn drawdown_stats(rows: &[TradeRow], tz: Tz) -> Value {
    let mut equity = 0.0;
    let mut peak = 0.0;
    let mut peak_time: Option<DateTime<Utc>> = None;
    let mut max_dd = 0.0;
    let mut max_dd_peak = 0.0;
    let mut max_dd_peak_time: Option<DateTime<Utc>> = None;
    let mut max_dd_recovery: Option<DateTime<Utc>> = None;
    let mut underwater_start: Option<DateTime<Utc>> = None;
    let mut longest = Duration::zero();
    let mut longest_from: Option<DateTime<Utc>> = None;
    let mut longest_to: Option<DateTime<Utc>> = None;
    let mut underwater = Vec::with_capacity(rows.len());

    for row in rows {
        equity += row.net_pnl;
        if equity >= peak {
            if max_dd_recovery.is_none() && max_dd > 0.0 && equity >= max_dd_peak {
                max_dd_recovery = Some(row.close_time);
            }
            if let Some(start) = underwater_start.take() {
                let span = row.close_time - start;
                if span > longest {
                    longest = span;
                    longest_from = Some(start);
                    longest_to = Some(row.close_time);
                }
            }
            peak = equity;
            peak_time = Some(row.close_time);
        } else if underwater_start.is_none() {
            underwater_start = peak_time;
        }
        let dd = peak - equity;
        if dd > max_dd {
            max_dd = dd;
            max_dd_peak = peak;
            max_dd_peak_time = peak_time;
            max_dd_recovery = None;
        }
        underwater.push(json!({
            "time": crate::util::iso(row.close_time, tz),
            "drawdown": r(dd, 2),
        }));
    }

    // A drawdown still open at the end of the range counts up to the last trade.
    if let (Some(start), Some(last)) = (underwater_start, rows.last()) {
        let span = last.close_time - start;
        if span > longest {
            longest = span;
            longest_from = Some(start);
            longest_to = None;
        }
    }

    let days = |span: Duration| r(span.num_seconds() as f64 / 86_400.0, 1);
    json!({
        "max_drawdown": r(max_dd, 2),
        "current_drawdown": r(peak - equity, 2),
        "recovery_days": match (max_dd_peak_time, max_dd_recovery) {
            (Some(start), Some(end)) => json!(days(end - start)),
            _ => Value::Null,
        },
        "longest_days": if longest_from.is_some() { json!(days(longest)) } else { Value::Null },
        "longest_from": longest_from.map(|t| json!(crate::util::iso(t, tz))).unwrap_or(Value::Null),
        "longest_to": longest_to.map(|t| json!(crate::util::iso(t, tz))).unwrap_or(Value::Null),
        "underwater": underwater,
    })
}

/// What winners kept of their best open move, overall and per instrument/setup.
/// Points come from the price excursion recorded on each trade.
pub fn excursion_stats(rows: &[TradeRow]) -> Value {
    fn summary(members: &[&TradeRow]) -> Map<String, Value> {
        let mut captures = Vec::new();
        let mut mfes = Vec::new();
        let mut maes = Vec::new();
        let mut left = 0.0;
        for r in members {
            if let Some(m) = r.mfe_points {
                mfes.push(m);
            }
            if let Some(m) = r.mae_points {
                maes.push(m);
            }
            if let (Some(p), Some(m)) = (r.points, r.mfe_points) {
                if r.is_win() && m > 0.0 {
                    captures.push(p / m);
                    if m > p {
                        left += m - p;
                    }
                }
            }
        }
        let mut out = Map::new();
        out.insert("trades".into(), json!(members.len()));
        out.insert("capture".into(), r_opt(fmean(&captures), 4));
        out.insert("avg_mfe".into(), r_opt(fmean(&mfes), 1));
        out.insert("avg_mae".into(), r_opt(fmean(&maes), 1));
        out.insert("left_points".into(), json!(r(left, 1)));
        out
    }

    let mut instruments: HashMap<String, Vec<&TradeRow>> = HashMap::new();
    let mut setups: HashMap<String, Vec<&TradeRow>> = HashMap::new();
    for r in rows.iter().filter(|r| r.mfe_points.is_some() || r.mae_points.is_some()) {
        instruments.entry(r.instrument.clone()).or_default().push(r);
        setups
            .entry(r.setup.clone().unwrap_or_else(|| "(untagged)".into()))
            .or_default()
            .push(r);
    }
    let groups = |map: HashMap<String, Vec<&TradeRow>>| -> Vec<Value> {
        let mut out: Vec<Value> = map
            .into_iter()
            .filter(|(_, members)| members.len() >= 3)
            .map(|(key, members)| {
                let mut obj = summary(&members);
                obj.insert("key".into(), json!(key));
                Value::Object(obj)
            })
            .collect();
        out.sort_by(|a, b| {
            b["left_points"]
                .as_f64()
                .unwrap_or(0.0)
                .partial_cmp(&a["left_points"].as_f64().unwrap_or(0.0))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        out.truncate(8);
        out
    };

    let all: Vec<&TradeRow> = rows.iter().collect();
    let mut out = summary(&all);
    out.insert("by_instrument".into(), json!(groups(instruments)));
    out.insert("by_setup".into(), json!(groups(setups)));
    Value::Object(out)
}

pub fn equity_curve(rows: &[TradeRow]) -> Vec<Value> {
    let mut total = 0.0;
    rows.iter()
        .map(|row| {
            total += row.net_pnl;
            json!({
                "time": crate::util::iso(row.close_time, chrono_tz::UTC),
                "trade_id": row.id,
                "pnl": row.net_pnl,
                "equity": r(total, 2),
            })
        })
        .collect()
}

#[derive(Clone, Debug)]
pub struct DayStat {
    pub date: String,
    pub net_pnl: f64,
    pub trades: i64,
    pub wins: i64,
    pub losses: i64,
}

pub fn daily_pnl(rows: &[TradeRow], tz: Tz) -> Vec<DayStat> {
    let mut out: Vec<DayStat> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for r in rows {
        let key = r.close_time.with_timezone(&tz).date_naive().format("%Y-%m-%d").to_string();
        let i = *index.entry(key.clone()).or_insert_with(|| {
            out.push(DayStat { date: key, net_pnl: 0.0, trades: 0, wins: 0, losses: 0 });
            out.len() - 1
        });
        out[i].net_pnl = round_n(out[i].net_pnl + r.net_pnl, 2);
        out[i].trades += 1;
        out[i].wins += r.is_win() as i64;
        out[i].losses += r.is_loss() as i64;
    }
    out
}

pub fn day_stat_json(d: &DayStat) -> Value {
    json!({
        "date": d.date,
        "net_pnl": d.net_pnl,
        "trades": d.trades,
        "wins": d.wins,
        "losses": d.losses,
    })
}

/// edge | leaking | breakeven | unproven — the label shown on instrument cards.
pub fn instrument_verdict(summary: &Value) -> &'static str {
    let n = summary["trades"].as_i64().unwrap_or(0);
    let net = summary["net_pnl"].as_f64().unwrap_or(0.0);
    let pf = summary["profit_factor"].as_f64();
    if n < 5 {
        return "unproven";
    }
    if net < 0.0 && pf.map_or(true, |p| p < 0.95) {
        return "leaking";
    }
    if net > 0.0 && pf.map_or(true, |p| p >= 1.2) {
        return "edge";
    }
    "breakeven"
}

#[allow(dead_code)]
pub fn median_of(values: &[f64]) -> f64 {
    median(values)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn row(id: i64, net: f64) -> TradeRow {
        TradeRow {
            id,
            instrument: "EURUSD".into(),
            direction: "long".into(),
            source: "mt5".into(),
            open_time: Utc.timestamp_opt(0, 0).unwrap(),
            close_time: Utc.timestamp_opt(id, 0).unwrap(),
            volume: 1.0,
            net_pnl: net,
            entry_price: 1.0,
            exit_price: None,
            r_multiple: Some(net),
            points: None,
            mfe_points: None,
            mae_points: None,
            holding_seconds: Some(60),
            session: None,
            close_reason: None,
            initial_sl: None,
            final_sl: None,
            risk_sl: None,
            sl_source: None,
            sl_delay_seconds: None,
            setup: None,
            emotions: vec![],
            mistakes: vec![],
            followed_plan: None,
            has_notes: false,
        }
    }

    #[test]
    fn summary_math() {
        let rows = vec![row(1, 10.0), row(2, -5.0), row(3, 0.0)];
        let s = summarize(&rows);
        assert_eq!(s["trades"], 3);
        assert_eq!(s["wins"], 1);
        assert_eq!(s["losses"], 1);
        assert_eq!(s["breakeven"], 1);
        assert_eq!(s["net_pnl"], 5.0);
        assert_eq!(s["profit_factor"], 2.0);
        assert_eq!(s["max_drawdown"], 5.0);
    }

    #[test]
    fn breaks_when_only_wins() {
        let rows = vec![row(1, 10.0), row(2, 20.0)];
        let s = summarize(&rows);
        assert_eq!(s["profit_factor"], Value::Null);
        assert_eq!(s["payoff_ratio"], Value::Null);
    }

    #[test]
    fn macro_window_splits_the_hour_around_the_edges() {
        use chrono_tz::Europe::Berlin;
        let mut last_a = row(1, 10.0);
        last_a.open_time = Utc.with_ymd_and_hms(2026, 1, 5, 8, 55, 0).unwrap(); // 09:55 Berlin
        let mut first = row(2, -4.0);
        first.open_time = Utc.with_ymd_and_hms(2026, 1, 5, 9, 5, 0).unwrap(); // 10:05
        let mut middle = row(3, 2.0);
        middle.open_time = Utc.with_ymd_and_hms(2026, 1, 5, 9, 20, 0).unwrap(); // 10:20
        let mut last_b = row(4, 6.0);
        last_b.open_time = Utc.with_ymd_and_hms(2026, 1, 5, 9, 50, 0).unwrap(); // 10:50

        let m = macro_window(&[last_a, first, middle, last_b], Berlin);
        assert_eq!(m["first"]["trades"], 1);
        assert_eq!(m["first"]["net_pnl"], -4.0);
        assert_eq!(m["last"]["trades"], 2);
        assert_eq!(m["last"]["net_pnl"], 16.0);
    }

    #[test]
    fn heatmap_buckets_by_local_weekday_and_hour() {
        use chrono_tz::Europe::Berlin;
        let mut a = row(1, 10.0);
        a.open_time = Utc.with_ymd_and_hms(2026, 1, 5, 8, 30, 0).unwrap();
        let mut b = row(2, -4.0);
        b.open_time = Utc.with_ymd_and_hms(2026, 1, 5, 8, 45, 0).unwrap();
        let mut c = row(3, 2.0);
        c.open_time = Utc.with_ymd_and_hms(2026, 1, 6, 22, 0, 0).unwrap();

        let cells = heatmap(&[a, b, c], Berlin);
        assert_eq!(cells.len(), 2);
        assert_eq!(cells[0]["weekday"], 0);
        assert_eq!(cells[0]["hour"], 9);
        assert_eq!(cells[0]["trades"], 2);
        assert_eq!(cells[0]["net_pnl"], 6.0);
        assert_eq!(cells[0]["win_rate"], 0.5);
        assert_eq!(cells[1]["weekday"], 1);
        assert_eq!(cells[1]["hour"], 23);
    }

    #[test]
    fn r_histogram_skips_trades_without_a_stop() {
        let values = [-3.5, -2.5, -0.5, 0.5, 1.5, 2.5, 3.5];
        let mut rows: Vec<TradeRow> = values
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let mut r = row(i as i64 + 1, *v);
                r.r_multiple = Some(*v);
                r
            })
            .collect();
        let mut no_stop = row(20, 5.0);
        no_stop.r_multiple = None;
        rows.push(no_stop);

        let counts: Vec<i64> = r_histogram(&rows)
            .iter()
            .map(|b| b["trades"].as_i64().unwrap())
            .collect();
        assert_eq!(counts, vec![1, 1, 0, 1, 1, 1, 1, 1]);
    }

    #[test]
    fn drawdown_reports_recovery_and_longest_stretch() {
        let start = Utc.with_ymd_and_hms(2026, 1, 1, 12, 0, 0).unwrap();
        let rows: Vec<TradeRow> = [100.0, -40.0, -10.0, 30.0, 30.0]
            .iter()
            .enumerate()
            .map(|(i, net)| {
                let mut r = row(i as i64 + 1, *net);
                r.close_time = start + Duration::days(i as i64);
                r
            })
            .collect();

        let d = drawdown_stats(&rows, chrono_tz::UTC);
        assert_eq!(d["max_drawdown"], 50.0);
        assert_eq!(d["current_drawdown"], 0.0);
        assert_eq!(d["recovery_days"], 4.0);
        assert_eq!(d["longest_days"], 4.0);
        assert_eq!(d["underwater"].as_array().unwrap().len(), 5);
    }

    #[test]
    fn excursion_stats_measure_what_winners_keep() {
        let mut rows = Vec::new();
        for (i, (mfe, points)) in [(100.0, 40.0), (50.0, 50.0), (80.0, 30.0)].iter().enumerate() {
            let mut r = row(i as i64 + 1, *points);
            r.mfe_points = Some(*mfe);
            r.mae_points = Some(10.0);
            r.points = Some(*points);
            r.setup = Some("breakout".into());
            rows.push(r);
        }
        let mut loser = row(4, -2.0);
        loser.mfe_points = Some(20.0);
        loser.mae_points = Some(30.0);
        loser.points = Some(-10.0);
        loser.setup = Some("reversal".into());
        rows.push(loser);

        let s = excursion_stats(&rows);
        assert_eq!(s["trades"], 4);
        assert_eq!(s["avg_mfe"], 62.5);
        assert_eq!(s["avg_mae"], 15.0);
        assert_eq!(s["left_points"], 110.0);
        assert!((s["capture"].as_f64().unwrap() - 0.5917).abs() < 1e-4);
        let by_setup = s["by_setup"].as_array().unwrap();
        assert_eq!(by_setup.len(), 1);
        assert_eq!(by_setup[0]["key"], "breakout");
        assert_eq!(by_setup[0]["trades"], 3);
    }
}
