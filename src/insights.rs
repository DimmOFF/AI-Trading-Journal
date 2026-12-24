//! Plain-English, rule-based insights per instrument and overall.

use std::collections::{HashMap, HashSet};

use chrono_tz::Tz;
use serde_json::{json, Value};

use crate::analytics::{
    group_stats, instrument_verdict, summarize, TradeRow,
};
use crate::util::{fmt_num, fmt_pct, fmt_signed0, round_n};

const MIN_SLICE: usize = 3; // trades a slice needs before it is worth commenting on

#[derive(Clone, Debug)]
pub struct Insight {
    pub scope: String,
    pub kind: &'static str,
    /// Template id and numbers the frontend uses to rebuild the text in Russian.
    pub code: &'static str,
    pub text: String,
    pub vars: Value,
    pub impact: f64,
}

impl Insight {
    pub fn to_dict(&self) -> Value {
        json!({
            "scope": self.scope,
            "kind": self.kind,
            "code": self.code,
            "text": self.text,
            "vars": self.vars,
            "impact": round_n(self.impact, 2),
        })
    }
}

fn _m(x: f64) -> String {
    fmt_signed0(x)
}

fn _pct(x: Option<f64>) -> String {
    fmt_pct(x)
}

fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn _slices(rows: &[TradeRow], by: &str, tz: Tz) -> Vec<Value> {
    group_stats(rows, by, tz)
        .unwrap_or_default()
        .into_iter()
        .filter(|g| {
            g["trades"].as_i64().unwrap_or(0) >= MIN_SLICE as i64
                && !matches!(g["key"].as_str(), Some("unknown") | Some("(untagged)") | Some("(none)"))
        })
        .collect()
}

fn _best_worst(scope: &str, rows: &[TradeRow], by: &str, label: &str, tz: Tz) -> Vec<Insight> {
    let groups = _slices(rows, by, tz);
    if groups.len() < 2 {
        return vec![];
    }
    let net = |g: &Value| g["net_pnl"].as_f64().unwrap_or(0.0);
    let mut best = &groups[0];
    let mut worst = &groups[0];
    for g in &groups[1..] {
        if net(g) > net(best) {
            best = g;
        }
        if net(g) < net(worst) {
            worst = g;
        }
    }
    let mut out = Vec::new();
    if net(worst) < 0.0 && net(best) > 0.0 {
        out.push(Insight {
            scope: scope.into(),
            kind: "negative",
            code: "slice_both",
            text: format!(
                "{}: {} is {} ({} win rate, {} trades) while {} is {} ({}).",
                capitalize(label),
                worst["key"].as_str().unwrap_or(""),
                _m(net(worst)),
                _pct(worst["win_rate"].as_f64()),
                worst["trades"].as_i64().unwrap_or(0),
                best["key"].as_str().unwrap_or(""),
                _m(net(best)),
                _pct(best["win_rate"].as_f64())
            ),
            vars: json!({
                "label": label,
                "worst": worst["key"],
                "worst_net": net(worst),
                "worst_wr": worst["win_rate"],
                "worst_trades": worst["trades"],
                "best": best["key"],
                "best_net": net(best),
                "best_wr": best["win_rate"],
            }),
            impact: net(worst).abs(),
        });
    } else if net(worst) < 0.0 {
        let total: f64 = groups.iter().map(|g| net(g)).sum();
        let share = if total < 0.0 { net(worst) / total } else { 1.0 };
        if share >= 0.4 {
            out.push(Insight {
                scope: scope.into(),
                kind: "negative",
                code: "slice_worst",
                text: format!(
                    "{}: {} accounts for {} ({:.0}% of the losses; {} win rate, {} trades). Least bad: {} at {}.",
                    capitalize(label),
                    worst["key"].as_str().unwrap_or(""),
                    _m(net(worst)),
                    share * 100.0,
                    _pct(worst["win_rate"].as_f64()),
                    worst["trades"].as_i64().unwrap_or(0),
                    best["key"].as_str().unwrap_or(""),
                    _m(net(best))
                ),
                vars: json!({
                    "label": label,
                    "worst": worst["key"],
                    "net": net(worst),
                    "share": share * 100.0,
                    "wr": worst["win_rate"],
                    "trades": worst["trades"],
                    "best": best["key"],
                    "best_net": net(best),
                }),
                impact: net(worst).abs(),
            });
        }
    } else if net(best) > 0.0 {
        out.push(Insight {
            scope: scope.into(),
            kind: "positive",
            code: "slice_best",
            text: format!(
                "Best {}: {} at {} ({} win rate, {} trades).",
                label,
                best["key"].as_str().unwrap_or(""),
                _m(net(best)),
                _pct(best["win_rate"].as_f64()),
                best["trades"].as_i64().unwrap_or(0)
            ),
            vars: json!({
                "label": label,
                "key": best["key"],
                "net": net(best),
                "wr": best["win_rate"],
                "trades": best["trades"],
            }),
            impact: net(best),
        });
    }
    out
}

