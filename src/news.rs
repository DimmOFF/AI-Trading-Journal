//! Economic calendar and the prop news/weekend rules.
//!
//! The calendar comes from ForexFactory's free weekly JSON exports. Events are
//! kept in the journal after the feed moves on, so a phase's trades can still
//! be checked against the news that happened when they were opened.

use std::collections::HashMap;
use std::time::Duration as StdDuration;

use chrono::{DateTime, Datelike, Duration, Utc};
use rusqlite::{Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::instruments::news_currencies;
use crate::settings::{as_i64, get_setting};
use crate::util::{db_dt, iso_utc, now, parse_dt};

const FEEDS: [&str; 3] = ["lastweek", "thisweek", "nextweek"];
const FEED_URL: &str = "https://nfs.faireconomy.media/ff_calendar_{week}.json";
/// TradingView's public calendar has actuals and a description; the endpoint is
/// unofficial, so ForexFactory stays as a fallback for a cold start.
const TV_URL: &str = "https://economic-calendar.tradingview.com/events";
const TV_ORIGIN: &str = "https://www.tradingview.com";
const TV_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36";
const TV_COUNTRIES: &str = "US,EU,DE,FR,IT,ES,NL,BE,AT,PT,IE,GR,FI,SK,SI,LU,CY,MT,EE,LV,LT,GB,JP,CH,LI,AU,NZ,CA,CN,SE,NO,DK,PL,CZ,HU,TR,ZA,MX,SG,HK,RU,IL";
/// The endpoint caps a response at 2000 events, so a full refresh asks week by week.
const TV_CHUNK_DAYS: i64 = 7;
const FULL_PAST_DAYS: i64 = 30;
const FULL_FUTURE_DAYS: i64 = 14;
/// Actuals appear after a release, so the recent window is refreshed more often.
const RECENT_PAST_DAYS: i64 = 1;
const RECENT_FUTURE_DAYS: i64 = 1;
const FULL_HOURS: i64 = 6;
const RECENT_MINUTES: i64 = 10;
/// The free ForexFactory list changes once a week, so six hours is plenty.
const FF_HOURS: i64 = 6;
/// A failed fetch retries sooner, but not on every loop.
const RETRY_MINUTES: i64 = 15;

#[derive(Clone, Debug)]
pub struct Event {
    pub id: Option<i64>,
    pub title: String,
    pub country: String,
    pub impact: String,
    pub time: DateTime<Utc>,
    pub forecast: Option<String>,
    pub previous: Option<String>,
    pub actual: Option<String>,
    pub details: Option<String>,
}

/// A trade as the rules see it: the symbol decides which news matters.
pub struct RuleTrade {
    pub symbol: String,
    pub open: DateTime<Utc>,
    pub close: Option<DateTime<Utc>>,
}

#[derive(Deserialize)]
struct RawEvent {
    title: String,
    country: String,
    date: String,
    impact: String,
    #[serde(default)]
    forecast: Option<String>,
    #[serde(default)]
    previous: Option<String>,
}

fn text(value: Option<String>) -> Option<String> {
    value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

pub fn parse(json: &str) -> Vec<Event> {
    let Ok(rows) = serde_json::from_str::<Vec<RawEvent>>(json) else {
        return Vec::new();
    };
    rows.into_iter()
        .filter_map(|row| {
            let time = parse_dt(&row.date)?;
            let country = row.country.trim().to_uppercase();
            if country.is_empty() {
                return None;
            }
            Some(Event {
                id: None,
                title: row.title,
                country,
                impact: row.impact,
                time,
                forecast: text(row.forecast),
                previous: text(row.previous),
                actual: None,
                details: None,
            })
        })
        .collect()
}

#[derive(Deserialize)]
struct TvResponse {
    #[serde(default)]
    result: Vec<TvEvent>,
}

/// TradingView writes a print as a JSON number, but a few feeds send text
/// (`"0,3"`), so both are accepted.
#[derive(Deserialize)]
#[serde(untagged)]
enum TvNum {
    Number(f64),
    Text(String),
}

#[derive(Deserialize)]
struct TvEvent {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    country: Option<String>,
    #[serde(default)]
    date: Option<String>,
    #[serde(default)]
    importance: Option<f64>,
    #[serde(default)]
    actual: Option<TvNum>,
    #[serde(default)]
    forecast: Option<TvNum>,
    #[serde(default)]
    previous: Option<TvNum>,
    #[serde(default)]
    unit: Option<String>,
    #[serde(default)]
    comment: Option<String>,
}

/// TradingView uses ISO country codes; the journal and its prop rules use the
/// currency that the release moves. Euro-area countries all map to EUR.
fn currency_of(country: &str) -> Option<&'static str> {
    Some(match country.trim() {
        "US" => "USD",
        "EU" | "DE" | "FR" | "IT" | "ES" | "NL" | "BE" | "AT" | "PT" | "IE" | "GR" | "FI" | "SK"
        | "SI" | "LU" | "CY" | "MT" | "EE" | "LV" | "LT" => "EUR",
        "GB" => "GBP",
        "JP" => "JPY",
        "CH" | "LI" => "CHF",
        "AU" => "AUD",
        "NZ" => "NZD",
        "CA" => "CAD",
        "CN" => "CNH",
        "SE" => "SEK",
        "NO" => "NOK",
        "DK" => "DKK",
        "PL" => "PLN",
        "CZ" => "CZK",
        "HU" => "HUF",
        "TR" => "TRY",
        "ZA" => "ZAR",
        "MX" => "MXN",
        "SG" => "SGD",
        "HK" => "HKD",
        "RU" => "RUB",
        "IL" => "ILS",
        _ => return None,
    })
}

/// A raw number plus TradingView's unit, written the way the old feed wrote it:
/// `0.3%`, `150K`, `$1.2B`. A comma decimal becomes a dot to match the UI.
fn tv_value(value: Option<TvNum>, unit: Option<&str>) -> Option<String> {
    let value = match value? {
        TvNum::Number(n) => n.to_string(),
        TvNum::Text(s) => s.replace(',', "."),
    };
    let value = value.trim().to_string();
    if value.is_empty() {
        return None;
    }
    let unit = unit.unwrap_or("").trim();
    if unit.is_empty() {
        return Some(value);
    }
    let (sign, number) = match value.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", value.as_str()),
    };
    Some(if unit.ends_with('$') || matches!(unit, "€" | "£" | "¥") {
        format!("{sign}{unit}{number}")
    } else if unit.len() > 1 && unit.chars().all(|c| c.is_ascii_alphabetic()) {
        // A currency code reads better with a space: `1249 CHF`.
        format!("{sign}{number} {unit}")
    } else {
        format!("{sign}{number}{unit}")
    })
}

