//! Account money: balance, equity, deposits, return, balance over time and prop rules.

use std::collections::HashMap;
use std::path::Path;

use chrono::{DateTime, Duration, Utc};
use rusqlite::{named_params, Connection, OptionalExtension};
use serde_json::{json, Map, Value};

use crate::model::{Account, CashFlow};
use crate::settings::get_setting;
use crate::util::{db_dt, db_dt_opt, iso, iso_utc, now, parse_dt, round_n};

const DEPOSIT_TYPES: [&str; 1] = ["balance"];
const KINDS: [&str; 5] = ["challenge1", "challenge2", "proplive", "real", "demo"];
const GROUPS: [(&str, &str); 6] = [
    ("prop_phase", "Prop phase"),
    ("prop_live", "Prop live"),
    ("real", "Real"),
    ("demo", "Demo"),
    ("unclassified", "Unclassified"),
    ("archive", "Archive"),
];

fn visible_accounts(conn: &Connection) -> Vec<Account> {
    let Ok(mut stmt) = conn.prepare(
        "SELECT * FROM accounts WHERE hidden_at IS NULL
         ORDER BY CASE source WHEN 'mt5' THEN 0 ELSE 1 END, id",
    ) else {
        return vec![];
    };
    let rows = stmt.query_map([], Account::from_row);
    rows.map(|r| r.flatten().collect()).unwrap_or_default()
}

fn mt5_accounts(conn: &Connection) -> Vec<Account> {
    visible_accounts(conn).into_iter().filter(|a| a.source == "mt5").collect()
}

fn get_account(conn: &Connection, id: i64) -> Result<Option<Account>, String> {
    conn.query_row("SELECT * FROM accounts WHERE id = ?1", [id], Account::from_row)
        .optional()
        .map_err(|e| e.to_string())
}

fn primary_currency(accounts: &[Account]) -> Option<String> {
    let mut counts: Vec<(String, i64)> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for a in accounts {
        let i = *index.entry(a.currency.clone()).or_insert_with(|| {
            counts.push((a.currency.clone(), 0));
            counts.len() - 1
        });
        counts[i].1 += 1;
    }
    let mut best: Option<&(String, i64)> = None;
    for c in &counts {
        if best.map_or(true, |b| c.1 > b.1) {
            best = Some(c);
        }
    }
    best.map(|c| c.0.clone())
}

fn cash_flows(conn: &Connection, account_id: i64) -> Vec<CashFlow> {
    let Ok(mut stmt) = conn.prepare("SELECT * FROM cash_flows WHERE account_id = ?1") else {
        return vec![];
    };
    let rows = stmt.query_map([account_id], CashFlow::from_row);
    rows.map(|r| r.flatten().collect()).unwrap_or_default()
}

/// Past challenge phases, newest first. A sync logs one row when a phase is
/// passed or breached; the phase start keeps it from logging twice.
fn attempt_history(conn: &Connection, account_id: i64) -> Value {
    let Ok(mut stmt) = conn.prepare(
        "SELECT phase, started_at, ended_at, result, balance FROM challenge_attempts
         WHERE account_id = ?1 ORDER BY ended_at DESC, id DESC LIMIT 10",
    ) else {
        return json!([]);
    };
    let rows = stmt.query_map([account_id], |r| {
        let started = r.get::<_, Option<String>>(1)?;
        let ended = r.get::<_, String>(2)?;
        Ok(json!({
            "phase": r.get::<_, String>(0)?,
            "started_at": started.and_then(|s| parse_dt(&s)).map(|t| iso(t, chrono_tz::UTC)),
            "ended_at": parse_dt(&ended).map(|t| iso(t, chrono_tz::UTC)),
            "result": r.get::<_, String>(3)?,
            "balance": r.get::<_, Option<f64>>(4)?,
        }))
    });
    json!(rows.map(|r| r.flatten().collect::<Vec<_>>()).unwrap_or_default())
}

fn scalar_f64(conn: &Connection, sql: &str, id: i64) -> f64 {
    conn.query_row(sql, [id], |r| r.get::<_, Option<f64>>(0))
        .optional()
        .ok()
        .flatten()
        .flatten()
        .unwrap_or(0.0)
}

fn group_key(kind: Option<&str>) -> &'static str {
    match kind {
        Some("challenge1") | Some("challenge2") => "prop_phase",
        Some("proplive") => "prop_live",
        Some("real") => "real",
        Some("demo") => "demo",
        _ => "unclassified",
    }
}

