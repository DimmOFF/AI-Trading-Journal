//! User-editable settings stored in the `settings` table, with defaults.

use chrono::{DateTime, Offset, TimeZone, Timelike, Utc};
use chrono_tz::Tz;
use rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Map, Value};

/// Each session is the market's real trading hours in its own IANA zone, so every
/// market follows its own daylight saving. Overlaps are real: the session that
/// opened last owns the shared hours, which is how New York takes the London close.
pub fn default_sessions() -> Value {
    json!([
        {"name": "Asia", "start": 8, "end": 18, "timezone": "Asia/Tokyo"},
        {"name": "Frankfurt", "start": 8, "end": 17, "timezone": "Europe/Berlin"},
        {"name": "London", "start": 8, "end": 17, "timezone": "Europe/London"},
        {"name": "New York", "start": 8, "end": 17, "timezone": "America/New_York"},
    ])
}

/// Older journals stored sessions without a zone. Map the known names to the
/// market they describe; anything unknown stays UTC.
fn default_zone(name: &str) -> Tz {
    match name {
        "Asia" => chrono_tz::Asia::Tokyo,
        "Frankfurt" => chrono_tz::Europe::Berlin,
        "London" | "Overlap" => chrono_tz::Europe::London,
        "New York" => chrono_tz::America::New_York,
        _ => chrono_tz::UTC,
    }
}

fn zone_of(session: &Value) -> Tz {
    session["timezone"]
        .as_str()
        .and_then(|zone| zone.parse::<Tz>().ok())
        .unwrap_or_else(|| default_zone(session["name"].as_str().unwrap_or("")))
}

fn local_timezone() -> String {
    iana_time_zone::get_timezone().unwrap_or_else(|_| "UTC".into())
}

pub fn defaults() -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("display_timezone".into(), json!(local_timezone()));
    m.insert("sessions".into(), default_sessions());
    m.insert("revenge_minutes".into(), json!(30));
    m.insert("max_trades_per_day".into(), json!(6));
    m.insert("max_daily_loss_pct".into(), json!(0));
    m.insert("weekly_goal_pct".into(), json!(0));
    m.insert("weekly_trade_goal".into(), json!(0));
    m.insert("weekly_min_avg_r".into(), json!(0));
    m.insert("early_exit_capture".into(), json!(0.4));
    m.insert("trading_rules".into(), json!(""));
    m.insert("playbook".into(), json!([]));
    m.insert("broker_time_mode".into(), json!("auto"));
    // ea | bridge | both
    m.insert("mt5_source".into(), json!("ea"));
    // The EA's chart inputs: which timeframes and how many bars around each trade.
    m.insert("mt5_timeframes".into(), json!(["M1", "M5", "M15", "H1"]));
    m.insert("mt5_candles_before".into(), json!(60));
    m.insert("mt5_candles_after".into(), json!(30));
    // How far back the bridge rebuilds charts and MFE/MAE; 0 = all history.
    m.insert("mt5_sync_days".into(), json!(30));
    m.insert("fx_rates".into(), json!({}));
    m.insert("news_notify_minutes".into(), json!(0));
    m.insert("news_tray_minutes".into(), json!(30));
    m.insert("news_source".into(), json!("forexfactory"));
    m
}

pub fn get_setting(conn: &Connection, key: &str) -> Value {
    let stored: Option<String> = conn
        .query_row("SELECT CAST(value AS TEXT) FROM settings WHERE key = ?1", [key], |r| r.get(0))
        .optional()
        .ok()
        .flatten();
    match stored {
        Some(text) => serde_json::from_str(&text).unwrap_or(Value::Null),
        None => defaults().get(key).cloned().unwrap_or(Value::Null),
    }
}

pub fn get_all_settings(conn: &Connection) -> Value {
    let mut values = defaults();
    if let Ok(mut stmt) = conn.prepare("SELECT key, CAST(value AS TEXT) FROM settings") {
        if let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
            for row in rows.flatten() {
                if let Ok(value) = serde_json::from_str::<Value>(&row.1) {
                    values.insert(row.0, value);
                }
            }
        }
    }
    Value::Object(values)
}

