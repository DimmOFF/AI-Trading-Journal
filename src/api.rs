//! REST API, screenshots, the built web UI and the SPA fallback.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Multipart, Path as UrlPath, Query, State};
use axum::http::{header, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post, put};
use axum::{Json, Router};
use chrono::{Datelike, NaiveDate};
use rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Map, Value};
use tower_http::services::ServeDir;
use tower_http::trace::TraceLayer;

use crate::accounts::{account_overview, delete_account, patch_account};
use crate::analytics::{compact_summary, group_stats, rows_from_trades, summarize};
use crate::behavior::detect;
use crate::coaching::{dashboard, instrument_breakdown, instrument_detail, resolve_period};
use crate::config::{claude_desktop_config_path, Config};
use crate::db;
use crate::ingest;
use crate::journal::{
    add_screenshot, day_note_dict, delete_screenshot, get_day_note, list_tags, replace_tags, update_journal,
    upsert_day_note, IMAGE_TYPES,
};
use crate::model::{AIReport, Account, Screenshot, Trade, TRADE_SELECT};
use crate::prefs;
use crate::reports::{list_reports, report_dict};
use crate::settings::{get_all_settings, update_settings};
use crate::trades::{
    get_tz, load_rows, log_manual_trade, query_trades, trade_to_dict, update_manual_trade, ManualTrade,
    TradeFilter,
};
use crate::util::{iso_utc, today};

const MAX_SCREENSHOT_BYTES: usize = 15 * 1024 * 1024;

#[derive(Clone)]
pub struct AppState {
    pub cfg: Arc<Config>,
}

#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    detail: String,
}

impl ApiError {
    fn new(status: StatusCode, detail: impl Into<String>) -> Self {
        Self {
            status,
            detail: detail.into(),
        }
    }
    fn not_found(detail: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, detail)
    }
    fn bad_request(detail: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, detail)
    }
    fn unprocessable(detail: impl Into<String>) -> Self {
        Self::new(StatusCode::UNPROCESSABLE_ENTITY, detail)
    }
    fn internal(detail: impl Into<String>) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, detail)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(json!({ "detail": self.detail }))).into_response()
    }
}

type ApiResult = Result<Json<Value>, ApiError>;

async fn with_conn<T, F>(state: &AppState, f: F) -> Result<T, ApiError>
where
    T: Send + 'static,
    F: FnOnce(&Connection) -> Result<T, ApiError> + Send + 'static,
{
    let cfg = state.cfg.clone();
    tokio::task::spawn_blocking(move || {
        let conn = db::open(&cfg).map_err(|e| ApiError::internal(e.to_string()))?;
        f(&conn)
    })
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?
}

fn parse_date(value: &str) -> Result<NaiveDate, ApiError> {
    NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .map_err(|_| ApiError::unprocessable(format!("Invalid date: {value}")))
}

fn text_param(q: &HashMap<String, String>, key: &str) -> Option<String> {
    q.get(key).filter(|s| !s.is_empty()).cloned()
}

/// `account_ids=1,2` selects a group of accounts; the older single
/// `account_id` still works for one-off links.
fn account_scope(q: &HashMap<String, String>) -> Result<Option<Vec<i64>>, ApiError> {
    if let Some(list) = text_param(q, "account_ids") {
        let ids = list
            .split(',')
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.trim().parse::<i64>().map_err(|_| ApiError::unprocessable("account_ids must be numbers")))
            .collect::<Result<Vec<_>, _>>()?;
        return Ok(Some(ids));
    }
    text_param(q, "account_id")
        .map(|s| s.parse::<i64>().map_err(|_| ApiError::unprocessable("account_id must be a number")))
        .transpose()
        .map(|id| id.map(|id| vec![id]))
}

fn trade_filter(conn: &Connection, q: &HashMap<String, String>) -> Result<TradeFilter, ApiError> {
    let date_from = text_param(q, "from").map(|s| parse_date(&s)).transpose()?;
    let date_to = text_param(q, "to").map(|s| parse_date(&s)).transpose()?;
    if let (Some(from), Some(to)) = (date_from, date_to) {
        if from > to {
            return Err(ApiError::unprocessable("'from' must be on or before 'to'"));
        }
    }
    let tz = get_tz(conn);
    let (from, to) = resolve_period(
        text_param(q, "period").as_deref(),
        date_from,
        date_to,
        today(tz),
    );
    let status = match q.get("status") {
        None => Some("closed".to_string()),
        Some(s) if s.is_empty() || s == "all" => None,
        Some(s) => Some(s.clone()),
    };
    let account_ids = account_scope(q)?;
    let weekday = text_param(q, "weekday")
        .map(|s| s.parse::<u32>().map_err(|_| ApiError::unprocessable("weekday must be 0-6")))
        .transpose()?;
    if weekday.is_some_and(|w| w > 6) {
        return Err(ApiError::unprocessable("weekday must be 0-6"));
    }
    let hour = text_param(q, "hour")
        .map(|s| s.parse::<u32>().map_err(|_| ApiError::unprocessable("hour must be 0-23")))
        .transpose()?;
    if hour.is_some_and(|h| h > 23) {
        return Err(ApiError::unprocessable("hour must be 0-23"));
    }
    Ok(TradeFilter {
        date_from: from,
        date_to: to,
        instrument: text_param(q, "instrument"),
        direction: text_param(q, "direction"),
        status,
        outcome: text_param(q, "outcome"),
        setup: text_param(q, "setup"),
        emotion: text_param(q, "emotion"),
        mistake: text_param(q, "mistake"),
        source: text_param(q, "source"),
        session: text_param(q, "session"),
        weekday,
        hour,
        account_ids,
        search: text_param(q, "q"),
    })
}

fn get_trade(conn: &Connection, trade_id: i64) -> Result<Trade, ApiError> {
    conn.query_row(
        &format!("{TRADE_SELECT} WHERE t.id = ?1"),
        [trade_id],
        crate::model::trade_from_row,
    )
    .optional()
    .map_err(|e| ApiError::internal(e.to_string()))?
    .ok_or_else(|| ApiError::not_found(format!("Trade {trade_id} not found")))
}

