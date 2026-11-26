//! Everything the trader adds: trade annotations, screenshots, day notes, tags.

use std::collections::HashSet;
use std::path::Path;

use chrono::{NaiveDate, Utc};
use rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Map, Value};
use uuid::Uuid;

use crate::model::{DayNote, Screenshot};
use crate::util::{db_date, db_dt, now, parse_dt};

pub const TAG_CATEGORIES: [&str; 3] = ["setup", "emotion", "mistake"];
pub const IMAGE_TYPES: [(&str, &str); 4] = [
    ("image/png", ".png"),
    ("image/jpeg", ".jpg"),
    ("image/webp", ".webp"),
    ("image/gif", ".gif"),
];

fn clean_tags(values: &[String]) -> Vec<String> {
    let mut seen: HashSet<&str> = HashSet::new();
    let mut out = Vec::new();
    for v in values {
        let v = v.trim();
        if !v.is_empty() && seen.insert(v) {
            out.push(v.to_string());
        }
    }
    out
}

fn remember_tags(conn: &Connection, category: &str, names: &[String]) -> rusqlite::Result<()> {
    let mut known: HashSet<String> = HashSet::new();
    if let Ok(mut stmt) = conn.prepare("SELECT name FROM tags WHERE category = ?1") {
        if let Ok(rows) = stmt.query_map([category], |r| r.get::<_, String>(0)) {
            for name in rows.flatten() {
                known.insert(name.to_lowercase());
            }
        }
    }
    for name in names {
        if known.insert(name.to_lowercase()) {
            conn.execute(
                "INSERT INTO tags (category, name) VALUES (?1, ?2)",
                rusqlite::params![category, name],
            )?;
        }
    }
    Ok(())
}

fn ensure_journal(conn: &Connection, trade_id: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO trade_journal (trade_id, emotions, mistakes, updated_at) VALUES (?1, '[]', '[]', ?2)",
        rusqlite::params![trade_id, db_dt(&now())],
    )?;
    Ok(())
}

