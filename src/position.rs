//! Turn the MT5 deals of one position into journal trades.
//!
//! A position normally becomes one trade: entries and partial exits are averaged
//! (volume-weighted). On netting accounts a reversal deal (`inout`) closes the
//! current trade and opens an opposite one, so a position can produce several
//! trades ("legs").

use chrono::{DateTime, Utc};

use crate::model::Deal;
use crate::util::round_n;

pub const EPS: f64 = 1e-9;
/// A stop only seen at close is often one trailed towards entry; beyond this it can't be the original risk.
const MAX_CLOSE_STOP_R: f64 = 5.0;

#[derive(Clone, Debug)]
pub struct OpenPositionInfo {
    pub sl: Option<f64>,
    pub tp: Option<f64>,
    pub floating_pnl: f64,
}

#[derive(Clone, Debug)]
pub struct FirstStop {
    pub sl: f64,
    pub time: DateTime<Utc>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SymbolSpec {
    pub point: Option<f64>,
    pub tick_size: Option<f64>,
    pub tick_value: Option<f64>,
}

type Fill = (f64, f64, DateTime<Utc>);

#[derive(Clone, Debug, Default)]
pub struct Leg {
    pub direction: String,
    pub entries: Vec<Fill>,
    pub exits: Vec<Fill>,
    pub initial_sl: Option<f64>,
    pub initial_tp: Option<f64>,
    pub final_sl: Option<f64>,
    pub final_tp: Option<f64>,
    pub close_reason: Option<String>,
    pub commission: f64,
    pub swap: f64,
    pub gross: f64,
}

impl Leg {
    fn new(direction: &str, sl: Option<f64>, tp: Option<f64>) -> Self {
        Self {
            direction: direction.to_string(),
            initial_sl: _nz(sl),
            initial_tp: _nz(tp),
            ..Default::default()
        }
    }

    fn entry_volume(&self) -> f64 {
        self.entries.iter().map(|(v, _, _)| *v).sum()
    }

    fn exit_volume(&self) -> f64 {
        self.exits.iter().map(|(v, _, _)| *v).sum()
    }

    fn open_volume(&self) -> f64 {
        self.entry_volume() - self.exit_volume()
    }

    fn closed(&self) -> bool {
        !self.entries.is_empty() && self.open_volume() <= EPS
    }
}

fn _nz(value: Option<f64>) -> Option<f64> {
    value.filter(|v| *v != 0.0)
}

fn _vwap(fills: &[Fill]) -> Option<f64> {
    let volume: f64 = fills.iter().map(|(v, _, _)| *v).sum();
    if volume <= EPS {
        return None;
    }
    Some(fills.iter().map(|(v, p, _)| v * p).sum::<f64>() / volume)
}

fn _direction(deal_type: &str) -> &'static str {
    if deal_type == "buy" {
        "long"
    } else {
        "short"
    }
}

fn close_reason(reason: Option<&str>) -> Option<String> {
    let reason = reason.filter(|r| !r.is_empty())?;
    Some(
        match reason {
            "sl" => "sl",
            "tp" => "tp",
            "so" => "stop_out",
            "client" | "mobile" | "web" => "manual",
            "expert" => "expert",
            other => other,
        }
        .to_string(),
    )
}

