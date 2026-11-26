//! AI coaching reports written by Claude through the MCP server.

use chrono::NaiveDate;
use rusqlite::Connection;
use serde_json::{json, Value};

use crate::instruments::canonical_symbol;
use crate::model::AIReport;
use crate::util::{db_date, db_dt, iso, now};

pub fn report_dict(r: &AIReport, full: bool) -> Value {
    let mut d = json!({
        "id": r.id,
        "created_at": iso(r.created_at, chrono_tz::UTC),
        "kind": r.kind,
        "symbol": r.symbol,
        "period_start": r.period_start.map(db_date),
        "period_end": r.period_end.map(db_date),
        "title": r.title,
        "summary": r.summary,
        "source": r.source,
    });
    if full {
        d["content"] = r.content.clone();
    } else {
        d["action_plan"] = r.content.get("action_plan").cloned().unwrap_or_else(|| json!([]));
        let symbols: Vec<Value> = r
            .content
            .get("instruments")
            .and_then(|v| v.as_array())
            .map(|items| items.iter().map(|s| s["symbol"].clone()).collect())
            .unwrap_or_default();
        d["instruments"] = Value::Array(symbols);
    }
    d
}

/// Store a report written by Claude; returns its id.
pub fn save_report(conn: &Connection, report: &Value) -> Result<i64, String> {
    if report.as_object().is_none() {
        return Err("report must be an object".into());
    }
    let text = |key: &str| report.get(key).and_then(|v| v.as_str()).map(str::to_string);
    let kind = text("kind").ok_or("report.kind is required")?;
    let title = text("title").ok_or("report.title is required")?;
    let summary = text("summary").ok_or("report.summary is required")?;
    let date = |key: &str| -> Result<Option<String>, String> {
        match report.get(key).and_then(|v| v.as_str()) {
            Some(value) => NaiveDate::parse_from_str(value, "%Y-%m-%d")
                .map(|d| Some(db_date(d)))
                .map_err(|_| format!("report.{key} must be YYYY-MM-DD")),
            None => Ok(None),
        }
    };
    let symbol = text("symbol").map(|s| canonical_symbol(&s));

    // The UI reads these fields directly, so fill in the ones the model left out.
    let mut content = report.clone();
    for key in ["strengths", "weaknesses", "psychology", "action_plan", "instruments"] {
        if !content[key].is_array() {
            content[key] = json!([]);
        }
    }
    for key in ["progress_vs_previous", "discipline_score"] {
        if content.get(key).is_none() {
            content[key] = Value::Null;
        }
    }
    if let Some(sections) = content["instruments"].as_array_mut() {
        for section in sections {
            if let Some(name) = section["symbol"].as_str() {
                section["symbol"] = json!(canonical_symbol(name));
            }
        }
    }

    conn.execute(
        "INSERT INTO ai_reports (created_at, kind, symbol, period_start, period_end, title, summary, content, source)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'claude-mcp')",
        rusqlite::params![
            db_dt(&now()),
            kind,
            symbol,
            date("period_start")?,
            date("period_end")?,
            title,
            summary,
            content.to_string()
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(conn.last_insert_rowid())
}

pub fn list_reports(conn: &Connection, limit: i64, symbol: Option<&str>) -> Vec<AIReport> {
    let Ok(mut stmt) = conn.prepare("SELECT * FROM ai_reports ORDER BY created_at DESC LIMIT ?1") else {
        return vec![];
    };
    let rows = stmt.query_map([limit], AIReport::from_row);
    let mut reports: Vec<AIReport> = rows.map(|r| r.flatten().collect()).unwrap_or_default();
    if let Some(symbol) = symbol {
        let sym = canonical_symbol(symbol);
        reports.retain(|r| {
            r.symbol.as_deref() == Some(sym.as_str())
                || r.content
                    .get("instruments")
                    .and_then(|v| v.as_array())
                    .map_or(false, |items| items.iter().any(|s| s["symbol"].as_str() == Some(sym.as_str())))
        });
    }
    reports
}

pub fn latest_instrument_section(conn: &Connection, symbol: &str) -> Option<Value> {
    let sym = canonical_symbol(symbol);
    for r in list_reports(conn, 100, None) {
        let Some(items) = r.content.get("instruments").and_then(|v| v.as_array()) else {
            continue;
        };
        for s in items {
            if s["symbol"].as_str() == Some(sym.as_str()) {
                let mut section = s.clone();
                section["report_id"] = json!(r.id);
                section["report_title"] = json!(r.title);
                section["created_at"] = json!(iso(r.created_at, chrono_tz::UTC));
                return Some(section);
            }
        }
    }
    None
}