pub fn parse_tv(json: &str) -> Vec<Event> {
    let Ok(response) = serde_json::from_str::<TvResponse>(json) else {
        return Vec::new();
    };
    response
        .result
        .into_iter()
        .filter_map(|row| {
            let country = currency_of(row.country.as_deref()?)?;
            let time = parse_dt(row.date.as_deref()?)?;
            let title = text(row.title)?;
            let unit = row.unit.as_deref();
            Some(Event {
                id: None,
                title,
                country: country.to_string(),
                impact: match row.importance.unwrap_or(0.0) {
                    v if v >= 0.5 => "High".into(),
                    v if v >= -0.5 => "Medium".into(),
                    _ => "Low".into(),
                },
                time,
                forecast: tv_value(row.forecast, unit),
                previous: tv_value(row.previous, unit),
                actual: tv_value(row.actual, unit),
                details: text(row.comment),
            })
        })
        .collect()
}

fn text_get(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM news_state WHERE key = ?1", [key], |r| {
        r.get::<_, String>(0)
    })
    .optional()
    .ok()
    .flatten()
}

fn text_set(conn: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO news_state (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        rusqlite::params![key, value],
    )?;
    Ok(())
}

fn state_get(conn: &Connection, key: &str) -> Option<DateTime<Utc>> {
    text_get(conn, key).and_then(|value| parse_dt(&value))
}

fn state_set(conn: &Connection, key: &str, at: DateTime<Utc>) -> rusqlite::Result<()> {
    text_set(conn, key, &db_dt(&at))
}

pub fn last_updated(conn: &Connection) -> Option<DateTime<Utc>> {
    state_get(conn, "updated_at")
}

fn store(conn: &Connection, events: &[Event], fetched: DateTime<Utc>) -> rusqlite::Result<()> {
    let mut stmt = conn.prepare_cached(
        "INSERT INTO news_events (title, country, impact, time, forecast, previous, actual, details, fetched_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         ON CONFLICT (title, country, time)
         DO UPDATE SET impact = excluded.impact, forecast = excluded.forecast,
                       previous = excluded.previous,
                       actual = COALESCE(excluded.actual, news_events.actual),
                       details = COALESCE(excluded.details, news_events.details),
                       fetched_at = excluded.fetched_at",
    )?;
    let fetched = db_dt(&fetched);
    for event in events {
        stmt.execute(rusqlite::params![
            event.title,
            event.country,
            event.impact,
            db_dt(&event.time),
            event.forecast,
            event.previous,
            event.actual,
            event.details,
            fetched
        ])?;
    }
    Ok(())
}

