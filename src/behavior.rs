//! Behavioural red flags: patterns that usually cost traders money.

use std::collections::{HashMap, HashSet};

use chrono::{Datelike, Duration};
use chrono_tz::Tz;
use serde_json::{json, Map, Value};

use crate::analytics::{
    compact_summary, group_stats, summarize, TradeRow, WEEKDAYS,
};
use crate::settings::{as_f64, as_i64};
use crate::util::{fmt_money, fmt_num, fmt_pct, round_n};

const MIN_GROUP: usize = 5; // trades needed before calling a session or weekday weak

#[derive(Clone, Debug)]
pub struct Flag {
    pub code: String,
    pub title: String,
    pub severity: &'static str,
    pub description: String,
    pub trade_ids: Vec<i64>,
    pub cost: f64,
    pub extra: Value,
}

impl Flag {
    pub fn to_dict(&self, max_ids: usize) -> Value {
        json!({
            "code": self.code,
            "title": self.title,
            "severity": self.severity,
            "description": self.description,
            "trade_ids": self.trade_ids.iter().take(max_ids).collect::<Vec<_>>(),
            "count": self.trade_ids.len(),
            "cost": round_n(self.cost, 2),
            "extra": self.extra,
        })
    }
}

fn _cost(rows: &[&TradeRow]) -> f64 {
    rows.iter().map(|r| r.net_pnl).sum()
}

fn _severity(cost: f64, total_loss: f64) -> &'static str {
    let share = if total_loss != 0.0 { -cost / total_loss } else { 0.0 };
    if share >= 0.25 {
        "high"
    } else if share >= 0.1 {
        "medium"
    } else {
        "low"
    }
}

fn key_matches(r: &TradeRow, by: &str, key: &str, tz: Tz) -> bool {
    match by {
        "session" => r.session.clone().unwrap_or_else(|| "unknown".into()) == key,
        "weekday" => {
            WEEKDAYS[r.open_time.with_timezone(&tz).weekday().num_days_from_monday() as usize] == key
        }
        _ => false,
    }
}