pub fn build_legs(deals: &[Deal]) -> Vec<Leg> {
    let mut order: Vec<&Deal> = deals.iter().collect();
    order.sort_by_key(|d| (d.time_msc, d.ticket));

    let mut legs: Vec<Leg> = Vec::new();
    let mut cur: Option<usize> = None;
    for d in order {
        if d.r#type != "buy" && d.r#type != "sell" {
            continue;
        }
        let costs = d.commission + d.fee;
        match d.entry.as_str() {
            "in" => {
                let needs_new = match cur {
                    None => true,
                    Some(i) => legs[i].closed(),
                };
                if needs_new {
                    legs.push(Leg::new(_direction(&d.r#type), d.sl, d.tp));
                    cur = Some(legs.len() - 1);
                }
                let i = cur.unwrap();
                legs[i].entries.push((d.volume, d.price, d.time));
                legs[i].commission += costs;
            }
            "out" | "out_by" => {
                let Some(i) = cur else {
                    // history starts mid-position; nothing to attach the exit to
                    continue;
                };
                legs[i].exits.push((d.volume, d.price, d.time));
                legs[i].commission += costs;
                legs[i].swap += d.swap;
                legs[i].gross += d.profit;
                legs[i].final_sl = _nz(d.sl);
                legs[i].final_tp = _nz(d.tp);
                legs[i].close_reason = close_reason(d.reason.as_deref());
            }
            "inout" => {
                let closing = match cur {
                    Some(i) if !legs[i].closed() => legs[i].open_volume(),
                    _ => 0.0,
                };
                let share = if d.volume > EPS { (closing / d.volume).min(1.0) } else { 0.0 };
                if let Some(i) = cur {
                    if closing > EPS {
                        legs[i].exits.push((closing, d.price, d.time));
                        legs[i].commission += costs * share;
                        legs[i].swap += d.swap;
                        legs[i].gross += d.profit;
                        legs[i].final_sl = _nz(d.sl);
                        legs[i].final_tp = _nz(d.tp);
                        legs[i].close_reason = Some("reversal".into());
                    }
                }
                let remaining = d.volume - closing;
                if remaining > EPS {
                    legs.push(Leg::new(_direction(&d.r#type), d.sl, d.tp));
                    let i = legs.len() - 1;
                    legs[i].entries.push((remaining, d.price, d.time));
                    legs[i].commission += costs * (1.0 - share);
                    cur = Some(i);
                }
            }
            _ => {}
        }
    }
    legs.retain(|leg| !leg.entries.is_empty());
    legs
}

/// A stop on the losing side of entry (one moved to breakeven or beyond no longer defines risk).
fn _protective(sl: Option<f64>, entry: f64, sign: i32) -> bool {
    sl.map_or(false, |sl| (entry - sl) * sign as f64 > EPS)
}

/// The stop that defines 1R, where it came from, and how long after entry it was set.
pub fn risk_stop(
    initial_sl: Option<f64>,
    first_stop: Option<&FirstStop>,
    final_sl: Option<f64>,
    entry: f64,
    sign: i32,
    open_time: DateTime<Utc>,
    exit_price: Option<f64>,
    close_reason: Option<&str>,
    adverse: Option<f64>,
    favourable: Option<f64>,
) -> (Option<f64>, Option<&'static str>, Option<i64>) {
    if let Some(sl) = _nz(initial_sl) {
        return (Some(sl), Some("entry"), Some(0));
    }
    if let Some(stop) = first_stop.filter(|s| _protective(Some(s.sl), entry, sign)) {
        let delay = (stop.time - open_time).num_seconds().max(0);
        return (Some(stop.sl), Some("added"), Some(delay));
    }
    if let (Some(exit_price), Some(final_sl)) = (exit_price, final_sl) {
        if _protective(Some(final_sl), entry, sign) {
            let distance = (entry - final_sl).abs();
            let held = close_reason == Some("sl") || adverse.map_or(false, |a| a < distance);
            let peak = (exit_price - entry).abs().max(favourable.unwrap_or(0.0));
            if held && peak / distance <= MAX_CLOSE_STOP_R {
                return (Some(final_sl), Some("close"), None);
            }
        }
    }
    (None, None, None)
}

#[derive(Clone, Debug)]
pub struct TradeFields {
    pub direction: String,
    pub status: &'static str,
    pub volume: f64,
    pub open_time: DateTime<Utc>,
    pub close_time: Option<DateTime<Utc>>,
    pub entry_price: f64,
    pub exit_price: Option<f64>,
    pub initial_sl: Option<f64>,
    pub initial_tp: Option<f64>,
    pub final_sl: Option<f64>,
    pub final_tp: Option<f64>,
    pub risk_sl: Option<f64>,
    pub sl_source: Option<&'static str>,
    pub sl_delay_seconds: Option<i64>,
    pub close_reason: Option<String>,
    pub commission: f64,
    pub swap: f64,
    pub gross_pnl: f64,
    pub net_pnl: f64,
    pub floating_pnl: Option<f64>,
    pub r_multiple: Option<f64>,
    pub points: Option<f64>,
    pub mfe_points: Option<f64>,
    pub mae_points: Option<f64>,
    pub holding_seconds: Option<i64>,
}

/// Compute every MT5-derived column of a trade (sessions are added by the caller).
pub fn leg_to_trade_fields(
    leg: &Leg,
    spec: Option<&SymbolSpec>,
    excursion: Option<(f64, f64)>,
    open_info: Option<&OpenPositionInfo>,
    first_stop: Option<&FirstStop>,
) -> TradeFields {
    let entry = _vwap(&leg.entries).expect("leg has entries");
    let exit = _vwap(&leg.exits);
    let sign = if leg.direction == "long" { 1 } else { -1 };
    let open_time = leg.entries[0].2;
    let closed = leg.closed();
    let close_time = if closed { leg.exits.last().map(|f| f.2) } else { None };
    let point = spec.and_then(|s| s.point).filter(|p| *p != 0.0);

    let mut final_sl = leg.final_sl;
    let mut final_tp = leg.final_tp;
    let mut floating = None;
    if !closed {
        if let Some(info) = open_info {
            final_sl = info.sl;
            final_tp = info.tp;
            floating = Some(info.floating_pnl);
        }
    }

    let mut adverse = None;
    let mut favourable = None;
    if let Some((high, low)) = excursion {
        adverse = Some(if sign == 1 { entry - low } else { high - entry }.max(0.0));
        favourable = Some(if sign == 1 { high - entry } else { entry - low }.max(0.0));
    }

    let (risk_sl, sl_source, sl_delay) = risk_stop(
        leg.initial_sl,
        first_stop,
        final_sl,
        entry,
        sign,
        open_time,
        if closed { exit } else { None },
        leg.close_reason.as_deref(),
        adverse,
        favourable,
    );

    let mut r_multiple = None;
    let mut points = None;
    let mut mfe = None;
    let mut mae = None;
    if closed {
        if let Some(exit) = exit {
            let movement = (exit - entry) * sign as f64;
            if let Some(point) = point {
                points = Some(movement / point);
            }
            if let Some(risk_sl) = risk_sl {
                let risk = (entry - risk_sl).abs();
                if risk > EPS {
                    r_multiple = Some(movement / risk);
                }
            }
        }
    }
    if closed {
        if let (Some((high, low)), Some(point)) = (excursion, point) {
            let (fav, adv) = if sign == 1 {
                (high - entry, entry - low)
            } else {
                (entry - low, high - entry)
            };
            mfe = Some(fav.max(0.0) / point);
            mae = Some(adv.max(0.0) / point);
        }
    }

    TradeFields {
        direction: leg.direction.clone(),
        status: if closed { "closed" } else { "open" },
        volume: leg.entry_volume(),
        open_time,
        close_time,
        entry_price: entry,
        exit_price: exit,
        initial_sl: leg.initial_sl,
        initial_tp: leg.initial_tp,
        final_sl,
        final_tp,
        risk_sl,
        sl_source,
        sl_delay_seconds: sl_delay,
        close_reason: if closed { leg.close_reason.clone() } else { None },
        commission: round_n(leg.commission, 2),
        swap: round_n(leg.swap, 2),
        gross_pnl: round_n(leg.gross, 2),
        net_pnl: round_n(leg.gross + leg.commission + leg.swap, 2),
        floating_pnl: floating,
        r_multiple,
        points,
        mfe_points: mfe,
        mae_points: mae,
        holding_seconds: close_time.map(|close| (close - open_time).num_seconds()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn deal(ticket: i64, entry: &str, kind: &str, volume: f64, price: f64, time_msc: i64) -> Deal {
        Deal {
            id: ticket,
            account_id: 1,
            ticket,
            order: None,
            position_id: Some(1),
            time: Utc.timestamp_millis_opt(time_msc).unwrap(),
            time_msc,
            r#type: kind.into(),
            entry: entry.into(),
            symbol: Some("EURUSD".into()),
            volume,
            price,
            sl: None,
            tp: None,
            commission: 0.0,
            fee: 0.0,
            swap: 0.0,
            profit: 0.0,
            reason: None,
            magic: None,
            comment: None,
        }
    }

    #[test]
    fn reversal_splits_into_two_legs() {
        let deals = vec![
            deal(1, "in", "buy", 1.0, 1.1000, 1_000),
            deal(2, "inout", "sell", 2.0, 1.1050, 2_000),
            deal(3, "out", "buy", 1.0, 1.1000, 3_000),
        ];
        let legs = build_legs(&deals);
        assert_eq!(legs.len(), 2);
        assert_eq!(legs[0].direction, "long");
        assert!(legs[0].closed());
        assert_eq!(legs[0].exit_volume(), 1.0);
        assert_eq!(legs[1].direction, "short");
        assert_eq!(legs[1].entries[0].0, 1.0);
    }

    #[test]
    fn vwap_partials() {
        let deals = vec![
            deal(1, "in", "buy", 1.0, 1.0, 1_000),
            deal(2, "in", "buy", 1.0, 3.0, 2_000),
            deal(3, "out", "sell", 2.0, 4.0, 3_000),
        ];
        let legs = build_legs(&deals);
        let fields = leg_to_trade_fields(&legs[0], None, None, None, None);
        assert_eq!(fields.entry_price, 2.0);
        assert_eq!(fields.exit_price, Some(4.0));
        assert_eq!(fields.net_pnl, 0.0);
    }
}