fn trade_detail(conn: &Connection, trade: &Trade) -> Result<Value, ApiError> {
    let tz = get_tz(conn);
    let mut detail = trade_to_dict(conn, trade, tz, true).map_err(ApiError::internal)?;
    let rows = load_rows(
        conn,
        Some(&TradeFilter {
            instrument: Some(trade.instrument.clone()),
            ..Default::default()
        }),
    )
    .map_err(ApiError::internal)?;
    let flags: Vec<Value> = detect(&rows, &get_all_settings(conn), tz)
        .iter()
        .filter(|flag| flag.trade_ids.contains(&trade.id))
        .map(|flag| flag.to_dict(50))
        .collect();
    detail["flags"] = Value::Array(flags);
    detail["candles"] = candles_for(conn, trade).map_err(ApiError::internal)?;
    Ok(detail)
}

/// The price slices the EA exported when this position closed, shortest
/// timeframe first.
fn candles_for(conn: &Connection, trade: &Trade) -> Result<Value, String> {
    let Some(position_id) = trade.position_id else {
        return Ok(Value::Array(Vec::new()));
    };
    let mut stmt = conn
        .prepare(
            "SELECT period, candles FROM position_candles WHERE account_id = ?1 AND position_id = ?2",
        )
        .map_err(|e| e.to_string())?;
    let mut rows: Vec<(String, String)> = stmt
        .query_map(rusqlite::params![trade.account_id, position_id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .map_err(|e| e.to_string())?
        .flatten()
        .collect();
    rows.sort_by_key(|(period, _)| period_seconds(period));
    let series: Vec<Value> = rows
        .into_iter()
        .map(|(period, candles)| {
            json!({
                "period": period,
                "candles": serde_json::from_str::<Value>(&candles).unwrap_or(Value::Array(Vec::new())),
            })
        })
        .collect();
    Ok(Value::Array(series))
}

/// `M15` → 900, `H1` → 3600, `D1` → 86400; an unknown name sorts first.
fn period_seconds(name: &str) -> i64 {
    let (Some(unit), Some(rest)) = (name.get(..1), name.get(1..)) else {
        return 0;
    };
    let Ok(n) = rest.parse::<i64>() else {
        return 0;
    };
    match unit {
        "M" => n * 60,
        "H" => n * 3600,
        "D" => n * 86_400,
        "W" => n * 7 * 86_400,
        _ => 0,
    }
}

// System --------------------------------------------------------------------

async fn status(State(state): State<AppState>) -> ApiResult {
    let cfg = state.cfg.clone();
    let value = with_conn(&state, move |conn| {
        let mut stmt = conn
            .prepare("SELECT * FROM accounts WHERE hidden_at IS NULL ORDER BY source, id")
            .map_err(|e| ApiError::internal(e.to_string()))?;
        let rows = stmt
            .query_map([], Account::from_row)
            .map_err(|e| ApiError::internal(e.to_string()))?;
        let accounts: Vec<Value> = rows
            .flatten()
            .map(|a| {
                json!({
                    "id": a.id,
                    "name": a.name,
                    "source": a.source,
                    "login": a.login,
                    "server": a.server,
                    "currency": a.currency,
                    "balance": a.balance,
                    "equity": a.equity,
                    "margin_mode": a.margin_mode,
                    "trade_mode": a.trade_mode,
                    "ea_seen_at": a.ea_seen_at.map(iso_utc),
                    "last_sync_at": a.last_sync_at.map(iso_utc),
                })
            })
            .collect();
        let folder = crate::config::discover_mt5_dir(&cfg);
        let bridge_folder = crate::bridge::folder(&cfg);
        Ok(json!({
            "version": env!("CARGO_PKG_VERSION"),
            "mt5_source": crate::settings::get_setting(conn, "mt5_source"),
            "mt5_folder": folder.as_ref().map(|p| p.to_string_lossy().to_string()),
            "mt5_folder_exists": folder.as_ref().map(|p| p.is_dir()).unwrap_or(false),
            "mt5_bridge_folder": bridge_folder.to_string_lossy().to_string(),
            "mt5_bridge_exists": bridge_folder.is_dir(),
            "bridge": crate::bridge::status(),
            "accounts": accounts,
            "last_sync": ingest::last_result().map(|r| r.as_dict()),
            "demo": cfg.data_dir.file_name().and_then(|n| n.to_str()) == Some("demo-data"),
        }))
    })
    .await?;
    Ok(Json(value))
}

async fn list_accounts(State(state): State<AppState>) -> ApiResult {
    let value = with_conn(&state, |conn| Ok(account_overview(conn, None))).await?;
    Ok(Json(value))
}

async fn patch_account_route(
    State(state): State<AppState>,
    UrlPath(account_id): UrlPath<i64>,
    Json(body): Json<Map<String, Value>>,
) -> ApiResult {
    let value = with_conn(&state, move |conn| {
        patch_account(conn, account_id, &body).map_err(ApiError::unprocessable)?;
        Ok(json!({"updated": account_id}))
    })
    .await?;
    Ok(Json(value))
}

async fn delete_account_route(
    State(state): State<AppState>,
    UrlPath(account_id): UrlPath<i64>,
) -> ApiResult {
    let dir = state.cfg.screenshots_dir();
    let value = with_conn(&state, move |conn| {
        match delete_account(conn, &dir, account_id) {
            Ok(true) => Ok(json!({"deleted": account_id})),
            Ok(false) => Err(ApiError::not_found("Account not found")),
            Err(detail) => Err(ApiError::bad_request(detail)),
        }
    })
    .await?;
    Ok(Json(value))
}

async fn install_ea(State(state): State<AppState>) -> ApiResult {
    let cfg = state.cfg.clone();
    let value = tokio::task::spawn_blocking(move || crate::ea::install(&cfg))
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .map_err(ApiError::unprocessable)?;
    Ok(Json(value))
}

async fn sync(State(state): State<AppState>, Query(q): Query<HashMap<String, String>>) -> ApiResult {
    let force = q
        .get("force")
        .map(|v| matches!(v.as_str(), "true" | "1" | "yes" | "on"))
        .unwrap_or(false);
    let cfg = state.cfg.clone();
    let result = tokio::task::spawn_blocking(move || ingest::run_sync(&cfg, force))
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    Ok(Json(result.as_dict()))
}

async fn backup(State(state): State<AppState>) -> ApiResult {
    let cfg = state.cfg.clone();
    let path = tokio::task::spawn_blocking(move || db::backup_now(&cfg))
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .map_err(|e| ApiError::internal(format!("{e:#}")))?;
    Ok(Json(json!({"file": path.to_string_lossy()})))
}

async fn import_trades_route(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> ApiResult {
    let mut csv = None;
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| ApiError::unprocessable(e.to_string()))?
    {
        if field.name() == Some("file") {
            let bytes = field
                .bytes()
                .await
                .map_err(|e| ApiError::unprocessable(e.to_string()))?;
            csv = Some(String::from_utf8_lossy(&bytes).into_owned());
        }
    }
    let csv = csv.ok_or_else(|| ApiError::unprocessable("Attach a CSV file in the 'file' field."))?;
    let value = with_conn(&state, move |conn| {
        let r = crate::csv_import::import_trades(conn, &csv).map_err(ApiError::unprocessable)?;
        Ok(json!({"imported": r.imported, "skipped": r.skipped, "errors": r.errors}))
    })
    .await?;
    Ok(Json(value))
}

async fn read_settings(State(state): State<AppState>) -> ApiResult {
    let value = with_conn(&state, |conn| Ok(get_all_settings(conn))).await?;
    Ok(Json(value))
}

async fn patch_settings(
    State(state): State<AppState>,
    Json(changes): Json<Map<String, Value>>,
) -> ApiResult {
    if let Some(tz) = changes.get("display_timezone").and_then(|v| v.as_str()) {
        if tz.parse::<chrono_tz::Tz>().is_err() {
            return Err(ApiError::unprocessable(format!("Unknown timezone {tz}")));
        }
    }
    let value = with_conn(&state, move |conn| {
        update_settings(conn, &changes).map_err(ApiError::unprocessable)
    })
    .await?;
    Ok(Json(value))
}

async fn read_prefs(State(state): State<AppState>) -> ApiResult {
    let cfg = state.cfg.clone();
    let value = tokio::task::spawn_blocking(move || prefs::load(&cfg))
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;
    Ok(Json(json!(value)))
}

async fn patch_prefs(State(state): State<AppState>, Json(changes): Json<Value>) -> ApiResult {
    let cfg = state.cfg.clone();
    let value = tokio::task::spawn_blocking(move || {
        prefs::update(&cfg, |prefs| {
            if let Some(period) = changes.get("period") {
                prefs.period = if period.is_null() { None } else { Some(period.clone()) };
            }
            if let Some(account) = changes.get("account_id") {
                prefs.account_id = account.as_i64();
            }
            if let Some(group) = changes.get("account_group") {
                prefs.account_group = group.as_str().map(str::to_string);
            }
            if let Some(list) = changes.get("collapsed_groups").and_then(Value::as_array) {
                prefs.collapsed_groups = list.iter().filter_map(Value::as_str).map(str::to_string).collect();
            }
            if let Some(tf) = changes.get("chart_tf") {
                prefs.chart_tf = tf.as_str().map(str::to_string);
            }
            if let Some(lang) = changes.get("language") {
                prefs.language = lang.as_str().map(str::to_string);
            }
            if let Some(risk) = changes.get("montecarlo_risk") {
                prefs.montecarlo_risk = risk.as_f64().map(|r| r.clamp(0.05, 10.0));
            }
            if let Some(range) = changes.get("news_range") {
                prefs.news_range = range.as_str().map(str::to_string);
            }
            if let Some(list) = changes.get("news_impacts") {
                prefs.news_impacts = Some(
                    list.as_array()
                        .map(|items| items.iter().filter_map(Value::as_str).map(str::to_string).collect())
                        .unwrap_or_default(),
                );
            }
            if let Some(currency) = changes.get("news_currency") {
                prefs.news_currency = currency.as_str().map(str::to_string);
            }
            if let Some(list) = changes.get("news_currencies") {
                prefs.news_currencies = Some(
                    list.as_array()
                        .map(|items| items.iter().filter_map(Value::as_str).map(str::to_string).collect())
                        .unwrap_or_default(),
                );
            }
            for (key, field) in [
                ("chart_position", &mut prefs.chart_position),
                ("chart_details", &mut prefs.chart_details),
                ("chart_private", &mut prefs.chart_private),
                ("chart_planned_tp", &mut prefs.chart_planned_tp),
            ] {
                if let Some(on) = changes.get(key).and_then(Value::as_bool) {
                    *field = Some(on);
                }
            }
        })
    })
    .await
    .map_err(|err| ApiError::internal(err.to_string()))?
    .map_err(|err| ApiError::internal(err.to_string()))?;
    Ok(Json(json!(value)))
}

async fn timezones() -> Json<Value> {
    let mut names: Vec<&str> = chrono_tz::TZ_VARIANTS.iter().map(|tz| tz.name()).collect();
    // Python's zoneinfo.available_timezones() also lists the "Factory" placeholder.
    names.push("Factory");
    names.sort_unstable();
    Json(json!(names))
}

fn shell_join(args: &[String]) -> String {
    args.iter()
        .map(|arg| {
            if arg
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_-./:\\~".contains(c))
            {
                arg.clone()
            } else {
                format!("'{}'", arg.replace('\'', "'\\''"))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn home_dir() -> Option<PathBuf> {
    std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .ok()
        .map(PathBuf::from)
}

async fn mcp_config() -> Json<Value> {
    let exe = std::env::current_exe()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| "TradingJournalX".into());
    let cmd = vec![exe, "mcp".to_string()];
    let config_path = claude_desktop_config_path();
    let display_path = match home_dir() {
        Some(home) => config_path.to_string_lossy().replace(&home.to_string_lossy().to_string(), "~"),
        None => config_path.to_string_lossy().to_string(),
    };
    Json(json!({
        "claude_code": format!("claude mcp add --scope user trading-journal-x -- {}", shell_join(&cmd)),
        "claude_desktop": {"mcpServers": {"trading-journal-x": {"command": cmd[0], "args": &cmd[1..]}}},
        "claude_desktop_config_path": display_path,
        "prompts": ["weekly_review", "monthly_review", "instrument_review", "trade_review", "log_trades"],
    }))
}

// Trades --------------------------------------------------------------------

async fn list_trades(State(state): State<AppState>, Query(q): Query<HashMap<String, String>>) -> ApiResult {
    let value = with_conn(&state, move |conn| {
        let filter = trade_filter(conn, &q)?;
        let sort = text_param(&q, "sort").unwrap_or_else(|| "-time".into());
        let limit = q.get("limit").and_then(|v| v.parse::<i64>().ok()).unwrap_or(50).min(500);
        let offset = q.get("offset").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
        let (trades, total) =
            query_trades(conn, &filter, &sort, Some(limit), offset).map_err(ApiError::unprocessable)?;
        let tz = get_tz(conn);
        let items: Vec<Value> = trades
            .iter()
            .map(|t| trade_to_dict(conn, t, tz, false))
            .collect::<Result<_, _>>()
            .map_err(ApiError::internal)?;
        Ok(json!({"total": total, "items": items}))
    })
    .await?;
    Ok(Json(value))
}

async fn get_trade_detail(
    State(state): State<AppState>,
    UrlPath(trade_id): UrlPath<i64>,
) -> ApiResult {
    let value = with_conn(&state, move |conn| {
        let trade = get_trade(conn, trade_id)?;
        trade_detail(conn, &trade)
    })
    .await?;
    Ok(Json(value))
}

async fn patch_journal(
    State(state): State<AppState>,
    UrlPath(trade_id): UrlPath<i64>,
    Json(body): Json<Map<String, Value>>,
) -> ApiResult {
    let value = with_conn(&state, move |conn| {
        get_trade(conn, trade_id)?;
        update_journal(conn, trade_id, &body).map_err(ApiError::unprocessable)?;
        let trade = get_trade(conn, trade_id)?;
        trade_detail(conn, &trade)
    })
    .await?;
    Ok(Json(value))
}

fn required_str(body: &Map<String, Value>, key: &str) -> Result<String, ApiError> {
    body.get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| ApiError::unprocessable(format!("{key} is required")))
}

fn opt_f64(body: &Map<String, Value>, key: &str) -> Option<f64> {
    match body.get(key) {
        Some(Value::Number(n)) => n.as_f64(),
        Some(Value::String(s)) if !s.is_empty() => s.parse().ok(),
        _ => None,
    }
}

fn manual_input(body: &Map<String, Value>) -> Result<ManualTrade, ApiError> {
    Ok(ManualTrade {
        symbol: required_str(body, "symbol")?,
        direction: required_str(body, "direction")?,
        entry_price: opt_f64(body, "entry_price")
            .ok_or_else(|| ApiError::unprocessable("entry_price is required"))?,
        exit_price: opt_f64(body, "exit_price"),
        volume: opt_f64(body, "volume"),
        open_time: body.get("open_time").and_then(|v| v.as_str()).map(|s| s.to_string()),
        close_time: body.get("close_time").and_then(|v| v.as_str()).map(|s| s.to_string()),
        stop_loss: opt_f64(body, "stop_loss"),
        take_profit: opt_f64(body, "take_profit"),
        pnl: opt_f64(body, "pnl"),
        commission: opt_f64(body, "commission").unwrap_or(0.0),
    })
}

async fn create_trade(State(state): State<AppState>, Json(body): Json<Map<String, Value>>) -> ApiResult {
    let value = with_conn(&state, move |conn| {
        let input = manual_input(&body)?;
        let (trade, warnings) = log_manual_trade(conn, &input).map_err(ApiError::unprocessable)?;
        let mut journal = Map::new();
        for key in ["setup", "notes"] {
            journal.insert(key.into(), body.get(key).cloned().unwrap_or(Value::Null));
        }
        for key in ["emotions", "mistakes"] {
            journal.insert(key.into(), body.get(key).cloned().unwrap_or_else(|| json!([])));
        }
        update_journal(conn, trade.id, &journal).map_err(ApiError::unprocessable)?;
        let trade = get_trade(conn, trade.id)?;
        let tz = get_tz(conn);
        Ok(json!({
            "trade": trade_to_dict(conn, &trade, tz, false).map_err(ApiError::internal)?,
            "warnings": warnings,
        }))
    })
    .await?;
    Ok(Json(value))
}

async fn update_trade(
    State(state): State<AppState>,
    UrlPath(trade_id): UrlPath<i64>,
    Json(body): Json<Map<String, Value>>,
) -> ApiResult {
    let value = with_conn(&state, move |conn| {
        let input = manual_input(&body)?;
        let (trade, warnings) =
            update_manual_trade(conn, trade_id, &input).map_err(ApiError::unprocessable)?;
        let tz = get_tz(conn);
        Ok(json!({
            "trade": trade_to_dict(conn, &trade, tz, false).map_err(ApiError::internal)?,
            "warnings": warnings,
        }))
    })
    .await?;
    Ok(Json(value))
}

async fn delete_trade(State(state): State<AppState>, UrlPath(trade_id): UrlPath<i64>) -> ApiResult {
    let dir = state.cfg.screenshots_dir();
    let value = with_conn(&state, move |conn| {
        let trade = get_trade(conn, trade_id)?;
        if trade.source != "manual" {
            return Err(ApiError::bad_request(
                "MT5 trades mirror your account history and can't be deleted.",
            ));
        }
        for shot in crate::trades::screenshots_for(conn, trade.id) {
            delete_screenshot(conn, &dir, &shot).map_err(ApiError::internal)?;
        }
        conn.execute("DELETE FROM trades WHERE id = ?1", [trade.id])
            .map_err(|e| ApiError::internal(e.to_string()))?;
        Ok(json!({"deleted": trade_id}))
    })
    .await?;
    Ok(Json(value))
}

async fn upload_screenshot(
    State(state): State<AppState>,
    UrlPath(trade_id): UrlPath<i64>,
    mut multipart: Multipart,
) -> ApiResult {
    with_conn(&state, move |conn| {
        conn.query_row("SELECT id FROM trades WHERE id = ?1", [trade_id], |r| r.get::<_, i64>(0))
            .optional()
            .map_err(|e| ApiError::internal(e.to_string()))?
            .ok_or_else(|| ApiError::not_found(format!("Trade {trade_id} not found")))?;
        Ok(())
    })
    .await?;

    let mut content: Option<Vec<u8>> = None;
    let mut content_type = String::new();
    let mut caption: Option<String> = None;
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| ApiError::bad_request(e.to_string()))?
    {
        let name = field.name().unwrap_or("").to_string();
        match name.as_str() {
            "file" => {
                content_type = field.content_type().unwrap_or("").to_string();
                content = Some(
                    field
                        .bytes()
                        .await
                        .map_err(|e| ApiError::bad_request(e.to_string()))?
                        .to_vec(),
                );
            }
            "caption" => {
                caption = Some(
                    field
                        .text()
                        .await
                        .map_err(|e| ApiError::bad_request(e.to_string()))?,
                );
            }
            _ => {}
        }
    }
    let content = content.ok_or_else(|| ApiError::unprocessable("file is required"))?;
    if content.len() > MAX_SCREENSHOT_BYTES {
        return Err(ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "Screenshot is larger than 15 MB"));
    }
    if !IMAGE_TYPES.iter().any(|(mime, _)| *mime == content_type) {
        return Err(ApiError::new(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            format!("Unsupported image type {content_type}; use PNG, JPEG, WebP or GIF."),
        ));
    }
    let dir = state.cfg.screenshots_dir();
    let shot = with_conn(&state, move |conn| {
        add_screenshot(conn, &dir, trade_id, &content, &content_type, caption)
            .map_err(ApiError::internal)
    })
    .await?;
    Ok(Json(json!({
        "id": shot.id,
        "url": format!("/screenshots/{}", shot.filename),
        "caption": shot.caption,
    })))
}

/// A chart snapshot goes to `<data>/snapshots` so the page can show the path.
async fn save_snapshot(
    State(state): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
    body: axum::body::Bytes,
) -> ApiResult {
    if body.is_empty() {
        return Err(ApiError::bad_request("Empty image"));
    }
    let dir = state.cfg.data_dir.join("snapshots");
    let name = snapshot_name(q.get("name").map(String::as_str).unwrap_or("chart.png"));
    let path = tokio::task::spawn_blocking(move || -> std::io::Result<PathBuf> {
        std::fs::create_dir_all(&dir)?;
        let path = free_path(&dir, &name);
        std::fs::write(&path, &body)?;
        Ok(path)
    })
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?
    .map_err(|e| ApiError::internal(format!("could not save the image: {e}")))?;
    Ok(Json(json!({"path": path.to_string_lossy()})))
}

/// Only the file name survives: the client sends a trade-derived name, not a path.
fn snapshot_name(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or("chart.png");
    let name: String = base
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') { c } else { '_' })
        .take(120)
        .collect();
    let name = name.trim_matches('.').trim();
    if name.is_empty() { "chart.png".into() } else { name.to_string() }
}

/// `name.png`, then `name-2.png`, ... so a second snapshot never overwrites the first.
fn free_path(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, "png"));
    (2..)
        .map(|n| dir.join(format!("{stem}-{n}.{ext}")))
        .find(|p| !p.exists())
        .unwrap_or(first)
}