/// Apply a PATCH body. Unknown keys are rejected like the Python service does.
pub fn update_settings(conn: &Connection, changes: &Map<String, Value>) -> Result<Value, String> {
    let known = defaults();
    for (key, value) in changes {
        if !known.contains_key(key) {
            return Err(format!("Unknown setting: {key}"));
        }
        if key == "sessions" {
            validate_sessions(value)?;
        }
        conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            rusqlite::params![key, value.to_string()],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(get_all_settings(conn))
}

pub fn as_i64(value: &Value) -> i64 {
    value
        .as_i64()
        .or_else(|| value.as_f64().map(|f| f as i64))
        .unwrap_or(0)
}

pub fn as_f64(value: &Value) -> f64 {
    value.as_f64().or_else(|| value.as_i64().map(|i| i as f64)).unwrap_or(0.0)
}

/// When this session last opened at or before `t`, if `t` falls inside it. A
/// session that wraps past midnight counts yesterday's open.
fn start_before(session: &Value, t: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let zone = zone_of(session);
    let start = as_i64(&session["start"]).rem_euclid(24) as u32;
    let end = as_i64(&session["end"]).rem_euclid(24) as u32;
    let local = t.with_timezone(&zone);
    let h = local.hour();
    let inside = if start < end { h >= start && h < end } else { h >= start || h < end };
    if !inside {
        return None;
    }
    let mut day = local.date_naive();
    for _ in 0..2 {
        let naive = day.and_hms_opt(start, 0, 0)?;
        // A DST edge can make the wall-clock start ambiguous or missing.
        let opened = zone
            .from_local_datetime(&naive)
            .earliest()
            .or_else(|| zone.from_local_datetime(&naive).latest())?;
        if opened <= t {
            return Some(opened.with_timezone(&Utc));
        }
        day = day.pred_opt()?;
    }
    None
}

/// Sessions are local hours in each session's own zone. The session that opened
/// most recently owns the hour, so a market that just opened takes over from one
/// that has been running, wherever the rows sit in the list.
pub fn session_for_time(open_time: &DateTime<Utc>, sessions: &Value) -> Option<String> {
    let mut best: Option<(DateTime<Utc>, &str)> = None;
    for s in sessions.as_array().into_iter().flatten() {
        let Some(opened) = start_before(s, *open_time) else { continue };
        let Some(name) = s["name"].as_str() else { continue };
        if best.map_or(true, |(b, _)| opened > b) {
            best = Some((opened, name));
        }
    }
    best.map(|(_, name)| name.to_string())
}

pub fn validate_sessions(value: &Value) -> Result<(), String> {
    let items = value.as_array().ok_or("Sessions must be a list")?;
    for s in items {
        let name = s["name"].as_str().unwrap_or("").trim();
        if name.is_empty() {
            return Err("Each session needs a label".into());
        }
        for field in ["start", "end"] {
            let hour = s[field]
                .as_i64()
                .ok_or_else(|| format!("Session {name}: {field} must be an hour"))?;
            if !(0..=24).contains(&hour) {
                return Err(format!("Session {name}: hours must be between 0 and 24"));
            }
        }
        let zone = s["timezone"].as_str().unwrap_or("").trim();
        if zone.is_empty() {
            return Err(format!("Session {name}: timezone is required"));
        }
        if zone.parse::<Tz>().is_err() {
            return Err(format!("Session {name}: unknown timezone {zone}"));
        }
    }
    Ok(())
}

/// The four built-in sessions before zones existed, in their original order.
const OLD_DEFAULTS: [(&str, i64, i64); 4] =
    [("Asia", 21, 7), ("London", 7, 12), ("Overlap", 12, 16), ("New York", 16, 21)];

fn is_old_default(items: &[Value]) -> bool {
    items.len() == OLD_DEFAULTS.len()
        && items.iter().zip(OLD_DEFAULTS).all(|(s, (name, start, end))| {
            s.get("timezone").is_none()
                && s["name"].as_str() == Some(name)
                && as_i64(&s["start"]) == start
                && as_i64(&s["end"]) == end
        })
}

/// The 1.61 defaults, kept so an untouched set upgrades to the real market hours.
const PREVIOUS_DEFAULTS: [(&str, i64, i64, &str); 5] = [
    ("Asia", 8, 15, "Asia/Tokyo"),
    ("Frankfurt", 8, 9, "Europe/Berlin"),
    ("London", 8, 13, "Europe/London"),
    ("Overlap", 13, 16, "Europe/London"),
    ("New York", 12, 17, "America/New_York"),
];

fn is_previous_default(items: &[Value]) -> bool {
    items.len() == PREVIOUS_DEFAULTS.len()
        && items.iter().zip(PREVIOUS_DEFAULTS).all(|(s, (name, start, end, zone))| {
            s["name"].as_str() == Some(name)
                && as_i64(&s["start"]) == start
                && as_i64(&s["end"]) == end
                && s["timezone"].as_str() == Some(zone)
        })
}

/// Convert a journal written before sessions had zones. An untouched default
/// set moves to the new market-local defaults; a custom set keeps its hours,
/// shifted from UTC into the zone its name describes.
pub fn migrate_legacy_sessions(conn: &Connection) -> Result<(), rusqlite::Error> {
    migrate_legacy_sessions_at(conn, Utc::now())
}

fn migrate_legacy_sessions_at(conn: &Connection, now: DateTime<Utc>) -> Result<(), rusqlite::Error> {
    let stored: Option<String> = conn
        .query_row("SELECT CAST(value AS TEXT) FROM settings WHERE key = 'sessions'", [], |r| r.get(0))
        .optional()?;
    let Some(text) = stored else { return Ok(()) };
    let Ok(mut value) = serde_json::from_str::<Value>(&text) else { return Ok(()) };
    if value
        .as_array()
        .is_some_and(|items| is_old_default(items) || is_previous_default(items))
    {
        return conn.execute(
            "UPDATE settings SET value = ?1 WHERE key = 'sessions'",
            rusqlite::params![default_sessions().to_string()],
        ).map(|_| ());
    }
    let Some(items) = value.as_array_mut() else { return Ok(()) };
    let mut changed = false;
    for s in items.iter_mut() {
        if s.get("timezone").is_some() {
            continue;
        }
        let zone = default_zone(s["name"].as_str().unwrap_or(""));
        let offset = now.with_timezone(&zone).offset().fix().local_minus_utc() / 3600;
        let shift = |h: i64| (h + offset as i64).rem_euclid(24);
        s["start"] = json!(shift(as_i64(&s["start"])));
        s["end"] = json!(shift(as_i64(&s["end"])));
        s["timezone"] = json!(zone.name());
        changed = true;
    }
    if changed {
        conn.execute(
            "UPDATE settings SET value = ?1 WHERE key = 'sessions'",
            rusqlite::params![value.to_string()],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn numeric_settings_survive_the_json_column() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("schema.sql")).unwrap();
        let mut changes = Map::new();
        changes.insert("max_daily_loss_pct".into(), json!(2.5));
        changes.insert("max_trades_per_day".into(), json!(3));
        changes.insert("news_notify_minutes".into(), json!(15));
        update_settings(&conn, &changes).unwrap();
        let all = get_all_settings(&conn);
        assert_eq!(all["max_daily_loss_pct"], 2.5);
        assert_eq!(all["max_trades_per_day"], 3);
        // A single numeric setting comes back from the integer column too.
        assert_eq!(get_setting(&conn, "news_notify_minutes"), json!(15));
    }

    fn at(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, m, d, h, min, 0).unwrap()
    }

    #[test]
    fn sessions_follow_each_market_dst() {
        let sessions = default_sessions();
        // Frankfurt opens at 08:00 Berlin: 07:30 UTC in winter, 06:30 in summer,
        // and takes Asia's last hours.
        assert_eq!(session_for_time(&at(2026, 1, 15, 7, 30), &sessions).as_deref(), Some("Frankfurt"));
        assert_eq!(session_for_time(&at(2026, 7, 15, 6, 30), &sessions).as_deref(), Some("Frankfurt"));
        // London opens at 08:00 local: 08:30 UTC in winter, 07:30 in summer,
        // and takes over from Frankfurt.
        assert_eq!(session_for_time(&at(2026, 1, 15, 8, 30), &sessions).as_deref(), Some("London"));
        assert_eq!(session_for_time(&at(2026, 7, 15, 7, 30), &sessions).as_deref(), Some("London"));
        // Tokyo never shifts: 12:00 JST is the same UTC hour all year.
        assert_eq!(session_for_time(&at(2026, 1, 15, 3, 0), &sessions).as_deref(), Some("Asia"));
        assert_eq!(session_for_time(&at(2026, 7, 15, 3, 0), &sessions).as_deref(), Some("Asia"));
        // New York opens at 08:00 local, before London closes.
        assert_eq!(session_for_time(&at(2026, 1, 15, 12, 30), &sessions).as_deref(), Some("London"));
        assert_eq!(session_for_time(&at(2026, 1, 15, 13, 30), &sessions).as_deref(), Some("New York"));
        assert_eq!(session_for_time(&at(2026, 7, 15, 12, 30), &sessions).as_deref(), Some("New York"));
        // Between the New York close and the Tokyo open nothing is open.
        assert_eq!(session_for_time(&at(2026, 1, 15, 22, 30), &sessions), None);
    }

    #[test]
    fn overlapping_hours_go_to_the_session_that_opened_last() {
        let sessions = default_sessions();
        let reversed: Value =
            json!(sessions.as_array().unwrap().iter().rev().cloned().collect::<Vec<_>>());
        for (h, m) in [(8, 30), (13, 30)] {
            let t = at(2026, 1, 15, h, m);
            assert_eq!(session_for_time(&t, &sessions), session_for_time(&t, &reversed));
        }
    }

    #[test]
    fn new_sessions_need_a_label_and_a_zone() {
        assert!(validate_sessions(&json!([{"name": "X", "start": 8, "end": 9, "timezone": "Europe/London"}])).is_ok());
        assert!(validate_sessions(&json!([{"name": "", "start": 8, "end": 9, "timezone": "Europe/London"}])).is_err());
        assert!(validate_sessions(&json!([{"name": "X", "start": 8, "end": 9}])).is_err());
        assert!(validate_sessions(&json!([{"name": "X", "start": 8, "end": 9, "timezone": "Mars/Base"}])).is_err());
        assert!(validate_sessions(&json!([{"name": "X", "start": 25, "end": 9, "timezone": "Europe/London"}])).is_err());
    }

    #[test]
    fn the_untouched_old_default_set_moves_to_the_new_one() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("schema.sql")).unwrap();
        conn.execute(
            "INSERT INTO settings (key, value) VALUES ('sessions', ?1)",
            rusqlite::params![json!([
                {"name": "Asia", "start": 21, "end": 7},
                {"name": "London", "start": 7, "end": 12},
                {"name": "Overlap", "start": 12, "end": 16},
                {"name": "New York", "start": 16, "end": 21},
            ]).to_string()],
        )
        .unwrap();
        migrate_legacy_sessions_at(&conn, at(2026, 1, 15, 12, 0)).unwrap();
        assert_eq!(get_setting(&conn, "sessions"), default_sessions());
    }

    #[test]
    fn the_previous_default_set_moves_to_real_market_hours() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("schema.sql")).unwrap();
        conn.execute(
            "INSERT INTO settings (key, value) VALUES ('sessions', ?1)",
            rusqlite::params![json!([
                {"name": "Asia", "start": 8, "end": 15, "timezone": "Asia/Tokyo"},
                {"name": "Frankfurt", "start": 8, "end": 9, "timezone": "Europe/Berlin"},
                {"name": "London", "start": 8, "end": 13, "timezone": "Europe/London"},
                {"name": "Overlap", "start": 13, "end": 16, "timezone": "Europe/London"},
                {"name": "New York", "start": 12, "end": 17, "timezone": "America/New_York"},
            ]).to_string()],
        )
        .unwrap();
        migrate_legacy_sessions_at(&conn, at(2026, 1, 15, 12, 0)).unwrap();
        assert_eq!(get_setting(&conn, "sessions"), default_sessions());
    }

    #[test]
    fn legacy_utc_sessions_are_shifted_into_their_zone_once() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("schema.sql")).unwrap();
        conn.execute(
            "INSERT INTO settings (key, value) VALUES ('sessions', ?1)",
            rusqlite::params![json!([
                {"name": "Asia", "start": 21, "end": 7},
                {"name": "London", "start": 7, "end": 12},
            ]).to_string()],
        )
        .unwrap();
        migrate_legacy_sessions_at(&conn, at(2026, 1, 15, 12, 0)).unwrap();
        let sessions = get_setting(&conn, "sessions");
        assert_eq!(sessions[0]["timezone"], "Asia/Tokyo");
        assert_eq!(sessions[0]["start"], 6);
        assert_eq!(sessions[0]["end"], 16);
        assert_eq!(sessions[1]["timezone"], "Europe/London");
        assert_eq!(sessions[1]["start"], 7);
        // A second run leaves the migrated row alone.
        migrate_legacy_sessions_at(&conn, at(2026, 7, 15, 12, 0)).unwrap();
        assert_eq!(get_setting(&conn, "sessions"), sessions);
    }
}