fn fetch_ff() -> Result<Vec<Event>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(StdDuration::from_secs(10)))
        .build()
        .into();
    let mut events = Vec::new();
    let mut errors = Vec::new();
    for week in FEEDS {
        let url = FEED_URL.replace("{week}", week);
        let body = agent
            .get(&url)
            .call()
            .and_then(|mut response| response.body_mut().read_to_string())
            .map_err(|err| format!("{week}: {err}"));
        match body {
            Ok(body) => events.extend(parse(&body)),
            Err(err) => errors.push(err),
        }
    }
    if events.is_empty() {
        return Err(if errors.is_empty() {
            "the calendar feed is empty".to_string()
        } else {
            errors.join("; ")
        });
    }
    Ok(events)
}

fn fetch_tv_range(
    agent: &ureq::Agent,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Result<Vec<Event>, String> {
    let url = format!(
        "{TV_URL}?from={}&to={}&countries={TV_COUNTRIES}",
        from.format("%Y-%m-%dT%H:%M:%S.000Z"),
        to.format("%Y-%m-%dT%H:%M:%S.000Z")
    );
    let body = agent
        .get(&url)
        .header("Origin", TV_ORIGIN)
        .header("Referer", "https://www.tradingview.com/")
        .header("User-Agent", TV_AGENT)
        .call()
        .and_then(|mut response| response.body_mut().read_to_string())
        .map_err(|err| err.to_string())?;
    Ok(parse_tv(&body))
}

/// Week by week, so the endpoint's 2000-event cap never truncates the month.
fn fetch_tv(from: DateTime<Utc>, to: DateTime<Utc>) -> Result<Vec<Event>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(StdDuration::from_secs(20)))
        .build()
        .into();
    let mut events = Vec::new();
    let mut cursor = from;
    while cursor < to {
        let end = (cursor + Duration::days(TV_CHUNK_DAYS)).min(to);
        events.extend(fetch_tv_range(&agent, cursor, end)?);
        cursor = end;
    }
    if events.is_empty() {
        return Err("the TradingView calendar is empty".to_string());
    }
    Ok(events)
}

fn save_tv(conn: &Connection, events: &[Event], at: DateTime<Utc>, full: bool) -> Result<(), String> {
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    store(&tx, events, at).map_err(|e| e.to_string())?;
    state_set(&tx, "updated_at", at).map_err(|e| e.to_string())?;
    if full {
        state_set(&tx, "full_at", at).map_err(|e| e.to_string())?;
    }
    text_set(&tx, "error", "").map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())
}

/// Which calendar the user picked: `forexfactory` (the default, a short weekly
/// list without actuals) or `tradingview` (a month of events with actuals).
fn source(conn: &Connection) -> &'static str {
    match get_setting(conn, "news_source").as_str() {
        Some("tradingview") => "tradingview",
        _ => "forexfactory",
    }
}

fn refresh_ff(conn: &Connection, at: DateTime<Utc>, force: bool) -> Result<bool, String> {
    let due = force || last_updated(conn).map_or(true, |t| at - t >= Duration::hours(FF_HOURS));
    if !due {
        return Ok(false);
    }
    let failed = text_get(conn, "error").is_some_and(|err| !err.is_empty());
    if !force
        && failed
        && state_get(conn, "attempted_at").is_some_and(|t| at - t < Duration::minutes(RETRY_MINUTES))
    {
        return Ok(false);
    }
    state_set(conn, "attempted_at", at).map_err(|e| e.to_string())?;
    match fetch_ff() {
        Ok(events) => {
            store(conn, &events, at).map_err(|e| e.to_string())?;
            state_set(conn, "updated_at", at).map_err(|e| e.to_string())?;
            text_set(conn, "error", "").map_err(|e| e.to_string())?;
            Ok(true)
        }
        Err(err) => {
            text_set(conn, "error", &err).ok();
            Err(err)
        }
    }
}