async fn delete_screenshot_route(
    State(state): State<AppState>,
    UrlPath(shot_id): UrlPath<i64>,
) -> ApiResult {
    let dir = state.cfg.screenshots_dir();
    let value = with_conn(&state, move |conn| {
        let shot = conn
            .query_row("SELECT * FROM screenshots WHERE id = ?1", [shot_id], Screenshot::from_row)
            .optional()
            .map_err(|e| ApiError::internal(e.to_string()))?
            .ok_or_else(|| ApiError::not_found("Screenshot not found"))?;
        delete_screenshot(conn, &dir, &shot).map_err(ApiError::internal)?;
        Ok(json!({"deleted": shot_id}))
    })
    .await?;
    Ok(Json(value))
}

async fn day_detail(
    State(state): State<AppState>,
    UrlPath(day): UrlPath<String>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult {
    let date = parse_date(&day)?;
    let account_ids = account_scope(&q)?;
    let value = with_conn(&state, move |conn| {
        let filter = TradeFilter {
            date_from: Some(date),
            date_to: Some(date),
            status: None,
            account_ids,
            ..Default::default()
        };
        let (trades, _) = query_trades(conn, &filter, "time", None, 0).map_err(ApiError::internal)?;
        let tz = get_tz(conn);
        let items: Vec<Value> = trades
            .iter()
            .map(|t| trade_to_dict(conn, t, tz, false))
            .collect::<Result<_, _>>()
            .map_err(ApiError::internal)?;
        Ok(json!({
            "date": crate::util::db_date(date),
            "summary": summarize(&rows_from_trades(&trades)),
            "trades": items,
            "note": day_note_dict(get_day_note(conn, date).as_ref(), date),
        }))
    })
    .await?;
    Ok(Json(value))
}

async fn put_day_note(
    State(state): State<AppState>,
    UrlPath(day): UrlPath<String>,
    Json(body): Json<Map<String, Value>>,
) -> ApiResult {
    let date = parse_date(&day)?;
    let value = with_conn(&state, move |conn| {
        let note = upsert_day_note(conn, date, &body).map_err(ApiError::internal)?;
        Ok(day_note_dict(Some(&note), date))
    })
    .await?;
    Ok(Json(value))
}

async fn get_tags(State(state): State<AppState>) -> ApiResult {
    let value = with_conn(&state, |conn| Ok(list_tags(conn))).await?;
    Ok(Json(value))
}

async fn put_tags(
    State(state): State<AppState>,
    UrlPath(category): UrlPath<String>,
    Json(names): Json<Vec<String>>,
) -> ApiResult {
    let value = with_conn(&state, move |conn| {
        let names = replace_tags(conn, &category, &names).map_err(ApiError::unprocessable)?;
        Ok(json!(names))
    })
    .await?;
    Ok(Json(value))
}

// Stats ---------------------------------------------------------------------

async fn news_feed(State(state): State<AppState>) -> ApiResult {
    let value = with_conn(&state, |conn| {
        let _ = crate::news::refresh(conn, false);
        Ok(crate::news::feed(conn))
    })
    .await?;
    Ok(Json(value))
}

async fn refresh_news(State(state): State<AppState>) -> ApiResult {
    let value = with_conn(&state, |conn| {
        let _ = crate::news::refresh(conn, true);
        Ok(crate::news::feed(conn))
    })
    .await?;
    Ok(Json(value))
}

async fn dashboard_route(State(state): State<AppState>, Query(q): Query<HashMap<String, String>>) -> ApiResult {
    let value = with_conn(&state, move |conn| {
        let filter = trade_filter(conn, &q)?;
        dashboard(conn, &filter).map_err(ApiError::internal)
    })
    .await?;
    Ok(Json(value))
}

async fn stats_summary(State(state): State<AppState>, Query(q): Query<HashMap<String, String>>) -> ApiResult {
    let value = with_conn(&state, move |conn| {
        let filter = trade_filter(conn, &q)?;
        let rows = load_rows(conn, Some(&filter)).map_err(ApiError::internal)?;
        Ok(summarize(&rows))
    })
    .await?;
    Ok(Json(value))
}

async fn stats_breakdown(State(state): State<AppState>, Query(q): Query<HashMap<String, String>>) -> ApiResult {
    let value = with_conn(&state, move |conn| {
        let filter = trade_filter(conn, &q)?;
        let group_by = text_param(&q, "group_by").unwrap_or_else(|| "instrument".into());
        let rows = load_rows(conn, Some(&filter)).map_err(ApiError::internal)?;
        let groups = group_stats(&rows, &group_by, get_tz(conn)).map_err(ApiError::unprocessable)?;
        Ok(json!(groups))
    })
    .await?;
    Ok(Json(value))
}

/// RFC 4180 cell: quote only when it holds a comma, a quote or a line break.
fn csv_cell(value: &str) -> String {
    if value.contains(|c| matches!(c, ',' | '"' | '\n' | '\r')) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

fn csv_field(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Array(items) => items.iter().map(csv_field).collect::<Vec<_>>().join("; "),
        other => other.to_string(),
    }
}

fn csv_line(cells: &[String]) -> String {
    cells.iter().map(|c| csv_cell(c)).collect::<Vec<_>>().join(",") + "\r\n"
}

fn csv_response(name: &str, body: String) -> Response {
    (
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()),
            (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}\"")),
        ],
        // BOM so Excel opens non-ASCII notes as UTF-8.
        format!("\u{feff}{body}"),
    )
        .into_response()
}

