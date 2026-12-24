//! Monte Carlo over the R-multiples of closed trades: how deep drawdowns get
//! and how often the account hits the ruin threshold at a given risk per trade.

use serde_json::{json, Value};

use crate::analytics::TradeRow;
use crate::util::round_n;

const PATHS: usize = 2_000;
const MIN_TRADES: usize = 10;
const MAX_HORIZON: usize = 500;

const DD_BUCKETS: [(&str, f64, f64); 6] = [
    ("0–5%", 0.0, 5.0),
    ("5–10%", 5.0, 10.0),
    ("10–15%", 10.0, 15.0),
    ("15–20%", 15.0, 20.0),
    ("20–30%", 20.0, 30.0),
    ("30%+", 30.0, f64::INFINITY),
];

/// Cumulative R of the trades that had a stop-loss, in closing order.
pub fn r_curve(rows: &[TradeRow]) -> Vec<Value> {
    let mut sorted: Vec<&TradeRow> = rows.iter().filter(|row| row.r_multiple.is_some()).collect();
    sorted.sort_by_key(|row| row.close_time);
    let mut total = 0.0;
    sorted
        .into_iter()
        .map(|row| {
            let r = row.r_multiple.unwrap_or(0.0);
            total += r;
            json!({
                "time": crate::util::iso(row.close_time, chrono_tz::UTC),
                "trade_id": row.id,
                "r": round_n(r, 2),
                "total_r": round_n(total, 2),
            })
        })
        .collect()
}

/// Fixed-fractional bootstrap: each path risks `risk_pct` of the running equity
/// on a trade drawn with replacement from the sample. A path stops once the
/// drawdown from its peak reaches `ruin_pct`.
pub fn simulate(rows: &[TradeRow], risk_pct: f64, ruin_pct: f64) -> Value {
    let rs: Vec<f64> = rows.iter().filter_map(|row| row.r_multiple).collect();
    let risk_pct = risk_pct.clamp(0.05, 10.0);
    let ruin_pct = ruin_pct.clamp(1.0, 90.0);
    let curve = r_curve(rows);
    if rs.len() < MIN_TRADES {
        return json!({
            "enough": false,
            "trades": rs.len(),
            "risk_pct": risk_pct,
            "ruin_pct": ruin_pct,
            "r_curve": curve,
        });
    }

    let horizon = rs.len().min(MAX_HORIZON);
    let risk = risk_pct / 100.0;
    let ruin = ruin_pct / 100.0;
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut dds = Vec::with_capacity(PATHS);
    let mut finals = Vec::with_capacity(PATHS);
    let mut ruined = 0usize;
    for _ in 0..PATHS {
        let mut equity = 1.0;
        let mut peak = 1.0;
        let mut max_dd = 0.0;
        for _ in 0..horizon {
            equity = (equity * (1.0 + rs[rng.index(rs.len())] * risk)).max(0.0);
            if equity > peak {
                peak = equity;
            }
            let dd = if peak > 0.0 { (peak - equity) / peak } else { 1.0 };
            if dd > max_dd {
                max_dd = dd;
            }
            if max_dd >= ruin {
                break;
            }
        }
        if max_dd >= ruin {
            ruined += 1;
        }
        dds.push(max_dd * 100.0);
        finals.push((equity - 1.0) * 100.0);
    }
    dds.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    finals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

    let buckets: Vec<Value> = DD_BUCKETS
        .iter()
        .map(|(key, lo, hi)| {
            let paths = dds.iter().filter(|dd| **dd >= *lo && **dd < *hi).count();
            json!({"key": key, "paths": paths})
        })
        .collect();

    json!({
        "enough": true,
        "trades": rs.len(),
        "paths": PATHS,
        "horizon": horizon,
        "risk_pct": round_n(risk_pct, 2),
        "ruin_pct": round_n(ruin_pct, 2),
        "risk_of_ruin": round_n(ruined as f64 / PATHS as f64, 4),
        "dd_p50": round_n(percentile(&dds, 0.5), 2),
        "dd_p95": round_n(percentile(&dds, 0.95), 2),
        "final_p5": round_n(percentile(&finals, 0.05), 2),
        "final_p50": round_n(percentile(&finals, 0.5), 2),
        "buckets": buckets,
        "r_curve": curve,
    })
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let i = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[i]
}

/// xorshift64: a fixed seed keeps the card stable between refetches.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn index(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};

    fn row(id: i64, r: Option<f64>) -> TradeRow {
        let close = Utc.with_ymd_and_hms(2026, 1, 1, 12, 0, 0).unwrap();
        TradeRow {
            id,
            instrument: "EURUSD".into(),
            direction: "long".into(),
            source: "mt5".into(),
            open_time: close,
            close_time: close,
            volume: 1.0,
            net_pnl: 0.0,
            entry_price: 1.0,
            exit_price: None,
            r_multiple: r,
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

    #[test]
    fn the_curve_skips_trades_without_a_stop() {
        let rows = vec![row(1, Some(1.0)), row(2, None), row(3, Some(-0.5))];
        let curve = r_curve(&rows);
        assert_eq!(curve.len(), 2);
        assert_eq!(curve[1]["total_r"], 0.5);
    }

    #[test]
    fn a_winning_sample_never_hits_ruin() {
        let rows: Vec<TradeRow> = (0..20).map(|i| row(i, Some(1.0))).collect();
        let out = simulate(&rows, 1.0, 20.0);
        assert_eq!(out["enough"], true);
        assert_eq!(out["risk_of_ruin"], 0.0);
        assert_eq!(out["dd_p50"], 0.0);
    }

    #[test]
    fn a_losing_sample_always_hits_ruin() {
        let rows: Vec<TradeRow> = (0..30).map(|i| row(i, Some(-1.0))).collect();
        let out = simulate(&rows, 1.0, 20.0);
        assert_eq!(out["risk_of_ruin"], 1.0);
        assert!(out["final_p50"].as_f64().unwrap() < -19.0);
        // Buckets are disjoint: every path lands in the one holding its drawdown.
        assert_eq!(out["buckets"][0]["paths"], 0);
        assert_eq!(out["buckets"][4]["paths"], 2000);
    }

    #[test]
    fn too_few_stopped_trades_is_not_enough() {
        let rows: Vec<TradeRow> = (0..5).map(|i| row(i, Some(1.0))).collect();
        let out = simulate(&rows, 1.0, 20.0);
        assert_eq!(out["enough"], false);
        assert_eq!(out["trades"], 5);
    }
}