/// The recent window updates actuals every ten minutes, the full month every
/// six hours.
fn refresh_tv(conn: &Connection, at: DateTime<Utc>, force: bool) -> Result<bool, String> {
    let full_due =
        force || state_get(conn, "full_at").map_or(true, |t| at - t >= Duration::hours(FULL_HOURS));
    let recent_due = last_updated(conn).map_or(true, |t| at - t >= Duration::minutes(RECENT_MINUTES));
    if !full_due && !recent_due {
        return Ok(false);
    }
    let failed = text_get(conn, "error").is_some_and(|err| !err.is_empty());
    if !force
        && failed
        && state_get(conn, "attempted_at").is_some_and(|t| at - t < Duration::minutes(RETRY_MINUTES))
    {
        return Ok(false);
    }
    state_set(conn, "attempted_at", at).map_err(|e| e.to_string())?;

    let full_start = at - Duration::days(FULL_PAST_DAYS);
    let full_end = at + Duration::days(FULL_FUTURE_DAYS);
    let fetched = if full_due {
        fetch_tv(full_start, full_end)
    } else {
        fetch_tv(
            at - Duration::days(RECENT_PAST_DAYS),
            at + Duration::days(RECENT_FUTURE_DAYS),
        )
    };
    match fetched {
        Ok(events) => {
            save_tv(conn, &events, at, full_due)?;
            Ok(true)
        }
        Err(err) => {
            // Cached rows of the same source are better than mixing titles.
            text_set(conn, "error", &format!("TradingView: {err}")).ok();
            Err(err)
        }
    }
}

/// Refresh the calendar from the source the user picked. Switching the source
/// wipes the stored rows first, so two feeds never sit side by side under
/// different titles. Returns `true` when the network was used.
pub fn refresh(conn: &Connection, force: bool) -> Result<bool, String> {
    let at = now();
    let want = source(conn);
    let switched = text_get(conn, "source").as_deref() != Some(want);
    if switched {
        conn.execute("DELETE FROM news_events", []).map_err(|e| e.to_string())?;
        text_set(conn, "source", want).map_err(|e| e.to_string())?;
        text_set(conn, "full_at", "").ok();
        text_set(conn, "error", "").ok();
    }
    let force = force || switched;
    if want == "tradingview" {
        refresh_tv(conn, at, force)
    } else {
        refresh_ff(conn, at, force)
    }
}

/// Refresh in the background so the prop rules see the calendar without
/// waiting for the dashboard to ask for it.
pub fn spawn_refresher(cfg: &crate::config::Config) {
    let cfg = cfg.clone();
    std::thread::spawn(move || loop {
        match crate::db::open(&cfg) {
            Ok(conn) => {
                if let Err(err) = refresh(&conn, false) {
                    tracing::warn!("economic calendar refresh failed: {err}");
                }
            }
            Err(err) => tracing::warn!("economic calendar: {err:#}"),
        }
        std::thread::sleep(StdDuration::from_secs(60));
    });
}

fn high_impact_between(
    conn: &Connection,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Vec<(String, DateTime<Utc>)> {
    let Ok(mut stmt) = conn.prepare(
        "SELECT country, time FROM news_events
         WHERE impact = 'High' AND time >= ?1 AND time <= ?2",
    ) else {
        return Vec::new();
    };
    let Ok(rows) = stmt.query_map(rusqlite::params![db_dt(&from), db_dt(&to)], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    }) else {
        return Vec::new();
    };
    rows.flatten()
        .filter_map(|(country, time)| Some((country, parse_dt(&time)?)))
        .collect()
}

fn symbol_currencies(conn: &Connection, account_id: i64, symbol: &str) -> Vec<String> {
    let row = conn
        .query_row(
            "SELECT base_ccy, profit_ccy FROM symbols
             WHERE account_id = ?1 AND symbol = ?2 LIMIT 1",
            rusqlite::params![account_id, symbol],
            |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?,
                    r.get::<_, Option<String>>(1)?,
                ))
            },
        )
        .optional()
        .ok()
        .flatten()
        .unwrap_or((None, None));
    news_currencies(symbol, row.0.as_deref(), row.1.as_deref())
}

/// Trades opened within `minutes` of a high-impact event in one of the
/// instrument's currencies. Closing is not counted: the rule is about entries.
/// `None` means the cache has no event in range, so nothing could be checked.
///
/// shortcut: the free feed only serves the current week, so older trades are checked only with events the app stored while running; backfill from another calendar if that matters.
pub fn news_violations(
    conn: &Connection,
    account_id: i64,
    trades: &[RuleTrade],
    minutes: i64,
) -> Option<i64> {
    let (Some(first), Some(last)) = (
        trades.iter().map(|t| t.open).min(),
        trades.iter().map(|t| t.open).max(),
    ) else {
        return None;
    };
    let events = high_impact_between(
        conn,
        first - Duration::minutes(minutes),
        last + Duration::minutes(minutes),
    );
    if events.is_empty() {
        return None;
    }
    let mut currencies: HashMap<&str, Vec<String>> = HashMap::new();
    Some(
        trades
            .iter()
            .filter(|trade| {
                let codes = currencies
                    .entry(trade.symbol.as_str())
                    .or_insert_with(|| symbol_currencies(conn, account_id, &trade.symbol));
                events.iter().any(|(country, time)| {
                    codes.contains(country)
                        && (*time - trade.open).num_seconds().abs() <= minutes * 60
                })
            })
            .count() as i64,
    )
}