/// Per account and in total; other currencies join the total through `fx_rates`.
///
/// `scope` narrows the list to one account; group totals and the primary
/// currency always come from the full list so switching accounts does not
/// change the currency of the totals.
pub fn account_overview(conn: &Connection, scope: Option<&[i64]>) -> Value {
    let all = visible_accounts(conn);
    let scoped: Vec<Account> = match scope {
        Some(ids) => all.iter().filter(|a| ids.contains(&a.id)).cloned().collect(),
        None => all.clone(),
    };
    let currency = match scope {
        Some(_) => scoped.first().map(|a| a.currency.clone()),
        None => primary_currency(&mt5_accounts(conn)),
    };
    let mut items: Vec<Value> = Vec::new();
    for a in &scoped {
        let flows = cash_flows(conn, a.id);
        let is_deposit = |f: &CashFlow| DEPOSIT_TYPES.contains(&f.r#type.as_str());
        let deposits: f64 = flows.iter().filter(|f| is_deposit(f) && f.amount > 0.0).map(|f| f.amount).sum();
        let withdrawals: f64 = -flows.iter().filter(|f| is_deposit(f) && f.amount < 0.0).map(|f| f.amount).sum::<f64>();
        let other: f64 = flows.iter().filter(|f| !is_deposit(f)).map(|f| f.amount).sum();
        let realised = scalar_f64(
            conn,
            "SELECT COALESCE(SUM(net_pnl), 0.0) FROM trades WHERE account_id = ?1 AND status = 'closed'",
            a.id,
        );
        let floating = scalar_f64(
            conn,
            "SELECT COALESCE(SUM(floating_pnl), 0.0) FROM trades WHERE account_id = ?1 AND status = 'open'",
            a.id,
        );
        let closed_trades: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM trades WHERE account_id = ?1 AND status = 'closed'",
                [a.id],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let computed = deposits - withdrawals + other + realised;
        let balance = a.balance.unwrap_or(computed);
        let equity = a.equity.unwrap_or(balance + floating);
        let net_deposits = deposits - withdrawals;
        let trading = balance - net_deposits;
        items.push(json!({
            "id": a.id,
            "source": a.source,
            "name": a.name,
            "broker": a.broker,
            "login": a.login,
            "currency": a.currency,
            "trade_mode": a.trade_mode,
            "kind": a.kind.as_deref(),
            "challenge": a.challenge.as_deref(),
            "initial_balance": a.initial_balance,
            "target_pct": a.target_pct,
            "max_dd_pct": a.max_dd_pct,
            "daily_dd_pct": a.daily_dd_pct,
            "dd_mode": a.dd_mode.as_deref(),
            "consistency_pct": a.consistency_pct,
            "min_days": a.min_days,
            "profit_split_pct": a.profit_split_pct,
            "challenge_cost": a.challenge_cost,
            "max_positions": a.max_positions,
            "news_minutes": a.news_minutes,
            "weekend_rule": a.weekend_rule,
            "archived": a.archived_at.is_some(),
            "balance": round_n(balance, 2),
            "equity": round_n(equity, 2),
            "floating": round_n(equity - balance, 2),
            "deposits": round_n(deposits, 2),
            "withdrawals": round_n(withdrawals, 2),
            "net_deposits": round_n(net_deposits, 2),
            "trading_pnl": round_n(trading, 2),
            "closed_trades": closed_trades,
            "net_pnl": round_n(realised, 2),
            "return_pct": if net_deposits > 0.0 { json!(round_n(trading / net_deposits, 4)) } else { Value::Null },
            // True when the journal's own maths lands on MT5's reported balance.
            "reconciled": a.balance.is_some() && (computed - a.balance.unwrap()).abs() < 0.01,
            "as_of": a.ea_seen_at.map(|d| iso(d, chrono_tz::UTC)),
            "prop": prop_metrics(conn, a, balance, now()),
            "attempts": attempt_history(conn, a.id),
        }));
    }

    // `fx_rates` maps a currency to its value in the main currency, so
    // accounts outside it can join the all-accounts total instead of vanishing.
    let fx = get_setting(conn, "fx_rates");
    let rate = |code: &str| -> Option<f64> {
        if Some(code) == currency.as_deref() {
            Some(1.0)
        } else if scope.is_none() {
            fx.get(code).and_then(Value::as_f64).filter(|r| *r > 0.0)
        } else {
            None
        }
    };
    let main: Vec<(&Value, f64)> = items
        .iter()
        .filter(|i| scope.is_some() || i["source"].as_str() == Some("mt5"))
        .filter_map(|i| Some((i, rate(i["currency"].as_str()?)?)))
        .collect();
    let total = if main.is_empty() {
        Value::Null
    } else {
        let keys = ["balance", "equity", "floating", "deposits", "withdrawals", "net_deposits", "trading_pnl", "net_pnl"];
        let mut t = serde_json::Map::new();
        for k in keys {
            let sum: f64 = main.iter().map(|(i, r)| i[k].as_f64().unwrap_or(0.0) * r).sum();
            t.insert(k.into(), json!(round_n(sum, 2)));
        }
        t.insert("currency".into(), json!(currency));
        let net_deposits = t["net_deposits"].as_f64().unwrap_or(0.0);
        let trading = t["trading_pnl"].as_f64().unwrap_or(0.0);
        t.insert(
            "return_pct".into(),
            if net_deposits > 0.0 { json!(round_n(trading / net_deposits, 4)) } else { Value::Null },
        );
        t.insert("accounts".into(), json!(main.len()));
        t.insert("reconciled".into(), json!(main.iter().all(|(i, _)| i["reconciled"].as_bool().unwrap_or(false))));
        let as_of = main.iter().filter_map(|(i, _)| i["as_of"].as_str()).max();
        t.insert("as_of".into(), as_of.map(|s| json!(s)).unwrap_or(Value::Null));
        Value::Object(t)
    };

    let groups: Vec<Value> = GROUPS
        .iter()
        .filter_map(|(key, label)| {
            let members: Vec<&Value> = items
                .iter()
                .filter(|i| {
                    let archived = i["archived"].as_bool().unwrap_or(false);
                    if *key == "archive" {
                        archived
                    } else {
                        !archived && group_key(i["kind"].as_str()) == *key
                    }
                })
                .collect();
            if members.is_empty() {
                return None;
            }
            // A group is listed even when its accounts are not in the main
            // currency, otherwise those accounts vanish from the sidebar.
            let first = members[0]["currency"].as_str();
            let single = members.iter().all(|i| i["currency"].as_str() == first);
            let group_currency = if single { first } else { currency.as_deref() };
            let sum = |k: &str| {
                round_n(
                    members
                        .iter()
                        .filter(|i| i["currency"].as_str() == group_currency)
                        .map(|i| i[k].as_f64().unwrap_or(0.0))
                        .sum(),
                    2,
                )
            };
            Some(json!({
                "key": key,
                "label": label,
                "currency": group_currency,
                "accounts": members.len(),
                "balance": sum("balance"),
                "equity": sum("equity"),
                "floating": sum("floating"),
                "net_pnl": sum("net_pnl"),
                "trading_pnl": sum("trading_pnl"),
            }))
        })
        .collect();

    json!({"accounts": items, "total": total, "groups": groups})
}

fn first_deposit(conn: &Connection, account_id: i64) -> Option<f64> {
    conn.query_row(
        "SELECT amount FROM deals
         WHERE account_id = ?1 AND type = 'balance' AND amount > 0
         ORDER BY time, ticket LIMIT 1",
        [account_id],
        |r| r.get::<_, f64>(0),
    )
    .optional()
    .ok()
    .flatten()
}

fn deal_amounts(conn: &Connection, account_id: i64) -> Vec<f64> {
    let Ok(mut stmt) = conn.prepare(
        "SELECT (profit + commission + fee + swap) FROM deals
         WHERE account_id = ?1 ORDER BY time, ticket",
    ) else {
        return vec![];
    };
    let rows = stmt.query_map([account_id], |r| r.get::<_, f64>(0));
    rows.map(|r| r.flatten().collect()).unwrap_or_default()
}

fn balance_before(conn: &Connection, account_id: i64, time: DateTime<Utc>) -> f64 {
    conn.query_row(
        "SELECT COALESCE(SUM(profit + commission + fee + swap), 0.0) FROM deals
         WHERE account_id = ?1 AND time < ?2",
        rusqlite::params![account_id, db_dt(&time)],
        |r| r.get::<_, f64>(0),
    )
    .unwrap_or(0.0)
}

/// The UTC instant of the last midnight on the broker's clock.
fn broker_day_start(now: DateTime<Utc>, offset_sec: i64) -> DateTime<Utc> {
    let offset = Duration::seconds(offset_sec);
    let broker_date = (now + offset).date_naive();
    (broker_date.and_hms_opt(0, 0, 0).unwrap() - offset).and_utc()
}

/// Challenge progress and drawdown against the account's own rules.
///
/// The starting balance is the user's initial balance, or the first deposit
/// when it was never set. All balances are closed-balance: floating P&L is
/// shown separately by the overview and is not part of a prop rule.
pub fn prop_metrics(conn: &Connection, a: &Account, balance: f64, now: DateTime<Utc>) -> Value {
    // Real and demo accounts have no prop rules; the settings hide their fields.
    if matches!(a.kind.as_deref(), Some("real" | "demo")) {
        return Value::Null;
    }
    let Some(initial) = a.initial_balance.or_else(|| first_deposit(conn, a.id)) else {
        return Value::Null;
    };
    let mut running = 0.0;
    let mut peak = initial;
    for amount in deal_amounts(conn, a.id) {
        running += amount;
        peak = peak.max(running);
    }
    peak = peak.max(balance);

    let dd_mode = a.dd_mode.as_deref().unwrap_or("static");
    let reference = if dd_mode == "trailing" { peak } else { initial };
    let profit = balance - initial;
    let target_amount = a.target_pct.map(|p| initial * p / 100.0);
    let target_progress = target_amount.filter(|t| *t > 0.0).map(|t| profit / t);
    let target_hit = target_amount.map(|t| profit >= t - 1e-9);
    let dd_limit = a.max_dd_pct.map(|p| initial * p / 100.0);
    let dd_used = reference - balance;
    let dd_remaining = dd_limit.map(|l| l - dd_used);
    let dd_breached = dd_limit.map(|l| dd_used >= l - 1e-9);
    let day_start = balance_before(conn, a.id, broker_day_start(now, a.utc_offset_sec));
    let daily_used = day_start - balance;
    let daily_limit = a.daily_dd_pct.map(|p| initial * p / 100.0);
    let daily_remaining = daily_limit.map(|l| l - daily_used);
    let daily_breached = daily_limit.map(|l| daily_used >= l - 1e-9);
    let open_positions: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM trades WHERE account_id = ?1 AND status = 'open'",
            [a.id],
            |r| r.get(0),
        )
        .unwrap_or(0);

    // The trader's share of the profit, less what the attempt cost: the money
    // actually earned on the prop. A losing phase pays nothing, so the fee is
    // all there is to lose.
    let payout = a.profit_split_pct.map(|p| profit.max(0.0) * p / 100.0);
    let attempt_roi = match (payout, a.challenge_cost) {
        (Some(p), Some(c)) if c > 0.0 => Some((p - c) / c),
        _ => None,
    };

    // Consistency and trading days count the closed trades of this phase: from
    // the last promotion when there was one, otherwise the whole history.
    let mut by_day: HashMap<chrono::NaiveDate, f64> = HashMap::new();
    let phase = a.phase_started_at.map(|t| db_dt(&t));
    if let Ok(mut stmt) = conn.prepare(
        "SELECT close_time, net_pnl FROM trades
         WHERE account_id = ?1 AND status = 'closed' AND close_time IS NOT NULL
           AND (?2 IS NULL OR close_time >= ?2)",
    ) {
        if let Ok(rows) = stmt.query_map(rusqlite::params![a.id, &phase], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?))
        }) {
            for (close, net) in rows.flatten() {
                if let Some(t) = parse_dt(&close) {
                    let day = (t + Duration::seconds(a.utc_offset_sec)).date_naive();
                    *by_day.entry(day).or_insert(0.0) += net;
                }
            }
        }
    }
    let trading_days = by_day.len() as i64;
    let best_day = by_day.values().copied().fold(0.0, f64::max);
    let phase_profit: f64 = by_day.values().sum();
    let consistency = (phase_profit > 0.0 && best_day > 0.0).then(|| best_day / phase_profit);

    // News and weekend rules look at the trades of this phase too.
    let news_minutes = a.news_minutes.filter(|m| *m > 0);
    let weekend_rule = a.weekend_rule == Some(true);
    let mut rule_trades: Vec<crate::news::RuleTrade> = Vec::new();
    if news_minutes.is_some() || weekend_rule {
        if let Ok(mut stmt) = conn.prepare(
            "SELECT symbol, open_time, close_time FROM trades
             WHERE account_id = ?1 AND (?2 IS NULL OR open_time >= ?2 OR status = 'open')",
        ) {
            if let Ok(rows) = stmt.query_map(rusqlite::params![a.id, &phase], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                ))
            }) {
                for (symbol, open, close) in rows.flatten() {
                    if let Some(open) = parse_dt(&open) {
                        rule_trades.push(crate::news::RuleTrade {
                            symbol,
                            open,
                            close: close.as_deref().and_then(parse_dt),
                        });
                    }
                }
            }
        }
    }
    let news_violations = news_minutes.and_then(|m| crate::news::news_violations(conn, a.id, &rule_trades, m));
    let weekend_violations = weekend_rule.then(|| crate::news::weekend_violations(&rule_trades, now));

    json!({
        "initial_balance": round_n(initial, 2),
        "balance": round_n(balance, 2),
        "profit": round_n(profit, 2),
        "target_amount": target_amount.map(|v| round_n(v, 2)),
        "target_progress": target_progress.map(|v| round_n(v, 4)),
        "target_hit": target_hit,
        "dd_mode": dd_mode,
        "dd_reference": round_n(reference, 2),
        "dd_limit": dd_limit.map(|v| round_n(v, 2)),
        "dd_used": round_n(dd_used, 2),
        "dd_remaining": dd_remaining.map(|v| round_n(v, 2)),
        "dd_breached": dd_breached,
        "peak_balance": round_n(peak, 2),
        "daily_start": round_n(day_start, 2),
        "daily_used": round_n(daily_used, 2),
        "daily_limit": daily_limit.map(|v| round_n(v, 2)),
        "daily_remaining": daily_remaining.map(|v| round_n(v, 2)),
        "daily_breached": daily_breached,
        "consistency": consistency.map(|v| round_n(v, 4)),
        "consistency_limit": a.consistency_pct.map(|p| round_n(p / 100.0, 4)),
        "consistency_breached": match (consistency, a.consistency_pct) {
            (Some(c), Some(p)) => Some(c > p / 100.0 + 1e-9),
            _ => None,
        },
        "trading_days": trading_days,
        "min_days": a.min_days,
        "min_days_met": a.min_days.map(|m| trading_days >= m),
        "payout": payout.map(|v| round_n(v, 2)),
        "attempt_cost": a.challenge_cost,
        "attempt_roi": attempt_roi.map(|v| round_n(v, 4)),
        "open_positions": open_positions,
        "max_positions": a.max_positions,
        "positions_ok": a.max_positions.map(|m| open_positions <= m),
        "news_minutes": news_minutes,
        "news_violations": news_violations,
        "news_ok": news_violations.map(|v| v == 0),
        "weekend_rule": a.weekend_rule,
        "weekend_violations": weekend_violations,
        "weekend_ok": weekend_violations.map(|v| v == 0),
    })
}