/// Change only the fields present in the PATCH body; leave the rest as they are.
pub fn update_journal(conn: &Connection, trade_id: i64, patch: &Map<String, Value>) -> Result<(), String> {
    ensure_journal(conn, trade_id).map_err(|e| e.to_string())?;

    if let Some(value) = patch.get("setup") {
        let setup = value
            .as_str()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        conn.execute("UPDATE trade_journal SET setup = ?1 WHERE trade_id = ?2", rusqlite::params![setup, trade_id])
            .map_err(|e| e.to_string())?;
        if let Some(name) = &setup {
            remember_tags(conn, "setup", std::slice::from_ref(name)).map_err(|e| e.to_string())?;
        }
    }
    for (key, category) in [("emotions", "emotion"), ("mistakes", "mistake")] {
        if let Some(value) = patch.get(key) {
            let tags = clean_tags(&string_list(value));
            let text = serde_json::to_string(&tags).unwrap_or_else(|_| "[]".into());
            conn.execute(
                &format!("UPDATE trade_journal SET {key} = ?1 WHERE trade_id = ?2"),
                rusqlite::params![text, trade_id],
            )
            .map_err(|e| e.to_string())?;
            remember_tags(conn, category, &tags).map_err(|e| e.to_string())?;
        }
    }
    if let Some(value) = patch.get("notes") {
        let notes = value.as_str().filter(|s| !s.is_empty());
        conn.execute("UPDATE trade_journal SET notes = ?1 WHERE trade_id = ?2", rusqlite::params![notes, trade_id])
            .map_err(|e| e.to_string())?;
    }
    if let Some(value) = patch.get("rating") {
        let rating = value.as_i64();
        if let Some(r) = rating {
            if !(1..=5).contains(&r) {
                return Err("rating must be between 1 and 5".into());
            }
        }
        conn.execute("UPDATE trade_journal SET rating = ?1 WHERE trade_id = ?2", rusqlite::params![rating, trade_id])
            .map_err(|e| e.to_string())?;
    }
    if let Some(value) = patch.get("followed_plan") {
        conn.execute(
            "UPDATE trade_journal SET followed_plan = ?1 WHERE trade_id = ?2",
            rusqlite::params![value.as_bool(), trade_id],
        )
        .map_err(|e| e.to_string())?;
    }
    conn.execute("UPDATE trade_journal SET updated_at = ?1 WHERE trade_id = ?2", rusqlite::params![db_dt(&now()), trade_id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Attach Claude's coaching feedback to one trade.
pub fn set_ai_feedback(conn: &Connection, trade_id: i64, feedback: &str) -> Result<(), String> {
    ensure_journal(conn, trade_id).map_err(|e| e.to_string())?;
    conn.execute(
        "UPDATE trade_journal SET ai_feedback = ?1, ai_feedback_at = ?2, updated_at = ?2 WHERE trade_id = ?3",
        rusqlite::params![feedback, db_dt(&now()), trade_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

fn string_list(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|a| a.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect())
        .unwrap_or_default()
}

pub fn list_tags(conn: &Connection) -> Value {
    let mut out = Map::new();
    for c in TAG_CATEGORIES {
        out.insert(c.into(), json!([]));
    }
    if let Ok(mut stmt) = conn.prepare("SELECT category, name FROM tags ORDER BY category, id") {
        if let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
            for (category, name) in rows.flatten() {
                let entry = out.entry(category).or_insert_with(|| json!([]));
                if let Some(list) = entry.as_array_mut() {
                    list.push(json!(name));
                }
            }
        }
    }
    Value::Object(out)
}

pub fn replace_tags(conn: &Connection, category: &str, names: &[String]) -> Result<Vec<String>, String> {
    if !TAG_CATEGORIES.contains(&category) {
        return Err(format!(
            "category must be one of ({})",
            TAG_CATEGORIES.iter().map(|c| format!("'{c}'")).collect::<Vec<_>>().join(", ")
        ));
    }
    let names = clean_tags(names);
    conn.execute("DELETE FROM tags WHERE category = ?1", [category]).map_err(|e| e.to_string())?;
    for name in &names {
        conn.execute(
            "INSERT INTO tags (category, name) VALUES (?1, ?2)",
            rusqlite::params![category, name],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(names)
}

// Screenshots ---------------------------------------------------------------

pub fn add_screenshot(
    conn: &Connection,
    screenshots_dir: &Path,
    trade_id: i64,
    content: &[u8],
    content_type: &str,
    caption: Option<String>,
) -> Result<Screenshot, String> {
    let ext = IMAGE_TYPES
        .iter()
        .find(|(mime, _)| *mime == content_type)
        .map(|(_, ext)| *ext)
        .ok_or_else(|| format!("Unsupported image type {content_type}; use PNG, JPEG, WebP or GIF."))?;
    let filename = format!("{trade_id}/{}{ext}", Uuid::new_v4().simple());
    let path = screenshots_dir.join(&filename);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, content).map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT INTO screenshots (trade_id, filename, caption, created_at) VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![trade_id, filename, caption, db_dt(&now())],
    )
    .map_err(|e| e.to_string())?;
    let id = conn.last_insert_rowid();
    conn.query_row("SELECT * FROM screenshots WHERE id = ?1", [id], Screenshot::from_row)
        .map_err(|e| e.to_string())
}

pub fn delete_screenshot(conn: &Connection, screenshots_dir: &Path, shot: &Screenshot) -> Result<(), String> {
    let path = screenshots_dir.join(&shot.filename);
    let _ = std::fs::remove_file(path);
    conn.execute("DELETE FROM screenshots WHERE id = ?1", [shot.id]).map_err(|e| e.to_string())?;
    Ok(())
}

// Day notes -----------------------------------------------------------------

pub fn day_note_dict(n: Option<&DayNote>, d: NaiveDate) -> Value {
    json!({
        "date": db_date(d),
        "pre_session_plan": n.and_then(|n| n.pre_session_plan.clone()),
        "post_session_review": n.and_then(|n| n.post_session_review.clone()),
        "mood": n.and_then(|n| n.mood.clone()),
        "rules_followed": n.and_then(|n| n.rules_followed),
    })
}

pub fn get_day_note(conn: &Connection, d: NaiveDate) -> Option<DayNote> {
    conn.query_row("SELECT * FROM day_notes WHERE date = ?1", [db_date(d)], DayNote::from_row)
        .optional()
        .ok()
        .flatten()
}

/// Fields present in the body are changed; the rest are left alone.
pub fn upsert_day_note(conn: &Connection, d: NaiveDate, patch: &Map<String, Value>) -> Result<DayNote, String> {
    let mut note = get_day_note(conn, d);
    if note.is_none() {
        conn.execute(
            "INSERT INTO day_notes (date, updated_at) VALUES (?1, ?2)",
            rusqlite::params![db_date(d), db_dt(&now())],
        )
        .map_err(|e| e.to_string())?;
        note = get_day_note(conn, d);
    }
    let mut note = note.ok_or_else(|| "Could not create day note".to_string())?;
    let text = |key: &str, current: &Option<String>| -> Option<String> {
        match patch.get(key) {
            None => current.clone(),
            Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
            Some(_) => None,
        }
    };
    note.pre_session_plan = text("pre_session_plan", &note.pre_session_plan);
    note.post_session_review = text("post_session_review", &note.post_session_review);
    if let Some(value) = patch.get("mood") {
        note.mood = value.as_str().filter(|s| !s.is_empty()).map(|s| s.to_string());
    }
    if let Some(value) = patch.get("rules_followed") {
        note.rules_followed = value.as_bool();
    }
    conn.execute(
        "UPDATE day_notes SET pre_session_plan = ?1, post_session_review = ?2, mood = ?3, rules_followed = ?4, updated_at = ?5 WHERE id = ?6",
        rusqlite::params![
            note.pre_session_plan,
            note.post_session_review,
            note.mood,
            note.rules_followed,
            db_dt(&now()),
            note.id
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(note)
}

pub fn day_notes_between(conn: &Connection, start: NaiveDate, end: NaiveDate) -> Vec<DayNote> {
    let Ok(mut stmt) = conn.prepare("SELECT * FROM day_notes WHERE date >= ?1 AND date <= ?2") else {
        return vec![];
    };
    let rows = stmt.query_map(rusqlite::params![db_date(start), db_date(end)], DayNote::from_row);
    rows.map(|r| r.flatten().collect()).unwrap_or_default()
}

#[allow(dead_code)]
fn _parse_stored(text: Option<String>) -> Option<chrono::DateTime<Utc>> {
    text.and_then(|s| parse_dt(&s))
}