/// A position held across a Saturday was open over the weekend.
pub fn spans_weekend(open: DateTime<Utc>, close: DateTime<Utc>) -> bool {
    let to_saturday = (5 - open.weekday().num_days_from_monday() as i64).rem_euclid(7);
    let saturday = (open + Duration::days(to_saturday))
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc();
    saturday <= close
}

pub fn weekend_violations(trades: &[RuleTrade], at: DateTime<Utc>) -> i64 {
    trades
        .iter()
        .filter(|trade| spans_weekend(trade.open, trade.close.unwrap_or(at)))
        .count() as i64
}

fn events_between(conn: &Connection, from: DateTime<Utc>, to: DateTime<Utc>) -> Vec<Event> {
    let Ok(mut stmt) = conn.prepare(
        "SELECT id, title, country, impact, time, forecast, previous, actual, details FROM news_events
         WHERE time >= ?1 AND time <= ?2
         ORDER BY time LIMIT 4000",
    ) else {
        return Vec::new();
    };
    let Ok(rows) = stmt.query_map(rusqlite::params![db_dt(&from), db_dt(&to)], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, Option<String>>(5)?,
            r.get::<_, Option<String>>(6)?,
            r.get::<_, Option<String>>(7)?,
            r.get::<_, Option<String>>(8)?,
        ))
    }) else {
        return Vec::new();
    };
    rows.flatten()
        .filter_map(|(id, title, country, impact, time, forecast, previous, actual, details)| {
            Some(Event {
                id: Some(id),
                title,
                country,
                impact,
                time: parse_dt(&time)?,
                forecast,
                previous,
                actual,
                details,
            })
        })
        .collect()
}

/// The calendar page: everything cached around today, all impacts.
pub fn feed(conn: &Connection) -> Value {
    let at = now();
    let error = text_get(conn, "error").filter(|err| !err.is_empty());
    let events: Vec<Value> = events_between(conn, at - Duration::days(30), at + Duration::days(14))
        .into_iter()
        .map(|event| {
            json!({
                "id": event.id,
                "title": event.title,
                "country": event.country,
                "impact": event.impact,
                "time": iso_utc(event.time),
                "forecast": event.forecast,
                "previous": event.previous,
                "actual": event.actual,
                "details": event.details,
            })
        })
        .collect();
    json!({
        "updated_at": last_updated(conn).map(iso_utc),
        "events": events,
        "error": error,
    })
}

/// High-impact events that start within the lead time and were not announced.
fn due_notifications(conn: &Connection, at: DateTime<Utc>, minutes: i64) -> Vec<Event> {
    let Ok(mut stmt) = conn.prepare(
        "SELECT id, title, country, impact, time, forecast, previous FROM news_events
         WHERE impact = 'High' AND notified_at IS NULL AND time > ?1 AND time <= ?2
         ORDER BY time LIMIT 10",
    ) else {
        return Vec::new();
    };
    let Ok(rows) = stmt.query_map(
        rusqlite::params![db_dt(&at), db_dt(&(at + Duration::minutes(minutes)))],
        |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, Option<String>>(6)?,
            ))
        },
    ) else {
        return Vec::new();
    };
    rows.flatten()
        .filter_map(|(id, title, country, impact, time, forecast, previous)| {
            Some(Event {
                id: Some(id),
                title,
                country,
                impact,
                time: parse_dt(&time)?,
                forecast,
                previous,
                actual: None,
                details: None,
            })
        })
        .collect()
}

fn mark_notified(conn: &Connection, id: i64, at: DateTime<Utc>) {
    let _ = conn.execute(
        "UPDATE news_events SET notified_at = ?1 WHERE id = ?2",
        rusqlite::params![db_dt(&at), id],
    );
}

/// What the tray icon shows while an event is near: the impact decides the
/// colour, the tooltip says what is coming or just happened.
pub struct Badge {
    pub impact: String,
    pub tooltip: String,
}

fn impact_rank(impact: &str) -> u8 {
    match impact {
        "High" => 2,
        "Medium" => 1,
        _ => 0,
    }
}

fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn badge_tooltip(event: &Event, at: DateTime<Utc>) -> String {
    let mut stats = vec![event.impact.clone()];
    if let Some(actual) = &event.actual {
        stats.push(format!("Actual {}", clip(actual, 12)));
    }
    if let Some(forecast) = &event.forecast {
        stats.push(format!("Forecast {}", clip(forecast, 12)));
    }
    if let Some(previous) = &event.previous {
        stats.push(format!("Previous {}", clip(previous, 12)));
    }
    let seconds = (event.time - at).num_seconds();
    let minutes = (seconds.abs() as f64 / 60.0).round() as i64;
    let when = if minutes == 0 {
        "Now".to_string()
    } else if seconds > 0 {
        format!("In {minutes} min")
    } else {
        format!("{minutes} min ago")
    };
    // Windows tray tooltips hold 127 characters, so the title and the prints
    // are clipped before the line with the time.
    format!(
        "{} {}\n{}\n{}",
        event.country,
        clip(&event.title, 40),
        stats.join(" · "),
        when
    )
}

/// The tray badge for `news_tray_minutes` either side of `at`, if any event is
/// in that window. The most severe event wins; ties go to the nearest one.
pub fn tray_badge(conn: &Connection, at: DateTime<Utc>) -> Option<Badge> {
    let minutes = as_i64(&get_setting(conn, "news_tray_minutes"));
    if minutes <= 0 {
        return None;
    }
    let event = events_between(
        conn,
        at - Duration::minutes(minutes),
        at + Duration::minutes(minutes),
    )
    .into_iter()
    .max_by(|a, b| {
        impact_rank(&a.impact).cmp(&impact_rank(&b.impact)).then_with(|| {
            let a = (a.time - at).num_seconds().abs();
            let b = (b.time - at).num_seconds().abs();
            b.cmp(&a)
        })
    })?;
    Some(Badge {
        impact: event.impact.clone(),
        tooltip: badge_tooltip(&event, at),
    })
}

/// Announce high-impact events `news_notify_minutes` ahead. Returns how many
/// were announced.
pub fn notify_due(conn: &Connection) -> usize {
    let minutes = as_i64(&get_setting(conn, "news_notify_minutes"));
    if minutes <= 0 {
        return 0;
    }
    let at = now();
    let due = due_notifications(conn, at, minutes);
    for event in &due {
        let lead = (event.time - at).num_minutes().max(0);
        let summary = format!("{} {} in {lead} min", event.country, event.title);
        let body = format!(
            "High-impact news at {} UTC. Avoid new {} trades around it.",
            event.time.format("%H:%M"),
            event.country
        );
        if let Err(err) = notify_rust::Notification::new()
            .summary(&summary)
            .body(&body)
            .show()
        {
            tracing::warn!("desktop notification failed: {err}");
        } else {
            tracing::info!("news alert: {summary}");
        }
        if let Some(id) = event.id {
            mark_notified(conn, id, at);
        }
    }
    due.len()
}