async fn export_trades(
    State(state): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Response, ApiError> {
    let csv = with_conn(&state, move |conn| {
        let filter = trade_filter(conn, &q)?;
        let (trades, _) =
            query_trades(conn, &filter, "-time", None, 0).map_err(ApiError::unprocessable)?;
        let tz = get_tz(conn);
        let mut out = csv_line(
            &[
                "id", "account_id", "source", "symbol", "instrument", "direction", "status", "volume",
                "open_time", "close_time", "entry_price", "exit_price", "initial_sl", "initial_tp",
                "final_sl", "final_tp", "risk_sl", "close_reason", "commission", "swap", "gross_pnl",
                "net_pnl", "r_multiple", "points", "mfe_points", "mae_points", "holding_seconds",
                "session", "setup", "emotions", "mistakes", "rating", "followed_plan", "notes",
            ]
            .map(String::from),
        );
        for trade in &trades {
            // shortcut: one screenshot COUNT per trade, fine at journal sizes;
            // batch it if exporting huge histories ever feels slow.
            let d = trade_to_dict(conn, trade, tz, false).map_err(ApiError::internal)?;
            let j = &d["journal"];
            let mut row: Vec<String> = [
                "id", "account_id", "source", "symbol", "instrument", "direction", "status", "volume",
                "open_time", "close_time", "entry_price", "exit_price", "initial_sl", "initial_tp",
                "final_sl", "final_tp", "risk_sl", "close_reason", "commission", "swap", "gross_pnl",
                "net_pnl", "r_multiple", "points", "mfe_points", "mae_points", "holding_seconds",
                "session",
            ]
            .iter()
            .map(|key| csv_field(&d[*key]))
            .collect();
            for key in ["setup", "emotions", "mistakes", "rating", "followed_plan", "notes"] {
                row.push(csv_field(&j[key]));
            }
            out.push_str(&csv_line(&row));
        }
        Ok(out)
    })
    .await?;
    Ok(csv_response("trades.csv", csv))
}

const REPORT_FIELDS: [&str; 8] = [
    "trades",
    "win_rate",
    "net_pnl",
    "profit_factor",
    "expectancy",
    "avg_r",
    "avg_win",
    "avg_loss",
];

fn report_line(label: &str, values: &Map<String, Value>) -> String {
    let mut row = vec![label.to_string()];
    row.extend(REPORT_FIELDS.iter().map(|key| csv_field(values.get(*key).unwrap_or(&Value::Null))));
    csv_line(&row)
}

async fn export_report(
    State(state): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Response, ApiError> {
    let csv = with_conn(&state, move |conn| {
        let filter = trade_filter(conn, &q)?;
        let rows = load_rows(conn, Some(&filter)).map_err(ApiError::internal)?;
        let groups =
            group_stats(&rows, "instrument", get_tz(conn)).map_err(ApiError::unprocessable)?;
        let mut header = vec!["instrument".to_string()];
        header.extend(REPORT_FIELDS.iter().map(|key| key.to_string()));
        let mut out = csv_line(&header);
        for group in &groups {
            let values = group.as_object().cloned().unwrap_or_default();
            out.push_str(&report_line(group["key"].as_str().unwrap_or(""), &values));
        }
        out.push_str(&report_line("TOTAL", &compact_summary(&rows)));
        Ok(out)
    })
    .await?;
    Ok(csv_response("report.csv", csv))
}

async fn insights(State(state): State<AppState>, Query(q): Query<HashMap<String, String>>) -> ApiResult {
    let value = with_conn(&state, move |conn| {
        let filter = trade_filter(conn, &q)?;
        let rows = load_rows(conn, Some(&filter)).map_err(ApiError::internal)?;
        let items: Vec<Value> = crate::insights::overall_insights(&rows, get_tz(conn), 20)
            .iter()
            .map(|i| i.to_dict())
            .collect();
        Ok(json!(items))
    })
    .await?;
    Ok(Json(value))
}

async fn behavior(State(state): State<AppState>, Query(q): Query<HashMap<String, String>>) -> ApiResult {
    let value = with_conn(&state, move |conn| {
        let filter = trade_filter(conn, &q)?;
        let rows = load_rows(conn, Some(&filter)).map_err(ApiError::internal)?;
        let items: Vec<Value> = detect(&rows, &get_all_settings(conn), get_tz(conn))
            .iter()
            .map(|flag| flag.to_dict(50))
            .collect();
        Ok(json!(items))
    })
    .await?;
    Ok(Json(value))
}

async fn montecarlo_route(State(state): State<AppState>, Query(q): Query<HashMap<String, String>>) -> ApiResult {
    let value = with_conn(&state, move |conn| {
        let filter = trade_filter(conn, &q)?;
        let rows = load_rows(conn, Some(&filter)).map_err(ApiError::internal)?;
        let risk = text_param(&q, "risk")
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(1.0);
        let ruin = text_param(&q, "ruin")
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(20.0);
        Ok(crate::montecarlo::simulate(&rows, risk, ruin))
    })
    .await?;
    Ok(Json(value))
}

async fn calendar(State(state): State<AppState>, Query(q): Query<HashMap<String, String>>) -> ApiResult {
    let value = with_conn(&state, move |conn| {
        let (year, month) = match text_param(&q, "month") {
            Some(month) => {
                let parts: Vec<&str> = month.split('-').collect();
                if parts.len() != 2 {
                    return Err(ApiError::unprocessable("month must be YYYY-MM"));
                }
                let year = parts[0]
                    .parse::<i32>()
                    .map_err(|_| ApiError::unprocessable("month must be YYYY-MM"))?;
                let month = parts[1]
                    .parse::<u32>()
                    .map_err(|_| ApiError::unprocessable("month must be YYYY-MM"))?;
                (year, month)
            }
            None => {
                let now = today(get_tz(conn));
                (now.year(), now.month())
            }
        };
        let account_ids = account_scope(&q)?;
        crate::calendar::month_calendar(conn, year, month, account_ids).map_err(ApiError::internal)
    })
    .await?;
    Ok(Json(value))
}

async fn instruments(State(state): State<AppState>, Query(q): Query<HashMap<String, String>>) -> ApiResult {
    let value = with_conn(&state, move |conn| {
        let filter = trade_filter(conn, &q)?;
        let cards = instrument_breakdown(conn, &filter).map_err(ApiError::internal)?;
        Ok(json!(cards))
    })
    .await?;
    Ok(Json(value))
}

async fn instrument(
    State(state): State<AppState>,
    UrlPath(symbol): UrlPath<String>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult {
    let value = with_conn(&state, move |conn| {
        let filter = trade_filter(conn, &q)?;
        instrument_detail(conn, &symbol, &filter).map_err(ApiError::internal)
    })
    .await?;
    Ok(Json(value))
}

async fn list_ai_reports(
    State(state): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult {
    let value = with_conn(&state, move |conn| {
        let symbol = text_param(&q, "symbol");
        let items: Vec<Value> = list_reports(conn, 50, symbol.as_deref())
            .iter()
            .map(|r| report_dict(r, false))
            .collect();
        Ok(json!(items))
    })
    .await?;
    Ok(Json(value))
}

async fn get_ai_report(State(state): State<AppState>, UrlPath(report_id): UrlPath<i64>) -> ApiResult {
    let value = with_conn(&state, move |conn| {
        let report = conn
            .query_row("SELECT * FROM ai_reports WHERE id = ?1", [report_id], AIReport::from_row)
            .optional()
            .map_err(|e| ApiError::internal(e.to_string()))?
            .ok_or_else(|| ApiError::not_found("Report not found"))?;
        Ok(report_dict(&report, true))
    })
    .await?;
    Ok(Json(value))
}

async fn delete_ai_report(State(state): State<AppState>, UrlPath(report_id): UrlPath<i64>) -> ApiResult {
    let value = with_conn(&state, move |conn| {
        let changed = conn
            .execute("DELETE FROM ai_reports WHERE id = ?1", [report_id])
            .map_err(|e| ApiError::internal(e.to_string()))?;
        if changed == 0 {
            return Err(ApiError::not_found("Report not found"));
        }
        Ok(json!({"deleted": report_id}))
    })
    .await?;
    Ok(Json(value))
}

// Web UI --------------------------------------------------------------------

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn file_response(path: &Path) -> Response {
    match std::fs::read(path) {
        Ok(bytes) => ([(header::CONTENT_TYPE, content_type(path))], bytes).into_response(),
        Err(_) => ApiError::not_found("Not Found").into_response(),
    }
}

/// The SPA shell must never be cached: a new exe serves a new hashed bundle,
/// and a cached shell would point at a file that no longer exists.
fn index_file_response(path: &Path) -> Response {
    match std::fs::read(path) {
        Ok(bytes) => (
            [
                (header::CONTENT_TYPE, "text/html; charset=utf-8"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => ApiError::not_found("Not Found").into_response(),
    }
}

async fn spa(State(state): State<AppState>, uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    if path == "api" || path.starts_with("api/") {
        return ApiError::not_found("Not Found").into_response();
    }
    let dist = &state.cfg.web_dist;
    if !path.is_empty() {
        let candidate = dist.join(path);
        if candidate.is_file() {
            if let (Ok(canon), Ok(root)) = (candidate.canonicalize(), dist.canonicalize()) {
                if canon.starts_with(&root) {
                    return file_response(&canon);
                }
            }
        }
        if let Some(bytes) = crate::web::file(path) {
            return ([(header::CONTENT_TYPE, content_type(Path::new(path)))], bytes).into_response();
        }
        if path.starts_with("assets/") {
            return ApiError::not_found("Not Found").into_response();
        }
    }
    match crate::web::file("index.html") {
        Some(bytes) => (
            [
                (header::CONTENT_TYPE, "text/html; charset=utf-8"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            bytes,
        )
            .into_response(),
        None => index_file_response(&dist.join("index.html")),
    }
}

fn api_routes() -> Router<AppState> {
    Router::new()
        .route("/status", get(status))
        .route("/accounts", get(list_accounts))
        .route("/accounts/{account_id}", patch(patch_account_route).delete(delete_account_route))
        .route("/sync", post(sync))
        .route("/backup", post(backup))
        .route("/import/trades", post(import_trades_route))
        .route("/ea/install", post(install_ea))
        .route("/settings", get(read_settings).patch(patch_settings))
        .route("/prefs", get(read_prefs).patch(patch_prefs))
        .route("/timezones", get(timezones))
        .route("/mcp-config", get(mcp_config))
        .route("/trades", get(list_trades).post(create_trade))
        .route("/trades/{trade_id}", get(get_trade_detail).patch(update_trade).delete(delete_trade))
        .route("/trades/{trade_id}/journal", patch(patch_journal))
        .route("/trades/{trade_id}/screenshots", post(upload_screenshot))
        .route("/snapshot", post(save_snapshot))
        .route("/screenshots/{shot_id}", delete(delete_screenshot_route))
        .route("/day/{day}", get(day_detail))
        .route("/day-notes/{day}", put(put_day_note))
        .route("/tags", get(get_tags))
        .route("/tags/{category}", put(put_tags))
        .route("/dashboard", get(dashboard_route))
        .route("/news", get(news_feed))
        .route("/news/refresh", post(refresh_news))
        .route("/stats/summary", get(stats_summary))
        .route("/stats/breakdown", get(stats_breakdown))
        .route("/export/trades.csv", get(export_trades))
        .route("/export/report.csv", get(export_report))
        .route("/insights", get(insights))
        .route("/behavior", get(behavior))
        .route("/montecarlo", get(montecarlo_route))
        .route("/calendar", get(calendar))
        .route("/instruments", get(instruments))
        .route("/instruments/{symbol}", get(instrument))
        .route("/ai-reports", get(list_ai_reports))
        .route("/ai-reports/{report_id}", get(get_ai_report).delete(delete_ai_report))
}

pub fn router(cfg: Config) -> Router {
    let dist = cfg.web_dist.clone();
    let assets = dist.join("assets");
    let state = AppState { cfg: Arc::new(cfg) };
    let app = Router::new()
        .nest("/api", api_routes())
        .nest_service("/screenshots", ServeDir::new(state.cfg.screenshots_dir()))
        .fallback(spa)
        .layer(DefaultBodyLimit::max(16 * 1024 * 1024))
        .layer(TraceLayer::new_for_http())
        .with_state(state);
    if assets.is_dir() {
        app.nest_service("/assets", ServeDir::new(assets))
    } else {
        app
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_snapshot_name_cannot_leave_the_folder() {
        assert_eq!(snapshot_name(r"C:\tmp\EURUSD-2026-11-27.png"), "EURUSD-2026-11-27.png");
        assert_eq!(snapshot_name("../../etc/passwd"), "passwd");
        assert_eq!(snapshot_name(".."), "chart.png");
        assert_eq!(snapshot_name("a b.png"), "a_b.png");
    }

    #[test]
    fn a_second_snapshot_gets_a_new_name() {
        let dir = std::env::temp_dir().join(format!("tj-snapshot-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = free_path(&dir, "chart.png");
        assert_eq!(first, dir.join("chart.png"));
        std::fs::write(&first, b"x").unwrap();
        assert_eq!(free_path(&dir, "chart.png"), dir.join("chart-2.png"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn csv_quotes_only_when_needed() {
        assert_eq!(csv_cell("plain"), "plain");
        assert_eq!(csv_cell("a,b"), "\"a,b\"");
        assert_eq!(csv_cell("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_cell("two\nlines"), "\"two\nlines\"");
        assert_eq!(
            csv_line(&["a".into(), "b,c".into()]),
            "a,\"b,c\"\r\n"
        );
    }

    #[test]
    fn timeframe_names_sort_by_length() {
        assert_eq!(period_seconds("M1"), 60);
        assert_eq!(period_seconds("M15"), 900);
        assert_eq!(period_seconds("H1"), 3600);
        assert_eq!(period_seconds("H4"), 14_400);
        assert_eq!(period_seconds("D1"), 86_400);
        assert_eq!(period_seconds("W1"), 604_800);
        assert_eq!(period_seconds("?"), 0);
        assert_eq!(period_seconds(""), 0);
        assert!(period_seconds("M5") < period_seconds("M15"));
        assert!(period_seconds("M15") < period_seconds("H1"));
    }

    #[test]
    fn csv_fields_flatten_arrays_and_keep_empty_values() {
        assert_eq!(csv_field(&Value::Null), "");
        assert_eq!(csv_field(&json!(["Calm", "FOMO"])), "Calm; FOMO");
        assert_eq!(csv_field(&json!(12.5)), "12.5");
    }
}