pub fn detect(rows: &[TradeRow], settings: &Value, tz: Tz) -> Vec<Flag> {
    if rows.is_empty() {
        return vec![];
    }
    let loss_sum: f64 = rows.iter().filter(|r| r.is_loss()).map(|r| r.net_pnl).sum();
    let total_loss = if -loss_sum != 0.0 { -loss_sum } else { 1.0 };
    let mut flags: Vec<Flag> = Vec::new();

    let mut by_open: Vec<&TradeRow> = rows.iter().collect();
    by_open.sort_by_key(|r| r.open_time);
    let mut by_close: Vec<&TradeRow> = rows.iter().collect();
    by_close.sort_by_key(|r| r.close_time);

    // Revenge trading: a new trade soon after a losing close.
    let minutes = as_i64(&settings["revenge_minutes"]);
    let window = Duration::minutes(minutes);
    let close_times: Vec<_> = by_close.iter().map(|r| r.close_time).collect();
    let mut revenge: Vec<&TradeRow> = Vec::new();
    let mut bigger = 0;
    for r in by_open.iter().copied() {
        let idx = close_times.partition_point(|t| *t <= r.open_time);
        if idx == 0 {
            continue;
        }
        let last = by_close[idx - 1];
        if last.id != r.id && last.is_loss() && r.open_time - last.close_time <= window {
            revenge.push(r);
            if r.volume > last.volume {
                bigger += 1;
            }
        }
    }
    if !revenge.is_empty() {
        let cost = _cost(&revenge);
        let wr = revenge.iter().filter(|r| r.is_win()).count() as f64 / revenge.len() as f64;
        flags.push(Flag {
            code: "revenge_trading".into(),
            title: "Re-entering quickly after losses".into(),
            severity: if cost < 0.0 && bigger > 0 { "high" } else { _severity(cost, total_loss) },
            description: format!(
                "{} trades opened within {} min of a losing close ({} with bigger size). Win rate {}, net {}.",
                revenge.len(),
                minutes,
                bigger,
                fmt_pct(Some(wr)),
                fmt_money(cost)
            ),
            trade_ids: revenge.iter().map(|r| r.id).collect(),
            cost,
            extra: json!({"bigger_size": bigger, "win_rate": round_n(wr, 3), "minutes": minutes}),
        });
    }

    // Overtrading: trades beyond the daily limit.
    let limit = as_i64(&settings["max_trades_per_day"]);
    let mut per_day: Vec<(String, Vec<&TradeRow>)> = Vec::new();
    let mut day_index: HashMap<String, usize> = HashMap::new();
    for r in by_open.iter().copied() {
        let key = r.open_time.with_timezone(&tz).date_naive().format("%Y-%m-%d").to_string();
        let i = *day_index.entry(key.clone()).or_insert_with(|| {
            per_day.push((key, Vec::new()));
            per_day.len() - 1
        });
        per_day[i].1.push(r);
    }
    let mut excess: Vec<&TradeRow> = Vec::new();
    let mut days: Vec<String> = Vec::new();
    for (day, members) in &per_day {
        if members.len() as i64 > limit {
            days.push(day.clone());
            excess.extend(members.iter().skip(limit.max(0) as usize).copied());
        }
    }
    if !excess.is_empty() {
        let cost = _cost(&excess);
        flags.push(Flag {
            code: "overtrading".into(),
            title: format!("More than {limit} trades a day"),
            severity: if cost < 0.0 { _severity(cost, total_loss) } else { "low" },
            description: format!(
                "{} day(s) above your {}-trade limit. The {} trades past the limit netted {}.",
                days.len(),
                limit,
                excess.len(),
                fmt_money(cost)
            ),
            trade_ids: excess.iter().map(|r| r.id).collect(),
            cost,
            extra: json!({"days": days.iter().take(20).collect::<Vec<_>>(), "limit": limit}),
        });
    }

    // Never protected by a stop at all.
    let no_sl: Vec<&TradeRow> = rows
        .iter()
        .filter(|r| r.source == "mt5" && r.risk_sl.is_none() && r.final_sl.is_none())
        .collect();
    if !no_sl.is_empty() {
        let cost = _cost(&no_sl);
        let worst = no_sl.iter().map(|r| r.net_pnl).reduce(f64::min).unwrap_or(0.0);
        flags.push(Flag {
            code: "no_stop_loss".into(),
            title: "Trades with no stop-loss at all".into(),
            severity: if cost < 0.0 { "high" } else { "medium" },
            description: format!(
                "{} trades never had a stop-loss, net {}. Largest loss among them: {}.",
                no_sl.len(),
                fmt_money(cost),
                fmt_money(worst)
            ),
            trade_ids: no_sl.iter().map(|r| r.id).collect(),
            cost,
            extra: json!({"worst": worst}),
        });
    }

    // Opened unprotected, stop added afterwards.
    let late: Vec<&TradeRow> = rows
        .iter()
        .filter(|r| {
            r.source == "mt5"
                && r.sl_source.as_deref() != Some("entry")
                && (r.sl_source.is_some() || r.final_sl.is_some())
        })
        .collect();
    if !late.is_empty() {
        let cost = _cost(&late);
        let delays: Vec<i64> = {
            let mut d: Vec<i64> = late.iter().filter_map(|r| r.sl_delay_seconds).collect();
            d.sort_unstable();
            d
        };
        let median_delay = delays.get(delays.len() / 2).copied();
        let timing = match median_delay {
            Some(d) if !delays.is_empty() => {
                format!(" The stop came a median {:.0} min after entry.", d as f64 / 60.0)
            }
            _ => String::new(),
        };
        flags.push(Flag {
            code: "late_stop".into(),
            title: "Stop-loss added after entry".into(),
            severity: if late.len() as f64 / rows.len() as f64 >= 0.3 { "medium" } else { "low" },
            description: format!(
                "{} of {} trades were opened without a stop on the order; the stop was set afterwards.{} Until then the position is unprotected against a fast move. These trades netted {}.",
                late.len(),
                rows.len(),
                timing,
                fmt_money(cost)
            ),
            trade_ids: late.iter().map(|r| r.id).collect(),
            cost,
            extra: json!({"median_delay_seconds": median_delay, "total": rows.len()}),
        });
    }

    // Stop widened after it was set, on losing trades (ignoring moves under 10% of the risk).
    let widened: Vec<&TradeRow> = rows
        .iter()
        .filter(|r| {
            if !(r.is_loss() && r.risk_sl.is_some() && r.final_sl.is_some()) {
                return false;
            }
            let risk_sl = r.risk_sl.unwrap();
            let final_sl = r.final_sl.unwrap();
            let risk = (r.entry_price - risk_sl).abs();
            let moved = if r.direction == "long" { risk_sl - final_sl } else { final_sl - risk_sl };
            risk > 0.0 && moved > 0.1 * risk
        })
        .collect();
    if !widened.is_empty() {
        let cost = _cost(&widened);
        let plural = if widened.len() > 1 { "s" } else { "" };
        flags.push(Flag {
            code: "stop_widened".into(),
            title: "Stop-loss moved further away on losers".into(),
            severity: "high",
            description: format!(
                "On {} losing trade{} the stop was moved away from entry, turning planned losses into bigger ones (net {}).",
                widened.len(),
                plural,
                fmt_money(cost)
            ),
            trade_ids: widened.iter().map(|r| r.id).collect(),
            cost,
            extra: json!({}),
        });
    }

    // Losses bigger than the planned 1R.
    let oversized: Vec<&TradeRow> = rows
        .iter()
        .filter(|r| r.r_multiple.map_or(false, |v| v < -1.2))
        .collect();
    if !oversized.is_empty() {
        let excess_loss: f64 = oversized
            .iter()
            .map(|r| {
                let rr = r.r_multiple.unwrap_or(0.0);
                r.net_pnl * (1.0 - 1.0 / rr.abs())
            })
            .sum();
        let worst = oversized.iter().map(|r| r.r_multiple.unwrap_or(0.0)).reduce(f64::min).unwrap_or(0.0);
        flags.push(Flag {
            code: "loss_beyond_plan".into(),
            title: "Losses bigger than the planned risk".into(),
            severity: _severity(excess_loss, total_loss),
            description: format!(
                "{} trades lost more than 1.2R (worst {}R). Losing only 1R on them would have saved {}.",
                oversized.len(),
                fmt_num(worst, 1),
                fmt_num(excess_loss.abs(), 2)
            ),
            trade_ids: oversized.iter().map(|r| r.id).collect(),
            cost: excess_loss,
            extra: json!({"worst_r": worst}),
        });
    }

    // Holding losers longer than winners.
    let summary = summarize(rows);
    let hw = summary["avg_hold_win_min"].as_f64().filter(|v| *v != 0.0);
    let hl = summary["avg_hold_loss_min"].as_f64().filter(|v| *v != 0.0);
    if let (Some(hw), Some(hl)) = (hw, hl) {
        if hl > 1.5 * hw {
            let long_losers: Vec<&TradeRow> = rows
                .iter()
                .filter(|r| {
                    r.is_loss()
                        && r.holding_seconds.map_or(false, |s| s as f64 / 60.0 > hw)
                })
                .collect();
            let cost = _cost(&long_losers);
            flags.push(Flag {
                code: "holding_losers".into(),
                title: "Holding losers longer than winners".into(),
                severity: _severity(cost, total_loss),
                description: format!(
                    "Losers are held {:.0} min on average vs {:.0} min for winners ({:.1}x). Losers held longer than your average winner add up to {}.",
                    hl,
                    hw,
                    hl / hw,
                    fmt_money(cost)
                ),
                trade_ids: long_losers.iter().map(|r| r.id).collect(),
                cost,
                extra: json!({"avg_hold_win_min": hw, "avg_hold_loss_min": hl}),
            });
        }
    }

    // Cutting winners early compared with how far price went in their favour.
    let capture = as_f64(&settings["early_exit_capture"]);
    let mut early: Vec<&TradeRow> = Vec::new();
    let mut left = 0.0;
    for r in rows {
        if let (Some(mfe), Some(points)) = (r.mfe_points, r.points) {
            if r.is_win() && points > 0.0 && mfe > 0.0 && points / mfe < capture {
                early.push(r);
                left += (mfe - points) * (r.net_pnl / points);
            }
        }
    }
    if !early.is_empty() {
        flags.push(Flag {
            code: "early_exits".into(),
            title: "Cutting winners early".into(),
            severity: if early.len() >= 3 { "medium" } else { "low" },
            description: format!(
                "{} winners kept less than {:.0}% of their best open profit. About {} was left on the table at the peak.",
                early.len(),
                capture * 100.0,
                fmt_num(left, 2)
            ),
            trade_ids: early.iter().map(|r| r.id).collect(),
            cost: -left,
            extra: json!({"left_on_table": round_n(left, 2), "capture": capture}),
        });
    }

    // Size increase right after a loss.
    let mut vols: HashMap<&str, Vec<f64>> = HashMap::new();
    let mut vol_order: Vec<&str> = Vec::new();
    for r in rows {
        if !vols.contains_key(r.instrument.as_str()) {
            vol_order.push(r.instrument.as_str());
        }
        vols.entry(r.instrument.as_str()).or_default().push(r.volume);
    }
    let medians: HashMap<&str, f64> = vol_order
        .iter()
        .map(|k| (*k, crate::util::median(&vols[k])))
        .collect();
    let mut tilt: Vec<&TradeRow> = Vec::new();
    for pair in by_open.windows(2) {
        let (prev, cur) = (pair[0], pair[1]);
        let median = medians.get(cur.instrument.as_str()).copied().unwrap_or(0.0);
        // A new day is a fresh plan; only a jump in size on the same day reads as tilt.
        let same_day = prev.close_time.with_timezone(&tz).date_naive()
            == cur.open_time.with_timezone(&tz).date_naive();
        if same_day && prev.is_loss() && cur.volume > 1.5 * median && cur.volume > prev.volume {
            tilt.push(cur);
        }
    }
    if !tilt.is_empty() {
        let cost = _cost(&tilt);
        let plural = if tilt.len() > 1 { "s" } else { "" };
        flags.push(Flag {
            code: "size_up_after_loss".into(),
            title: "Sizing up after a loss".into(),
            severity: if cost < 0.0 { "high" } else { "medium" },
            description: format!(
                "{} time{} the trade right after a loss on the same day was over 1.5x your usual size, net {}.",
                tilt.len(),
                plural,
                fmt_money(cost)
            ),
            trade_ids: tilt.iter().map(|r| r.id).collect(),
            cost,
            extra: json!({}),
        });
    }

    // Sessions and weekdays that consistently lose.
    let overall_wr = summary["win_rate"].as_f64().unwrap_or(0.0);
    for (by, label) in [("session", "session"), ("weekday", "day")] {
        let groups = group_stats(rows, by, tz).unwrap_or_default();
        for g in groups {
            let trades = g["trades"].as_i64().unwrap_or(0);
            let net = g["net_pnl"].as_f64().unwrap_or(0.0);
            let wr = g["win_rate"].as_f64().unwrap_or(0.0);
            if trades >= MIN_GROUP as i64 && net < 0.0 && wr < overall_wr {
                let key = g["key"].as_str().unwrap_or("").to_string();
                let members: Vec<TradeRow> = rows
                    .iter()
                    .filter(|r| key_matches(r, by, &key, tz))
                    .cloned()
                    .collect();
                flags.push(Flag {
                    code: format!("weak_{by}"),
                    title: format!("Losing {label}: {key}"),
                    severity: _severity(net, total_loss),
                    description: format!(
                        "{}: {} trades, win rate {} (overall {}), net {}.",
                        key,
                        trades,
                        fmt_pct(Some(wr)),
                        fmt_pct(Some(overall_wr)),
                        fmt_money(net)
                    ),
                    trade_ids: members.iter().map(|r| r.id).collect(),
                    cost: net,
                    extra: json!({"key": key, "stats": Value::Object(compact_summary(&members)), "overall_win_rate": round_n(overall_wr, 3)}),
                });
            }
        }
    }

    if summary["max_consecutive_losses"].as_i64().unwrap_or(0) >= 4 {
        flags.push(Flag {
            code: "loss_streak".into(),
            title: "Long losing streak".into(),
            severity: "low",
            description: format!(
                "Longest losing streak: {} trades in a row. Consider a stop-trading rule after 3 straight losses.",
                summary["max_consecutive_losses"].as_i64().unwrap_or(0)
            ),
            trade_ids: vec![],
            cost: 0.0,
            extra: json!({"streak": summary["max_consecutive_losses"].as_i64().unwrap_or(0)}),
        });
    }

    let order = |s: &str| match s {
        "high" => 0,
        "medium" => 1,
        _ => 2,
    };
    flags.sort_by(|a, b| {
        (order(a.severity), a.cost)
            .partial_cmp(&(order(b.severity), b.cost))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    flags
}

#[allow(dead_code)]
fn _map_extend(mut m: Map<String, Value>, other: Map<String, Value>) -> Map<String, Value> {
    m.extend(other);
    m
}

/// Net result of every trade named by a flag, counted once, plus a weekly
/// trend so the cost of mistakes can be watched over time.
pub fn mistake_cost(flags: &[Flag], rows: &[TradeRow], tz: Tz) -> Value {
    let ids: HashSet<i64> = flags.iter().flat_map(|f| f.trade_ids.iter().copied()).collect();
    let flagged: Vec<&TradeRow> = rows.iter().filter(|r| ids.contains(&r.id)).collect();
    let net: f64 = flagged.iter().map(|r| r.net_pnl).sum();

    let mut weeks: HashMap<String, f64> = HashMap::new();
    for r in &flagged {
        let local = r.close_time.with_timezone(&tz).date_naive();
        let monday = local - Duration::days(local.weekday().num_days_from_monday() as i64);
        *weeks.entry(monday.format("%Y-%m-%d").to_string()).or_default() += r.net_pnl;
    }
    let mut trend: Vec<Value> = weeks
        .into_iter()
        .map(|(date, pnl)| json!({"date": date, "net_pnl": round_n(pnl, 2)}))
        .collect();
    trend.sort_by(|a, b| a["date"].as_str().cmp(&b["date"].as_str()));

    let by_flag: Vec<Value> = flags
        .iter()
        .filter(|f| !f.trade_ids.is_empty())
        .map(|f| {
            json!({
                "code": f.code,
                "title": f.title,
                "count": f.trade_ids.len(),
                "cost": round_n(f.cost, 2),
            })
        })
        .collect();

    json!({
        "trades": flagged.len(),
        "net_pnl": round_n(net, 2),
        "by_flag": by_flag,
        "trend": trend,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{DateTime, TimeZone, Utc};

    fn row(id: i64, net: f64, close: DateTime<Utc>) -> TradeRow {
        TradeRow {
            id,
            instrument: "EURUSD".into(),
            direction: "long".into(),
            source: "mt5".into(),
            open_time: close,
            close_time: close,
            volume: 1.0,
            net_pnl: net,
            entry_price: 1.0,
            exit_price: None,
            r_multiple: None,
            points: None,
            mfe_points: None,
            mae_points: None,
            holding_seconds: None,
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

    fn flag(code: &str, ids: Vec<i64>, cost: f64) -> Flag {
        Flag {
            code: code.into(),
            title: code.into(),
            severity: "high",
            description: String::new(),
            trade_ids: ids,
            cost,
            extra: json!({}),
        }
    }

    #[test]
    fn mistake_cost_counts_each_flagged_trade_once() {
        let day = |d: u32| Utc.with_ymd_and_hms(2026, 1, d, 12, 0, 0).unwrap();
        let rows = vec![
            row(1, -10.0, day(5)),
            row(2, 4.0, day(6)),
            row(3, -6.0, day(12)),
            row(4, 99.0, day(13)),
        ];
        let flags = vec![flag("a", vec![1, 2], -6.0), flag("b", vec![2, 3], -2.0)];

        let out = mistake_cost(&flags, &rows, chrono_tz::UTC);
        assert_eq!(out["trades"], 3);
        assert_eq!(out["net_pnl"], -12.0);
        let trend = out["trend"].as_array().unwrap();
        assert_eq!(trend.len(), 2);
        assert_eq!(trend[0]["date"], "2026-01-05");
        assert_eq!(trend[0]["net_pnl"], -6.0);
        assert_eq!(trend[1]["date"], "2026-01-12");
        assert_eq!(trend[1]["net_pnl"], -6.0);
    }

    #[test]
    fn size_up_after_a_loss_only_counts_the_same_day() {
        let at = |d: u32, h: u32| Utc.with_ymd_and_hms(2026, 1, d, h, 0, 0).unwrap();
        let sized = |id: i64, net: f64, volume: f64, open: DateTime<Utc>, close: DateTime<Utc>| {
            let mut r = row(id, net, close);
            r.volume = volume;
            r.open_time = open;
            r.close_time = close;
            r
        };
        let rows = vec![
            sized(1, -10.0, 0.1, at(5, 10), at(5, 11)),
            sized(2, 5.0, 1.0, at(5, 12), at(5, 13)),
            sized(3, -10.0, 0.1, at(6, 10), at(6, 11)),
            sized(4, 5.0, 1.0, at(7, 12), at(7, 13)),
        ];

        let flags = detect(&rows, &json!({}), chrono_tz::UTC);
        let tilt = flags
            .iter()
            .find(|f| f.code == "size_up_after_loss")
            .expect("sizing flag");
        assert_eq!(tilt.trade_ids, vec![2]);
    }
}