/// Log a finished phase once. The phase start is the key, so a sync that keeps
/// seeing the same breach does not add another row.
fn log_attempt(conn: &Connection, a: &Account, result: &str, balance: f64) -> Result<(), String> {
    let Some(phase) = a.kind.as_deref() else {
        return Ok(());
    };
    let started = db_dt(&a.phase_started_at.unwrap_or(a.created_at));
    let exists = conn
        .query_row(
            "SELECT 1 FROM challenge_attempts WHERE account_id = ?1 AND phase = ?2 AND started_at = ?3",
            rusqlite::params![a.id, phase, started],
            |_| Ok(()),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .is_some();
    if exists {
        return Ok(());
    }
    conn.execute(
        "INSERT INTO challenge_attempts (account_id, phase, started_at, ended_at, result, balance)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        rusqlite::params![a.id, phase, started, db_dt(&now()), result, balance],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Move a challenge to its next phase when the profit target is reached.
/// The next phase starts from the balance at promotion time, so its target
/// and drawdown are measured from there. A phase that breaks the drawdown
/// rules is recorded as a failed attempt instead.
pub fn advance_challenges(conn: &Connection) -> Result<usize, String> {
    let mut advanced = 0;
    for a in visible_accounts(conn) {
        if a.archived_at.is_some() {
            continue;
        }
        let next = match a.kind.as_deref() {
            Some("challenge1") => "challenge2",
            Some("challenge2") => "proplive",
            _ => continue,
        };
        let Some(balance) = a.balance else { continue };
        let m = prop_metrics(conn, &a, balance, now());
        if ["dd_breached", "daily_breached"].iter().any(|k| m[*k].as_bool() == Some(true)) {
            log_attempt(conn, &a, "failed", balance)?;
            continue;
        }
        if m["target_hit"].as_bool() != Some(true) {
            continue;
        }
        log_attempt(conn, &a, "passed", balance)?;
        conn.execute(
            "UPDATE accounts SET kind = ?1, initial_balance = ?2, phase_started_at = ?3 WHERE id = ?4",
            rusqlite::params![next, balance, db_dt(&now()), a.id],
        )
        .map_err(|e| e.to_string())?;
        advanced += 1;
    }
    Ok(advanced)
}

fn in_list(ids: &[i64]) -> String {
    ids.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",")
}

/// Account balance after each deal in [start, end), starting from the balance at `start`.
pub fn balance_curve(
    conn: &Connection,
    start: Option<DateTime<Utc>>,
    end: Option<DateTime<Utc>>,
    scope: Option<&[i64]>,
) -> Vec<Value> {
    let accounts = visible_accounts(conn);
    let ids: Vec<i64> = match scope {
        Some(ids) => accounts.iter().filter(|a| ids.contains(&a.id)).map(|a| a.id).collect(),
        None => {
            let mt5 = mt5_accounts(conn);
            let currency = primary_currency(&mt5);
            mt5.iter()
                .filter(|a| Some(&a.currency) == currency.as_ref())
                .map(|a| a.id)
                .collect()
        }
    };
    if ids.is_empty() {
        return vec![];
    }
    let list = in_list(&ids);
    let amount = "(profit + commission + fee + swap)";

    let opening = match start {
        Some(s) => conn
            .query_row(
                &format!("SELECT COALESCE(SUM({amount}), 0.0) FROM deals WHERE account_id IN ({list}) AND time < ?1"),
                [db_dt(&s)],
                |r| r.get::<_, Option<f64>>(0),
            )
            .optional()
            .ok()
            .flatten()
            .flatten()
            .unwrap_or(0.0),
        None => 0.0,
    };

    let mut sql = format!(
        "SELECT time, {amount}, type FROM deals WHERE account_id IN ({list})"
    );
    if start.is_some() {
        sql.push_str(" AND time >= ?1");
    }
    if end.is_some() {
        sql.push_str(if start.is_some() { " AND time < ?2" } else { " AND time < ?1" });
    }
    sql.push_str(" ORDER BY time, ticket");

    let mut params: Vec<String> = Vec::new();
    if let Some(s) = start {
        params.push(db_dt(&s));
    }
    if let Some(e) = end {
        params.push(db_dt(&e));
    }

    let mut points: Vec<Value> = Vec::new();
    let mut balance = opening;
    if let (Some(s), true) = (start, opening.abs() > 0.005) {
        points.push(json!({
            "time": iso(s, chrono_tz::UTC),
            "balance": round_n(opening, 2),
            "change": 0.0,
            "kind": "open",
        }));
    }
    if let Ok(mut stmt) = conn.prepare(&sql) {
        let rows = stmt.query_map(rusqlite::params_from_iter(params.iter()), |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, f64>(1)?,
                r.get::<_, String>(2)?,
            ))
        });
        if let Ok(rows) = rows {
            for row in rows.flatten() {
                let (time, value, kind) = row;
                if value == 0.0 {
                    continue;
                }
                balance += value;
                points.push(json!({
                    "time": parse_dt(&time).map(iso_utc).unwrap_or(time),
                    "balance": round_n(balance, 2),
                    "change": round_n(value, 2),
                    "kind": if kind == "buy" || kind == "sell" { "trade" } else { "cash" },
                }));
            }
        }
    }
    points
}