/// Watch the calendar and fire desktop alerts, so a trade does not run into
/// the news by accident.
pub fn spawn_notifier(cfg: &crate::config::Config) {
    let cfg = cfg.clone();
    std::thread::spawn(move || loop {
        match crate::db::open(&cfg) {
            Ok(conn) => {
                notify_due(&conn);
            }
            Err(err) => tracing::warn!("news notifications: {err:#}"),
        }
        std::thread::sleep(StdDuration::from_secs(30));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn utc(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, m, d, h, min, 0).unwrap()
    }

    #[test]
    fn parses_the_feed_and_skips_broken_rows() {
        let json = r#"[
            {"title":"Core PCE Price Index m\/m","country":"usd","date":"2026-11-25T08:30:00-05:00","impact":"High","forecast":"0.3%","previous":"0.2%"},
            {"title":"Bank Holiday","country":"JPY","date":"not a date","impact":"Holiday"},
            {"title":"","country":"","date":"2026-11-26T10:00:00-05:00","impact":"Low"}
        ]"#;
        let events = parse(json);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].country, "USD");
        assert_eq!(events[0].impact, "High");
        assert_eq!(events[0].time, utc(2026, 11, 25, 13, 30));
        assert_eq!(events[0].forecast.as_deref(), Some("0.3%"));
        assert_eq!(events[0].previous.as_deref(), Some("0.2%"));
        // The free ForexFactory JSON has neither actuals nor descriptions.
        assert_eq!(events[0].actual, None);
        assert_eq!(events[0].details, None);
        assert!(parse("nope").is_empty());
    }

    #[test]
    fn parses_the_tradingview_calendar() {
        // The live endpoint sends the prints as JSON numbers; a text value with
        // a comma decimal must still work.
        let json = r#"{"status":"ok","result":[
            {"title":"Core PCE Price Index MoM","country":"US","date":"2026-11-25T13:30:00.000Z","importance":1,
             "actual":0.3,"forecast":0.3,"previous":0.6,"unit":"%","comment":"The Fed's preferred gauge."},
            {"title":"GfK Consumer Confidence","country":"DE","date":"2026-11-26T07:00:00.000Z","importance":1,
             "actual":-30.2,"forecast":-29.9,"previous":-30.9,"unit":null,"comment":null},
            {"title":"Current Account","country":"CA","date":"2026-11-26T13:30:00.000Z","importance":0,
             "actual":null,"forecast":null,"previous":"8,84","unit":"C$"},
            {"title":"GDP Growth Rate QoQ","country":"CN","date":"2026-11-27T02:00:00.000Z","importance":-1,
             "actual":4.8,"forecast":5,"previous":5.2,"unit":"%"},
            {"title":"Retail Sales MoM","country":"GB","date":"2026-11-27T07:00:00.000Z","importance":0},
            {"title":"Money Supply M3","country":"CH","date":"2026-11-26T09:00:00.000Z","importance":0,
             "actual":1249,"previous":1238,"unit":"CHF"},
            {"title":"Unknown place","country":"XX","date":"2026-11-27T07:00:00.000Z","importance":1}
        ]}"#;
        let events = parse_tv(json);
        assert_eq!(events.len(), 6, "the unknown country is dropped");
        let pce = &events[0];
        assert_eq!(pce.country, "USD");
        assert_eq!(pce.impact, "High");
        assert_eq!(pce.time, utc(2026, 11, 25, 13, 30));
        assert_eq!(pce.actual.as_deref(), Some("0.3%"));
        assert_eq!(pce.forecast.as_deref(), Some("0.3%"));
        assert_eq!(pce.previous.as_deref(), Some("0.6%"));
        assert_eq!(pce.details.as_deref(), Some("The Fed's preferred gauge."));

        // Euro-area countries become EUR, the comma decimal keeps its sign.
        assert_eq!(events[1].country, "EUR");
        assert_eq!(events[1].actual.as_deref(), Some("-30.2"));
        assert_eq!(events[1].details, None);

        // A currency unit goes in front, a blank actual stays empty.
        assert_eq!(events[2].country, "CAD");
        assert_eq!(events[2].previous.as_deref(), Some("C$8.84"));
        assert_eq!(events[2].actual, None);
        assert_eq!(events[2].impact, "Medium");

        assert_eq!(events[3].country, "CNH");
        assert_eq!(events[3].impact, "Low");
        assert_eq!(events[4].country, "GBP");
        assert_eq!(events[4].forecast, None);
        assert_eq!(events[5].actual.as_deref(), Some("1249 CHF"));
        assert!(parse_tv("nope").is_empty());
    }

    #[test]
    fn weekend_is_the_saturday_in_between() {
        // Friday 22:00 -> Sunday 22:00 spans Saturday.
        assert!(spans_weekend(
            utc(2026, 11, 27, 22, 0),
            utc(2026, 11, 29, 22, 0)
        ));
        // Wednesday -> Friday close stays inside the week.
        assert!(!spans_weekend(
            utc(2026, 11, 25, 10, 0),
            utc(2026, 11, 27, 21, 0)
        ));
        // Opened on Sunday after the weekend.
        assert!(!spans_weekend(
            utc(2026, 11, 29, 23, 0),
            utc(2026, 11, 30, 12, 0)
        ));
        // Still open on Saturday.
        assert!(spans_weekend(
            utc(2026, 11, 27, 22, 0),
            utc(2026, 11, 28, 0, 5)
        ));
    }

    fn conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("schema.sql")).unwrap();
        conn
    }

    #[test]
    fn the_calendar_source_defaults_to_forexfactory() {
        let conn = conn();
        assert_eq!(source(&conn), "forexfactory");
        let mut changes = serde_json::Map::new();
        changes.insert("news_source".into(), serde_json::json!("tradingview"));
        crate::settings::update_settings(&conn, &changes).unwrap();
        assert_eq!(source(&conn), "tradingview");
        changes.insert("news_source".into(), serde_json::json!("something-else"));
        crate::settings::update_settings(&conn, &changes).unwrap();
        assert_eq!(source(&conn), "forexfactory", "an unknown value falls back");
    }

    fn insert_event(conn: &Connection, country: &str, impact: &str, time: DateTime<Utc>) {
        conn.execute(
            "INSERT INTO news_events (title, country, impact, time, fetched_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params!["CPI", country, impact, db_dt(&time), db_dt(&time)],
        )
        .unwrap();
    }

    fn trade(symbol: &str, open: DateTime<Utc>) -> RuleTrade {
        RuleTrade {
            symbol: symbol.into(),
            open,
            close: Some(open + Duration::hours(1)),
        }
    }

    #[test]
    fn news_counts_only_high_impact_events_near_the_entry() {
        let conn = conn();
        let at = utc(2026, 11, 25, 13, 30);
        insert_event(&conn, "USD", "High", at);
        insert_event(&conn, "USD", "Medium", at + Duration::minutes(1));
        let trades = vec![
            trade("EURUSD", at - Duration::minutes(10)),
            trade("EURUSD", at + Duration::minutes(40)),
            trade("EURJPY", at - Duration::minutes(5)),
            trade("XAUUSD", at),
        ];
        assert_eq!(news_violations(&conn, 1, &trades, 30), Some(2));
        assert_eq!(news_violations(&conn, 1, &trades, 0), Some(1));
        assert_eq!(news_violations(&conn, 1, &[], 30), None);
        // No high-impact event in range: nothing can be checked.
        let quiet = vec![trade("EURUSD", at + Duration::days(10))];
        assert_eq!(news_violations(&conn, 1, &quiet, 30), None);
    }

    #[test]
    fn notifications_fire_once_for_high_impact_events() {
        let conn = conn();
        let at = utc(2026, 11, 25, 12, 0);
        insert_event(&conn, "USD", "High", at + Duration::minutes(10));
        insert_event(&conn, "USD", "Medium", at + Duration::minutes(5));
        insert_event(&conn, "EUR", "High", at + Duration::minutes(120));
        let due = due_notifications(&conn, at, 30);
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].country, "USD");
        mark_notified(&conn, due[0].id.unwrap(), at);
        assert!(due_notifications(&conn, at, 30).is_empty());
    }

    #[test]
    fn the_tray_badge_shows_the_most_severe_event_near_now() {
        let conn = conn();
        let at = utc(2026, 11, 25, 12, 0);
        conn.execute(
            "INSERT INTO settings (key, value) VALUES ('news_tray_minutes', '30')",
            [],
        )
        .unwrap();
        insert_event(&conn, "EUR", "Low", at + Duration::minutes(2));
        insert_event(&conn, "USD", "Medium", at + Duration::minutes(5));
        insert_event(&conn, "USD", "High", at + Duration::minutes(20));
        insert_event(&conn, "JPY", "High", at + Duration::minutes(31));
        let long_title = "A very long release name that would not fit a Windows tray tooltip at all";
        conn.execute(
            "UPDATE news_events SET title = ?1, forecast = '0.3%', previous = '0.2%' WHERE impact = 'High' AND time = ?2",
            rusqlite::params![long_title, db_dt(&(at + Duration::minutes(20)))],
        )
        .unwrap();

        // High impact wins over a nearer Medium and Low event.
        let badge = tray_badge(&conn, at).unwrap();
        assert_eq!(badge.impact, "High");
        assert!(badge.tooltip.contains("Forecast 0.3%"), "{}", badge.tooltip);
        assert!(badge.tooltip.contains("Previous 0.2%"), "{}", badge.tooltip);
        assert!(badge.tooltip.contains("In 20 min"), "{}", badge.tooltip);
        assert!(badge.tooltip.chars().count() <= 127, "{}", badge.tooltip);

        // Five minutes after the release the badge counts the time since it.
        let badge = tray_badge(&conn, at + Duration::minutes(25)).unwrap();
        assert!(badge.tooltip.contains("5 min ago"), "{}", badge.tooltip);

        // Outside the window there is nothing to show; 0 turns the badge off.
        assert!(tray_badge(&conn, at + Duration::minutes(62)).is_none());
        conn.execute("UPDATE settings SET value = '0' WHERE key = 'news_tray_minutes'", [])
            .unwrap();
        assert!(tray_badge(&conn, at).is_none());
    }

    #[test]
    fn the_weekend_rule_counts_positions_held_over_saturday() {
        let at = utc(2026, 11, 30, 12, 0);
        let trades = vec![
            RuleTrade {
                symbol: "EURUSD".into(),
                open: utc(2026, 11, 27, 20, 0),
                close: None,
            },
            RuleTrade {
                symbol: "EURUSD".into(),
                open: utc(2026, 11, 25, 9, 0),
                close: Some(utc(2026, 11, 26, 9, 0)),
            },
        ];
        assert_eq!(weekend_violations(&trades, at), 1);
    }
}
