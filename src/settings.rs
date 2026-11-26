//! User-editable settings stored in the `settings` table, with defaults.

use rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Map, Value};

/// Sessions are classified by the trade's open hour in UTC; ranges wrap past midnight.
pub fn default_sessions() -> Value {
    json!([
        {"name": "Asia", "start": 21, "end": 7},
        {"name": "London", "start": 7, "end": 12},
        {"name": "Overlap", "start": 12, "end": 16},
        {"name": "New York", "start": 16, "end": 21},
    ])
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
    m.insert("fx_rates".into(), json!({}));
    m
}

pub fn get_setting(conn: &Connection, key: &str) -> Value {
    let stored: Option<String> = conn
        .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0))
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

pub fn session_for_hour(hour_utc: u32, sessions: &Value) -> Option<String> {
    for s in sessions.as_array().into_iter().flatten() {
        let start = as_i64(&s["start"]) as i64;
        let end = as_i64(&s["end"]) as i64;
        let h = hour_utc as i64;
        let inside = if start < end { h >= start && h < end } else { h >= start || h < end };
        if inside {
            return s["name"].as_str().map(|n| n.to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_settings_survive_the_json_column() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("schema.sql")).unwrap();
        let mut changes = Map::new();
        changes.insert("max_daily_loss_pct".into(), json!(2.5));
        changes.insert("max_trades_per_day".into(), json!(3));
        update_settings(&conn, &changes).unwrap();
        let all = get_all_settings(&conn);
        assert_eq!(all["max_daily_loss_pct"], 2.5);
        assert_eq!(all["max_trades_per_day"], 3);
    }
}