pub fn insights_for(scope: &str, rows: &[TradeRow], tz: Tz) -> Vec<Insight> {
    if rows.len() < MIN_SLICE {
        return vec![];
    }
    let s = summarize(rows);
    let n = s["trades"].as_i64().unwrap_or(0) as f64;
    let mut out: Vec<Insight> = Vec::new();

    let verdict = instrument_verdict(&s);
    let pf_num = s["profit_factor"].as_f64().filter(|v| *v != 0.0);
    let pf = pf_num
        .map(|v| format!(", profit factor {}", fmt_num(v, 2)))
        .unwrap_or_default();
    let exp_num = s["expectancy"].as_f64();
    let exp = exp_num
        .map(|v| format!(", expectancy {}/trade", _m(v)))
        .unwrap_or_default();
    out.push(Insight {
        scope: scope.into(),
        kind: match verdict {
            "edge" => "positive",
            "leaking" => "negative",
            _ => "neutral",
        },
        code: "summary",
        text: format!(
            "{} trades, {} win rate, net {}{}{}.",
            n as i64,
            _pct(s["win_rate"].as_f64()),
            _m(s["net_pnl"].as_f64().unwrap_or(0.0)),
            pf,
            exp
        ),
        vars: json!({
            "trades": n as i64,
            "wr": s["win_rate"],
            "net": s["net_pnl"],
            "pf": pf_num,
            "exp": exp_num,
        }),
        impact: s["net_pnl"].as_f64().unwrap_or(0.0).abs(),
    });

    for (by, label) in [("session", "session"), ("direction", "direction"), ("weekday", "weekday"), ("setup", "setup")] {
        out.extend(_best_worst(scope, rows, by, label, tz));
    }

    // Payoff: are winners big enough to pay for losers?
    let avg_win = s["avg_win"].as_f64();
    let avg_loss = s["avg_loss"].as_f64();
    let win_rate = s["win_rate"].as_f64();
    if matches!((avg_win, avg_loss, win_rate), (Some(w), Some(l), Some(r)) if w != 0.0 && l != 0.0 && r != 0.0) {
        let payoff = s["payoff_ratio"].as_f64();
        let breakeven_wr = payoff.filter(|p| *p != 0.0).map(|p| 1.0 / (1.0 + p));
        if let (Some(payoff), Some(wr)) = (payoff, win_rate) {
            if payoff < 1.0 && breakeven_wr.map_or(false, |b| wr < b + 0.05) {
                out.push(Insight {
                    scope: scope.into(),
                    kind: "negative",
                    code: "payoff_low",
                    text: format!(
                        "Average win {} vs average loss {} (payoff {}). At this payoff you need a {} win rate just to break even.",
                        _m(avg_win.unwrap_or(0.0)),
                        _m(avg_loss.unwrap_or(0.0)),
                        fmt_num(payoff, 2),
                        _pct(breakeven_wr)
                    ),
                    vars: json!({
                        "win": avg_win,
                        "loss": avg_loss,
                        "payoff": payoff,
                        "breakeven": breakeven_wr,
                    }),
                    impact: s["gross_loss"].as_f64().unwrap_or(0.0).abs() * 0.2,
                });
            } else if payoff >= 1.5 {
                out.push(Insight {
                    scope: scope.into(),
                    kind: "positive",
                    code: "payoff_high",
                    text: format!("Winners are {}x the size of losers on average.", fmt_num(payoff, 1)),
                    vars: json!({"payoff": payoff}),
                    impact: s["gross_profit"].as_f64().unwrap_or(0.0) * 0.1,
                });
            }
        }
    }

    // Exits: manual closes vs letting TP/SL work.
    let reasons: HashMap<String, Value> = group_stats(rows, "close_reason", tz)
        .unwrap_or_default()
        .into_iter()
        .map(|g| (g["key"].as_str().unwrap_or("").to_string(), g))
        .collect();
    let manual = reasons.get("manual");
    let tp = reasons.get("tp");
    let manual_wins: Vec<&TradeRow> = rows
        .iter()
        .filter(|r| r.close_reason.as_deref() == Some("manual") && r.is_win() && r.r_multiple.is_some())
        .collect();
    let tp_wins: Vec<&TradeRow> = rows
        .iter()
        .filter(|r| r.close_reason.as_deref() == Some("tp") && r.r_multiple.is_some())
        .collect();
    if manual.is_some() && tp.is_some() && !manual_wins.is_empty() && !tp_wins.is_empty() && manual_wins.len() >= MIN_SLICE
    {
        let avg_manual = manual_wins.iter().map(|r| r.r_multiple.unwrap()).sum::<f64>() / manual_wins.len() as f64;
        let avg_tp = tp_wins.iter().map(|r| r.r_multiple.unwrap()).sum::<f64>() / tp_wins.len() as f64;
        if avg_tp > avg_manual * 1.3 {
            out.push(Insight {
                scope: scope.into(),
                kind: "negative",
                code: "manual_exits",
                text: format!(
                    "Winners you close by hand average {}R; winners that reach TP average {}R. {} manual exits may be leaving R on the table.",
                    fmt_num(avg_manual, 2),
                    fmt_num(avg_tp, 2),
                    manual_wins.len()
                ),
                vars: json!({
                    "manual": avg_manual,
                    "tp": avg_tp,
                    "n": manual_wins.len(),
                }),
                impact: manual_wins.iter().map(|r| r.net_pnl).sum::<f64>() * 0.3,
            });
        }
    }
    if let Some(sl) = reasons.get("sl") {
        let sl_trades = sl["trades"].as_i64().unwrap_or(0) as f64;
        if n > 0.0 && sl_trades / n >= 0.5 {
            out.push(Insight {
                scope: scope.into(),
                kind: "neutral",
                code: "stop_share",
                text: format!(
                    "{:.0}% of trades end at the stop-loss. Check whether stops sit at obvious levels or entries are early.",
                    sl_trades / n * 100.0
                ),
                vars: json!({"pct": sl_trades / n * 100.0}),
                impact: sl["net_pnl"].as_f64().unwrap_or(0.0).abs() * 0.2,
            });
        }
    }

    // How much of the favourable move winners keep.
    let captured: Vec<f64> = rows
        .iter()
        .filter_map(|r| match (r.points, r.mfe_points) {
            (Some(p), Some(m)) if r.is_win() && m > 0.0 => Some(p / m),
            _ => None,
        })
        .collect();
    if captured.len() >= MIN_SLICE {
        let avg_cap = captured.iter().sum::<f64>() / captured.len() as f64;
        out.push(Insight {
            scope: scope.into(),
            kind: if avg_cap < 0.5 { "negative" } else { "positive" },
            code: "capture",
            text: format!("Winners keep {:.0}% of their best open profit on average.", avg_cap * 100.0),
            vars: json!({"pct": avg_cap * 100.0}),
            impact: s["gross_profit"].as_f64().unwrap_or(0.0) * (1.0 - avg_cap) * 0.3,
        });
    }

    // Holding time.
    let hw = s["avg_hold_win_min"].as_f64();
    let hl = s["avg_hold_loss_min"].as_f64();
    if let (Some(hw), Some(hl)) = (hw.filter(|v| *v != 0.0), hl.filter(|v| *v != 0.0)) {
        if hl > 1.5 * hw {
            out.push(Insight {
                scope: scope.into(),
                kind: "negative",
                code: "hold_losers",
                text: format!(
                    "Losers are held {:.0} min vs {:.0} min for winners — cutting losers sooner would help.",
                    hl, hw
                ),
                vars: json!({"loss": hl, "win": hw}),
                impact: s["gross_loss"].as_f64().unwrap_or(0.0).abs() * 0.2,
            });
        }
    }

    // Emotions and mistakes tagged in the journal (tags that always co-occur are reported once).
    let mut seen_sets: HashSet<Vec<i64>> = HashSet::new();
    for by in ["mistake", "emotion"] {
        for g in _slices(rows, by, tz) {
            let key = g["key"].as_str().unwrap_or("");
            let mut member_ids: Vec<i64> = rows
                .iter()
                .filter(|r| {
                    if by == "mistake" {
                        r.mistakes.iter().any(|m| m == key)
                    } else {
                        r.emotions.iter().any(|m| m == key)
                    }
                })
                .map(|r| r.id)
                .collect();
            member_ids.sort_unstable();
            let net = g["net_pnl"].as_f64().unwrap_or(0.0);
            if net < 0.0 && seen_sets.insert(member_ids) {
                out.push(Insight {
                    scope: scope.into(),
                    kind: "negative",
                    code: "tagged",
                    text: format!(
                        "Trades tagged '{}' ({}): {} trades, net {}, {} win rate.",
                        key,
                        by,
                        g["trades"].as_i64().unwrap_or(0),
                        _m(net),
                        _pct(g["win_rate"].as_f64())
                    ),
                    vars: json!({
                        "key": key,
                        "by": by,
                        "trades": g["trades"],
                        "net": net,
                        "wr": g["win_rate"],
                    }),
                    impact: net.abs(),
                });
            }
        }
    }

    if out.len() > 1 {
        out[1..].sort_by(|a, b| b.impact.partial_cmp(&a.impact).unwrap_or(std::cmp::Ordering::Equal));
    }
    out
}