fn patch_text(body: &Map<String, Value>, key: &str, current: Option<String>) -> Result<Option<String>, String> {
    match body.get(key) {
        None => Ok(current),
        Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => {
            let s = s.trim();
            Ok(if s.is_empty() { None } else { Some(s.to_string()) })
        }
        _ => Err(format!("{key} must be text")),
    }
}

fn patch_number(body: &Map<String, Value>, key: &str, current: Option<f64>) -> Result<Option<f64>, String> {
    let value = match body.get(key) {
        None => return Ok(current),
        Some(Value::Null) => None,
        Some(Value::Number(n)) => n.as_f64(),
        Some(Value::String(s)) if s.trim().is_empty() => None,
        Some(Value::String(s)) => Some(
            s.trim()
                .parse::<f64>()
                .map_err(|_| format!("{key} must be a number"))?,
        ),
        _ => return Err(format!("{key} must be a number")),
    };
    if let Some(v) = value {
        if !v.is_finite() || v < 0.0 {
            return Err(format!("{key} must be zero or more"));
        }
    }
    Ok(value)
}

/// Update the user-set kind and prop rules. Missing keys keep their value.
pub fn patch_account(conn: &Connection, id: i64, body: &Map<String, Value>) -> Result<(), String> {
    let a = get_account(conn, id)?.ok_or_else(|| "Account not found".to_string())?;
    let kind = patch_text(body, "kind", a.kind)?;
    if let Some(k) = &kind {
        if !KINDS.contains(&k.as_str()) {
            return Err(format!("kind must be one of {KINDS:?}"));
        }
    }
    let dd_mode = patch_text(body, "dd_mode", a.dd_mode)?;
    if let Some(m) = &dd_mode {
        if m != "static" && m != "trailing" {
            return Err("dd_mode must be static or trailing".to_string());
        }
    }
    let challenge = patch_text(body, "challenge", a.challenge)?.map(|s| s.chars().take(64).collect::<String>());
    let initial_balance = patch_number(body, "initial_balance", a.initial_balance)?;
    let target_pct = patch_number(body, "target_pct", a.target_pct)?;
    let max_dd_pct = patch_number(body, "max_dd_pct", a.max_dd_pct)?;
    let daily_dd_pct = patch_number(body, "daily_dd_pct", a.daily_dd_pct)?;
    let consistency_pct = patch_number(body, "consistency_pct", a.consistency_pct)?;
    let min_days = patch_number(body, "min_days", a.min_days.map(|v| v as f64))?.map(|v| v.max(0.0) as i64);
    let profit_split_pct = patch_number(body, "profit_split_pct", a.profit_split_pct)?;
    let challenge_cost = patch_number(body, "challenge_cost", a.challenge_cost)?;
    let max_positions = patch_number(body, "max_positions", a.max_positions.map(|v| v as f64))?.map(|v| v as i64);
    let news_minutes = patch_number(body, "news_minutes", a.news_minutes.map(|v| v as f64))?.map(|v| v as i64);
    let weekend_rule = match body.get("weekend_rule") {
        None => a.weekend_rule,
        Some(Value::Bool(v)) => Some(*v),
        Some(Value::Null) => None,
        Some(_) => return Err("weekend_rule must be a boolean".to_string()),
    };
    let archived_at = match body.get("archived") {
        None => a.archived_at,
        Some(Value::Bool(true)) => Some(now()),
        Some(Value::Bool(false)) | Some(Value::Null) => None,
        Some(_) => return Err("archived must be a boolean".to_string()),
    };

    conn.execute(
        "UPDATE accounts SET kind = :kind, challenge = :challenge, initial_balance = :initial_balance,
            target_pct = :target_pct, max_dd_pct = :max_dd_pct, daily_dd_pct = :daily_dd_pct,
            consistency_pct = :consistency_pct, min_days = :min_days,
            profit_split_pct = :profit_split_pct, challenge_cost = :challenge_cost,
            max_positions = :max_positions, news_minutes = :news_minutes, weekend_rule = :weekend_rule,
            dd_mode = :dd_mode, archived_at = :archived_at
         WHERE id = :id",
        named_params! {
            ":kind": kind,
            ":challenge": challenge,
            ":initial_balance": initial_balance,
            ":target_pct": target_pct,
            ":max_dd_pct": max_dd_pct,
            ":daily_dd_pct": daily_dd_pct,
            ":consistency_pct": consistency_pct,
            ":min_days": min_days,
            ":profit_split_pct": profit_split_pct,
            ":challenge_cost": challenge_cost,
            ":max_positions": max_positions,
            ":news_minutes": news_minutes,
            ":weekend_rule": weekend_rule,
            ":dd_mode": dd_mode,
            ":archived_at": db_dt_opt(archived_at),
            ":id": id,
        },
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Remove an MT5 account's history and tombstone the row so a later sync cannot
/// bring it back. Returns `false` when the id does not exist.
pub fn delete_account(conn: &Connection, screenshots_dir: &Path, id: i64) -> Result<bool, String> {
    let Some(a) = get_account(conn, id)? else {
        return Ok(false);
    };
    if a.source == "manual" {
        return Err("The manual journal account can't be removed.".to_string());
    }
    let trade_ids: Vec<i64> = {
        let mut stmt = conn
            .prepare("SELECT id FROM trades WHERE account_id = ?1")
            .map_err(|e| e.to_string())?;
        let rows = stmt.query_map([id], |r| r.get::<_, i64>(0)).map_err(|e| e.to_string())?;
        rows.flatten().collect()
    };
    for trade_id in &trade_ids {
        let _ = std::fs::remove_dir_all(screenshots_dir.join(trade_id.to_string()));
    }
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    for table in ["trades", "deals", "cash_flows", "symbols", "position_excursions", "position_stops", "challenge_attempts"] {
        tx.execute(&format!("DELETE FROM {table} WHERE account_id = ?1"), [id])
            .map_err(|e| e.to_string())?;
    }
    tx.execute(
        "UPDATE accounts SET hidden_at = ?1, balance = NULL, equity = NULL, ea_seen_at = NULL WHERE id = ?2",
        rusqlite::params![db_dt(&now()), id],
    )
    .map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("schema.sql")).unwrap();
        conn
    }

    fn account(
        conn: &Connection,
        login: &str,
        initial: Option<f64>,
        target: Option<f64>,
        max_dd: Option<f64>,
        daily: Option<f64>,
        mode: &str,
        offset: i64,
    ) -> i64 {
        conn.execute(
            "INSERT INTO accounts (source, login, server, name, currency, utc_offset_sec, created_at,
                kind, initial_balance, target_pct, max_dd_pct, daily_dd_pct, dd_mode)
             VALUES ('mt5', ?1, 'S', ?1, 'USD', ?7, ?8, 'challenge1', ?2, ?3, ?4, ?5, ?6)",
            rusqlite::params![login, initial, target, max_dd, daily, mode, offset, db_dt(&now())],
        )
        .unwrap();
        conn.last_insert_rowid()
    }

    fn deal(conn: &Connection, account_id: i64, ticket: i64, time: DateTime<Utc>, amount: f64) {
        conn.execute(
            "INSERT INTO deals (account_id, ticket, time, time_msc, type, entry, volume, price,
                commission, fee, swap, profit)
             VALUES (?1, ?2, ?3, 0, 'balance', 'in', 0, 0, 0, 0, 0, ?4)",
            rusqlite::params![account_id, ticket, db_dt(&time), amount],
        )
        .unwrap();
    }

    fn deposit(conn: &Connection, account_id: i64, ticket: i64, amount: f64) {
        conn.execute(
            "INSERT INTO cash_flows (account_id, ticket, time, amount, type)
             VALUES (?1, ?2, ?3, ?4, 'balance')",
            rusqlite::params![account_id, ticket, db_dt(&now()), amount],
        )
        .unwrap();
    }

    fn closed_trade(conn: &Connection, account_id: i64, ticket: i64, close: DateTime<Utc>, net: f64) {
        conn.execute(
            "INSERT INTO trades (id, account_id, source, leg, symbol, instrument, direction, status, volume,
                open_time, close_time, entry_price, commission, swap, gross_pnl, net_pnl, created_at, updated_at)
             VALUES (?1, ?2, 'mt5', 0, 'X', 'X', 'long', 'closed', 1, ?3, ?3, 1, 0, 0, ?4, ?4, ?3, ?3)",
            rusqlite::params![ticket, account_id, db_dt(&close), net],
        )
        .unwrap();
    }

    #[test]
    fn real_and_demo_accounts_have_no_prop_rules() {
        let conn = conn();
        let id = account(&conn, "1", Some(10_000.0), Some(10.0), Some(5.0), Some(2.0), "static", 0);
        for kind in ["real", "demo"] {
            patch_account(&conn, id, json!({ "kind": kind }).as_object().unwrap()).unwrap();
            let a = get_account(&conn, id).unwrap().unwrap();
            assert!(prop_metrics(&conn, &a, 10_000.0, now()).is_null(), "{kind}");
        }
    }

    #[test]
    fn prop_target_and_drawdown_static_vs_trailing() {
        let conn = conn();
        let now = Utc.with_ymd_and_hms(2026, 11, 25, 12, 0, 0).unwrap();
        let id = account(&conn, "1", Some(10_000.0), Some(10.0), Some(5.0), Some(2.0), "static", 0);
        deal(&conn, id, 1, now - Duration::days(2), 10_000.0);
        deal(&conn, id, 2, now - Duration::days(1), 600.0);
        deal(&conn, id, 3, now - Duration::hours(2), -400.0);

        let a = get_account(&conn, id).unwrap().unwrap();
        let m = prop_metrics(&conn, &a, 10_200.0, now);
        assert_eq!(m["profit"], 200.0);
        assert_eq!(m["target_amount"], 1_000.0);
        assert_eq!(m["target_progress"], 0.2);
        assert_eq!(m["dd_limit"], 500.0);
        assert_eq!(m["dd_used"], -200.0);
        assert_eq!(m["dd_remaining"], 700.0);
        // The 400 loss landed after the UTC day start, so it counts today.
        assert_eq!(m["daily_start"], 10_600.0);
        assert_eq!(m["daily_used"], 400.0);
        assert_eq!(m["daily_breached"], true);

        conn.execute("UPDATE accounts SET dd_mode = 'trailing' WHERE id = ?1", [id])
            .unwrap();
        let a = get_account(&conn, id).unwrap().unwrap();
        let m = prop_metrics(&conn, &a, 10_200.0, now);
        assert_eq!(m["peak_balance"], 10_600.0);
        assert_eq!(m["dd_used"], 400.0);
        assert_eq!(m["dd_remaining"], 100.0);
    }

    #[test]
    fn consistency_and_trading_days_follow_the_phase() {
        let conn = conn();
        let now = Utc.with_ymd_and_hms(2026, 11, 25, 12, 0, 0).unwrap();
        let id = account(&conn, "1", Some(10_000.0), Some(10.0), Some(5.0), Some(2.0), "static", 0);
        deal(&conn, id, 1, now - Duration::days(10), 10_000.0);
        // Three days: +600, +200, +200. The best day is 60% of the profit.
        closed_trade(&conn, id, 1, now - Duration::days(3), 600.0);
        closed_trade(&conn, id, 2, now - Duration::days(2), 200.0);
        closed_trade(&conn, id, 3, now - Duration::days(1), 200.0);

        patch_account(&conn, id, json!({"consistency_pct": 65.0, "min_days": 4}).as_object().unwrap())
            .unwrap();
        let a = get_account(&conn, id).unwrap().unwrap();
        let m = prop_metrics(&conn, &a, 11_000.0, now);
        assert_eq!(m["trading_days"], 3);
        assert_eq!(m["consistency"], 0.6);
        assert_eq!(m["consistency_limit"], 0.65);
        assert_eq!(m["consistency_breached"], false);
        assert_eq!(m["min_days"], 4);
        assert_eq!(m["min_days_met"], false);

        patch_account(&conn, id, json!({"consistency_pct": 50.0, "min_days": 3}).as_object().unwrap())
            .unwrap();
        let a = get_account(&conn, id).unwrap().unwrap();
        let m = prop_metrics(&conn, &a, 11_000.0, now);
        assert_eq!(m["consistency_breached"], true);
        assert_eq!(m["min_days_met"], true);

        // Only trades closed after a promotion count towards the next phase.
        conn.execute(
            "UPDATE accounts SET phase_started_at = ?1 WHERE id = ?2",
            rusqlite::params![db_dt(&(now - Duration::days(1) - Duration::hours(1))), id],
        )
        .unwrap();
        let a = get_account(&conn, id).unwrap().unwrap();
        let m = prop_metrics(&conn, &a, 11_000.0, now);
        assert_eq!(m["trading_days"], 1);
        assert_eq!(m["consistency"], 1.0);
    }

    #[test]
    fn news_and_weekend_rules_count_the_phase() {
        let conn = conn();
        let now = Utc.with_ymd_and_hms(2026, 11, 30, 12, 0, 0).unwrap();
        let id = account(&conn, "1", Some(10_000.0), Some(10.0), Some(5.0), Some(2.0), "static", 0);
        let insert = |ticket: i64, open: DateTime<Utc>, close: Option<DateTime<Utc>>, status: &str| {
            conn.execute(
                "INSERT INTO trades (id, account_id, source, leg, symbol, instrument, direction, status, volume,
                    open_time, close_time, entry_price, commission, swap, gross_pnl, net_pnl, created_at, updated_at)
                 VALUES (?1, ?2, 'mt5', 0, 'EURUSD', 'EURUSD', 'long', ?3, 1, ?4, ?5, 1, 0, 0, 0, 0, ?4, ?4)",
                rusqlite::params![ticket, id, status, db_dt(&open), close.map(|c| db_dt(&c))],
            )
            .unwrap();
        };
        // Opened on Friday and still open: held over Saturday.
        insert(1, now - Duration::days(3), None, "open");
        // Opened 10 minutes after a high-impact USD event.
        let event = Utc.with_ymd_and_hms(2026, 11, 25, 13, 30, 0).unwrap();
        insert(2, event + Duration::minutes(10), Some(event + Duration::hours(1)), "closed");
        conn.execute(
            "INSERT INTO news_events (title, country, impact, time, fetched_at) VALUES ('CPI', 'USD', 'High', ?1, ?1)",
            [db_dt(&event)],
        )
        .unwrap();

        patch_account(&conn, id, json!({"news_minutes": 30, "weekend_rule": true}).as_object().unwrap()).unwrap();
        let a = get_account(&conn, id).unwrap().unwrap();
        let m = prop_metrics(&conn, &a, 10_000.0, now);
        assert_eq!(m["news_violations"], 1);
        assert_eq!(m["news_ok"], false);
        assert_eq!(m["weekend_violations"], 1);
        assert_eq!(m["weekend_ok"], false);

        patch_account(&conn, id, json!({"news_minutes": null, "weekend_rule": false}).as_object().unwrap()).unwrap();
        let a = get_account(&conn, id).unwrap().unwrap();
        let m = prop_metrics(&conn, &a, 10_000.0, now);
        assert!(m["news_violations"].is_null());
        assert!(m["weekend_violations"].is_null());
    }

    #[test]
    fn payout_and_attempt_roi_use_the_split_and_the_fee() {
        let conn = conn();
        let now = Utc.with_ymd_and_hms(2026, 11, 25, 12, 0, 0).unwrap();
        let id = account(&conn, "1", Some(10_000.0), Some(10.0), Some(5.0), Some(2.0), "static", 0);
        deal(&conn, id, 1, now - Duration::days(2), 10_000.0);
        closed_trade(&conn, id, 1, now - Duration::days(1), 2_000.0);
        patch_account(&conn, id, json!({"profit_split_pct": 80.0, "challenge_cost": 500.0}).as_object().unwrap())
            .unwrap();

        let a = get_account(&conn, id).unwrap().unwrap();
        let m = prop_metrics(&conn, &a, 12_000.0, now);
        assert_eq!(m["payout"], 1_600.0);
        assert_eq!(m["attempt_cost"], 500.0);
        assert_eq!(m["attempt_roi"], 2.2);

        // A losing phase pays nothing, so the fee is the whole loss.
        let m = prop_metrics(&conn, &a, 9_500.0, now);
        assert_eq!(m["payout"], 0.0);
        assert_eq!(m["attempt_roi"], -1.0);
    }

    #[test]
    fn open_positions_are_counted_against_the_limit() {
        let conn = conn();
        let id = account(&conn, "1", Some(10_000.0), Some(10.0), Some(5.0), Some(2.0), "static", 0);
        for (ticket, status) in [(1, "open"), (2, "open"), (3, "closed")] {
            conn.execute(
                "INSERT INTO trades (id, account_id, source, leg, symbol, instrument, direction, status, volume,
                    open_time, entry_price, commission, swap, gross_pnl, net_pnl, created_at, updated_at)
                 VALUES (?1, ?2, 'mt5', 0, 'X', 'X', 'long', ?3, 1, datetime('now'), 1, 0, 0, 0, 0, datetime('now'), datetime('now'))",
                rusqlite::params![ticket, id, status],
            )
            .unwrap();
        }
        patch_account(&conn, id, json!({"max_positions": 2}).as_object().unwrap()).unwrap();
        let a = get_account(&conn, id).unwrap().unwrap();
        let m = prop_metrics(&conn, &a, 10_000.0, now());
        assert_eq!(m["open_positions"], 2);
        assert_eq!(m["positions_ok"], true);

        patch_account(&conn, id, json!({"max_positions": 1}).as_object().unwrap()).unwrap();
        let a = get_account(&conn, id).unwrap().unwrap();
        assert_eq!(prop_metrics(&conn, &a, 10_000.0, now())["positions_ok"], false);
    }

    #[test]
    fn daily_drawdown_resets_at_broker_midnight() {
        let conn = conn();
        let now = Utc.with_ymd_and_hms(2026, 11, 25, 12, 0, 0).unwrap();
        // Broker midnight is 19:00 UTC the previous day.
        let id = account(&conn, "2", Some(10_000.0), Some(10.0), Some(5.0), Some(2.0), "static", 5 * 3600);
        deal(&conn, id, 1, now - Duration::days(3), 10_000.0);
        deal(&conn, id, 2, now - Duration::hours(21), -500.0);
        deal(&conn, id, 3, now - Duration::hours(2), -300.0);

        let a = get_account(&conn, id).unwrap().unwrap();
        let m = prop_metrics(&conn, &a, 9_200.0, now);
        assert_eq!(m["daily_start"], 9_500.0);
        assert_eq!(m["daily_used"], 300.0);
        assert_eq!(m["daily_limit"], 200.0);
        assert_eq!(m["daily_breached"], true);
    }

    #[test]
    fn deleting_an_account_keeps_the_others() {
        let conn = conn();
        let a = account(&conn, "1", Some(10_000.0), None, None, None, "static", 0);
        let b = account(&conn, "2", Some(10_000.0), None, None, None, "static", 0);
        deal(&conn, a, 1, now(), 10_000.0);
        deal(&conn, b, 2, now(), 10_000.0);
        for (account_id, trade_id) in [(a, 10), (b, 20)] {
            conn.execute(
                "INSERT INTO trades (id, account_id, source, leg, symbol, instrument, direction,
                    status, volume, open_time, entry_price, commission, swap, gross_pnl, net_pnl,
                    created_at, updated_at)
                 VALUES (?1, ?2, 'mt5', 1, 'X', 'X', 'long', 'closed', 1, ?3, 1, 0, 0, 0, 0, ?3, ?3)",
                rusqlite::params![trade_id, account_id, db_dt(&now())],
            )
            .unwrap();
        }

        let dir = std::env::temp_dir().join("tj-test-shots");
        assert!(delete_account(&conn, &dir, a).unwrap());
        assert!(get_account(&conn, a).unwrap().unwrap().hidden_at.is_some());
        assert!(get_account(&conn, b).unwrap().unwrap().hidden_at.is_none());

        let overview = account_overview(&conn, None);
        let ids: Vec<i64> = overview["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["id"].as_i64().unwrap())
            .collect();
        assert!(!ids.contains(&a));
        assert!(ids.contains(&b));
        let a_trades: i64 = conn
            .query_row("SELECT COUNT(*) FROM trades WHERE account_id = ?1", [a], |r| r.get(0))
            .unwrap();
        let b_trades: i64 = conn
            .query_row("SELECT COUNT(*) FROM trades WHERE account_id = ?1", [b], |r| r.get(0))
            .unwrap();
        let a_deals: i64 = conn
            .query_row("SELECT COUNT(*) FROM deals WHERE account_id = ?1", [a], |r| r.get(0))
            .unwrap();
        assert_eq!((a_trades, b_trades, a_deals), (0, 1, 0));
    }

    #[test]
    fn archived_accounts_move_to_their_own_group() {
        let conn = conn();
        let a = account(&conn, "1", Some(10_000.0), None, None, None, "static", 0);
        let b = account(&conn, "2", Some(10_000.0), None, None, None, "static", 0);
        deal(&conn, a, 1, now(), 10_000.0);
        deal(&conn, b, 2, now(), 10_000.0);

        patch_account(&conn, b, json!({"archived": true}).as_object().unwrap()).unwrap();
        let overview = account_overview(&conn, None);
        let groups = overview["groups"].as_array().unwrap();
        let group = |key: &str| groups.iter().find(|g| g["key"] == key).cloned();
        assert_eq!(group("prop_phase").unwrap()["accounts"], 1);
        assert_eq!(group("archive").unwrap()["accounts"], 1);
        let row = overview["accounts"].as_array().unwrap().iter().find(|i| i["id"] == b).unwrap();
        assert_eq!(row["archived"], true);

        patch_account(&conn, b, json!({"archived": false}).as_object().unwrap()).unwrap();
        let overview = account_overview(&conn, None);
        let groups = overview["groups"].as_array().unwrap();
        assert!(groups.iter().all(|g| g["key"] != "archive"));
        assert_eq!(groups[0]["accounts"], 2);
    }

    #[test]
    fn accounts_in_another_currency_keep_their_group() {
        let conn = conn();
        let usd = account(&conn, "1", Some(10_000.0), None, None, None, "static", 0);
        let other = account(&conn, "2", Some(10_000.0), None, None, None, "static", 0);
        deal(&conn, usd, 1, now(), 10_000.0);
        deal(&conn, other, 2, now(), 10_000.0);
        conn.execute("UPDATE accounts SET currency = 'UST' WHERE id = ?1", [other])
            .unwrap();
        patch_account(&conn, usd, json!({"kind": "real"}).as_object().unwrap()).unwrap();
        patch_account(&conn, other, json!({"kind": null}).as_object().unwrap()).unwrap();

        let overview = account_overview(&conn, None);
        let groups = overview["groups"].as_array().unwrap();
        let group = |key: &str| groups.iter().find(|g| g["key"] == key).cloned();
        assert_eq!(group("real").unwrap()["currency"], "USD");
        let unclassified = group("unclassified").expect("group must stay listed");
        assert_eq!(unclassified["accounts"], 1);
        assert_eq!(unclassified["currency"], "UST");
    }

    fn attempts(conn: &Connection, account_id: i64) -> Vec<Value> {
        let mut stmt = conn
            .prepare("SELECT phase, result, balance FROM challenge_attempts WHERE account_id = ?1 ORDER BY id")
            .unwrap();
        let rows = stmt
            .query_map([account_id], |r| {
                Ok(json!({
                    "phase": r.get::<_, String>(0)?,
                    "result": r.get::<_, String>(1)?,
                    "balance": r.get::<_, Option<f64>>(2)?,
                }))
            })
            .unwrap();
        rows.flatten().collect()
    }

    #[test]
    fn hitting_the_target_advances_the_challenge() {
        let conn = conn();
        let id = account(&conn, "1", Some(10_000.0), Some(10.0), None, None, "static", 0);
        conn.execute("UPDATE accounts SET balance = 11_000.0 WHERE id = ?1", [id]).unwrap();

        assert_eq!(advance_challenges(&conn).unwrap(), 1);
        let a = get_account(&conn, id).unwrap().unwrap();
        assert_eq!(a.kind.as_deref(), Some("challenge2"));
        assert_eq!(a.initial_balance, Some(11_000.0));
        assert!(a.phase_started_at.is_some());
        let log = attempts(&conn, id);
        assert_eq!(log.len(), 1);
        assert_eq!(log[0]["phase"], "challenge1");
        assert_eq!(log[0]["result"], "passed");
        assert_eq!(log[0]["balance"], 11_000.0);

        // The next phase starts at zero profit, so it is not promoted again.
        assert_eq!(advance_challenges(&conn).unwrap(), 0);

        conn.execute("UPDATE accounts SET balance = 12_100.0 WHERE id = ?1", [id]).unwrap();
        assert_eq!(advance_challenges(&conn).unwrap(), 1);
        let a = get_account(&conn, id).unwrap().unwrap();
        assert_eq!(a.kind.as_deref(), Some("proplive"));
        assert_eq!(a.initial_balance, Some(12_100.0));
        assert_eq!(advance_challenges(&conn).unwrap(), 0);
        let log = attempts(&conn, id);
        assert_eq!(log.len(), 2);
        assert_eq!(log[1]["phase"], "challenge2");
        assert_eq!(log[1]["result"], "passed");
    }

    #[test]
    fn a_breach_is_logged_once_as_a_failed_attempt() {
        let conn = conn();
        let id = account(&conn, "1", Some(10_000.0), Some(10.0), Some(5.0), Some(2.0), "static", 0);
        conn.execute("UPDATE accounts SET balance = 9_000.0 WHERE id = ?1", [id]).unwrap();

        assert_eq!(advance_challenges(&conn).unwrap(), 0);
        assert_eq!(advance_challenges(&conn).unwrap(), 0);
        let log = attempts(&conn, id);
        assert_eq!(log.len(), 1);
        assert_eq!(log[0]["result"], "failed");
        assert_eq!(log[0]["balance"], 9_000.0);
        // A breached phase is not promoted.
        assert_eq!(get_account(&conn, id).unwrap().unwrap().kind.as_deref(), Some("challenge1"));
    }

    #[test]
    fn fx_rates_bring_other_currencies_into_the_total() {
        let conn = conn();
        let usd = account(&conn, "1", Some(10_000.0), None, None, None, "static", 0);
        let eur = account(&conn, "2", Some(10_000.0), None, None, None, "static", 0);
        deposit(&conn, usd, 1, 10_000.0);
        deposit(&conn, eur, 2, 10_000.0);
        conn.execute("UPDATE accounts SET currency = 'EUR' WHERE id = ?1", [eur]).unwrap();

        let total = account_overview(&conn, None)["total"].clone();
        assert_eq!(total["accounts"], 1);
        assert_eq!(total["balance"], 10_000.0);

        conn.execute(
            r#"INSERT INTO settings (key, value) VALUES ('fx_rates', '{"EUR": 1.1}')"#,
            [],
        )
        .unwrap();
        let total = account_overview(&conn, None)["total"].clone();
        assert_eq!(total["accounts"], 2);
        assert_eq!(total["currency"], "USD");
        assert_eq!(total["balance"], 21_000.0);
    }
}