pub fn instrument_insights(rows: &[TradeRow], tz: Tz) -> HashMap<String, Vec<Insight>> {
    let mut by_inst: Vec<(String, Vec<&TradeRow>)> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for r in rows {
        let i = *index.entry(r.instrument.clone()).or_insert_with(|| {
            by_inst.push((r.instrument.clone(), Vec::new()));
            by_inst.len() - 1
        });
        by_inst[i].1.push(r);
    }
    by_inst
        .into_iter()
        .map(|(inst, rs)| {
            let owned: Vec<TradeRow> = rs.into_iter().cloned().collect();
            let insights = insights_for(&inst, &owned, tz);
            (inst, insights)
        })
        .collect()
}

pub fn overall_insights(rows: &[TradeRow], tz: Tz, limit: usize) -> Vec<Insight> {
    let mut out = insights_for("overall", rows, tz);
    let groups = group_stats(rows, "instrument", tz).unwrap_or_default();
    if groups.len() >= 2 {
        let best = &groups[0];
        let worst = &groups[groups.len() - 1];
        let worst_net = worst["net_pnl"].as_f64().unwrap_or(0.0);
        if worst_net < 0.0 {
            out.push(Insight {
                scope: "overall".into(),
                kind: "negative",
                code: "biggest_leak",
                text: format!(
                    "{} is your biggest leak at {} over {} trades; {} is your best at {}.",
                    worst["key"].as_str().unwrap_or(""),
                    _m(worst_net),
                    worst["trades"].as_i64().unwrap_or(0),
                    best["key"].as_str().unwrap_or(""),
                    _m(best["net_pnl"].as_f64().unwrap_or(0.0))
                ),
                vars: json!({
                    "worst": worst["key"],
                    "net": worst_net,
                    "trades": worst["trades"],
                    "best": best["key"],
                    "best_net": best["net_pnl"],
                }),
                impact: worst_net.abs(),
            });
        }
    }
    let head: Vec<Insight> = out.iter().take(1).cloned().collect();
    let mut rest: Vec<Insight> = out.into_iter().skip(1).collect();
    rest.sort_by(|a, b| b.impact.partial_cmp(&a.impact).unwrap_or(std::cmp::Ordering::Equal));
    let mut result = head;
    result.extend(rest);
    result.truncate(limit);
    result
}
