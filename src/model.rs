//! Row structs and mappers. The schema matches the Python/SQLAlchemy version.

use chrono::{DateTime, NaiveDate, Utc};
use rusqlite::Row;

use crate::util::parse_dt;

fn dt(row: &Row, name: &str) -> rusqlite::Result<Option<DateTime<Utc>>> {
    let text: Option<String> = row.get(name)?;
    Ok(text.and_then(|s| parse_dt(&s)))
}

fn dt_req(row: &Row, name: &str) -> rusqlite::Result<DateTime<Utc>> {
    Ok(dt(row, name)?.unwrap_or_else(|| DateTime::<Utc>::from_timestamp(0, 0).unwrap()))
}

fn flag(row: &Row, name: &str) -> rusqlite::Result<Option<bool>> {
    let v: Option<i64> = row.get(name)?;
    Ok(v.map(|v| v != 0))
}

fn json_list(row: &Row, name: &str) -> rusqlite::Result<Vec<String>> {
    let text: Option<String> = row.get(name)?;
    Ok(text
        .and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
        .unwrap_or_default())
}

#[derive(Clone, Debug, Default)]
pub struct Journal {
    pub trade_id: i64,
    pub setup: Option<String>,
    pub emotions: Vec<String>,
    pub mistakes: Vec<String>,
    pub notes: Option<String>,
    pub rating: Option<i64>,
    pub followed_plan: Option<bool>,
    pub ai_feedback: Option<String>,
    pub ai_feedback_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug)]
pub struct Trade {
    pub id: i64,
    pub account_id: i64,
    pub source: String,
    pub position_id: Option<i64>,
    pub leg: i64,
    pub symbol: String,
    pub instrument: String,
    pub direction: String,
    pub status: String,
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
    pub sl_source: Option<String>,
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
    pub session: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub journal: Option<Journal>,
}

/// Columns to select for a trade; the journal is LEFT JOINed and aliased.
pub const TRADE_SELECT: &str = "SELECT t.*, \
    j.trade_id AS j_trade_id, j.setup AS j_setup, j.emotions AS j_emotions, j.mistakes AS j_mistakes, \
    j.notes AS j_notes, j.rating AS j_rating, j.followed_plan AS j_followed_plan, \
    j.ai_feedback AS j_ai_feedback, j.ai_feedback_at AS j_ai_feedback_at \
    FROM trades t LEFT JOIN trade_journal j ON j.trade_id = t.id";

pub fn trade_from_row(row: &Row) -> rusqlite::Result<Trade> {
    let journal = match row.get::<_, Option<i64>>("j_trade_id")? {
        Some(trade_id) => Some(Journal {
            trade_id,
            setup: row.get("j_setup")?,
            emotions: json_list(row, "j_emotions")?,
            mistakes: json_list(row, "j_mistakes")?,
            notes: row.get("j_notes")?,
            rating: row.get("j_rating")?,
            followed_plan: flag(row, "j_followed_plan")?,
            ai_feedback: row.get("j_ai_feedback")?,
            ai_feedback_at: dt(row, "j_ai_feedback_at")?,
        }),
        None => None,
    };
    Ok(Trade {
        id: row.get("id")?,
        account_id: row.get("account_id")?,
        source: row.get("source")?,
        position_id: row.get("position_id")?,
        leg: row.get("leg")?,
        symbol: row.get("symbol")?,
        instrument: row.get("instrument")?,
        direction: row.get("direction")?,
        status: row.get("status")?,
        volume: row.get("volume")?,
        open_time: dt_req(row, "open_time")?,
        close_time: dt(row, "close_time")?,
        entry_price: row.get("entry_price")?,
        exit_price: row.get("exit_price")?,
        initial_sl: row.get("initial_sl")?,
        initial_tp: row.get("initial_tp")?,
        final_sl: row.get("final_sl")?,
        final_tp: row.get("final_tp")?,
        risk_sl: row.get("risk_sl")?,
        sl_source: row.get("sl_source")?,
        sl_delay_seconds: row.get("sl_delay_seconds")?,
        close_reason: row.get("close_reason")?,
        commission: row.get("commission")?,
        swap: row.get("swap")?,
        gross_pnl: row.get("gross_pnl")?,
        net_pnl: row.get("net_pnl")?,
        floating_pnl: row.get("floating_pnl")?,
        r_multiple: row.get("r_multiple")?,
        points: row.get("points")?,
        mfe_points: row.get("mfe_points")?,
        mae_points: row.get("mae_points")?,
        holding_seconds: row.get("holding_seconds")?,
        session: row.get("session")?,
        created_at: dt_req(row, "created_at")?,
        updated_at: dt_req(row, "updated_at")?,
        journal,
    })
}

#[derive(Clone, Debug)]
pub struct Account {
    pub id: i64,
    pub source: String,
    pub login: Option<String>,
    pub server: Option<String>,
    pub broker: Option<String>,
    pub name: String,
    pub currency: String,
    pub leverage: Option<i64>,
    pub utc_offset_sec: i64,
    pub margin_mode: Option<String>,
    pub trade_mode: Option<String>,
    pub balance: Option<f64>,
    pub equity: Option<f64>,
    pub ea_seen_at: Option<DateTime<Utc>>,
    pub last_sync_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub kind: Option<String>,
    pub hidden_at: Option<DateTime<Utc>>,
    pub archived_at: Option<DateTime<Utc>>,
    pub challenge: Option<String>,
    pub initial_balance: Option<f64>,
    pub target_pct: Option<f64>,
    pub max_dd_pct: Option<f64>,
    pub daily_dd_pct: Option<f64>,
    pub dd_mode: Option<String>,
    pub consistency_pct: Option<f64>,
    pub min_days: Option<i64>,
    pub phase_started_at: Option<DateTime<Utc>>,
    pub profit_split_pct: Option<f64>,
    pub challenge_cost: Option<f64>,
    pub max_positions: Option<i64>,
    pub news_minutes: Option<i64>,
    pub weekend_rule: Option<bool>,
}

impl Account {
    pub fn from_row(row: &Row) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get("id")?,
            source: row.get("source")?,
            login: row.get("login")?,
            server: row.get("server")?,
            broker: row.get("broker")?,
            name: row.get("name")?,
            currency: row.get("currency")?,
            leverage: row.get("leverage")?,
            utc_offset_sec: row.get("utc_offset_sec")?,
            margin_mode: row.get("margin_mode")?,
            trade_mode: row.get("trade_mode")?,
            balance: row.get("balance")?,
            equity: row.get("equity")?,
            ea_seen_at: dt(row, "ea_seen_at")?,
            last_sync_at: dt(row, "last_sync_at")?,
            created_at: dt_req(row, "created_at")?,
            kind: row.get("kind")?,
            hidden_at: dt(row, "hidden_at")?,
            archived_at: dt(row, "archived_at")?,
            challenge: row.get("challenge")?,
            initial_balance: row.get("initial_balance")?,
            target_pct: row.get("target_pct")?,
            max_dd_pct: row.get("max_dd_pct")?,
            daily_dd_pct: row.get("daily_dd_pct")?,
            dd_mode: row.get("dd_mode")?,
            consistency_pct: row.get("consistency_pct")?,
            min_days: row.get("min_days")?,
            phase_started_at: dt(row, "phase_started_at")?,
            profit_split_pct: row.get("profit_split_pct")?,
            challenge_cost: row.get("challenge_cost")?,
            max_positions: row.get("max_positions")?,
            news_minutes: row.get("news_minutes")?,
            weekend_rule: row.get("weekend_rule")?,
        })
    }
}

#[derive(Clone, Debug)]
pub struct Symbol {
    pub id: i64,
    pub account_id: i64,
    pub symbol: String,
    pub canonical: String,
    pub description: Option<String>,
    pub digits: Option<i64>,
    pub point: Option<f64>,
    pub tick_size: Option<f64>,
    pub tick_value: Option<f64>,
    pub contract_size: Option<f64>,
    pub base_ccy: Option<String>,
    pub profit_ccy: Option<String>,
    pub asset_class: Option<String>,
}

impl Symbol {
    pub fn from_row(row: &Row) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get("id")?,
            account_id: row.get("account_id")?,
            symbol: row.get("symbol")?,
            canonical: row.get("canonical")?,
            description: row.get("description")?,
            digits: row.get("digits")?,
            point: row.get("point")?,
            tick_size: row.get("tick_size")?,
            tick_value: row.get("tick_value")?,
            contract_size: row.get("contract_size")?,
            base_ccy: row.get("base_ccy")?,
            profit_ccy: row.get("profit_ccy")?,
            asset_class: row.get("asset_class")?,
        })
    }
}

#[derive(Clone, Debug)]
pub struct Deal {
    pub id: i64,
    pub account_id: i64,
    pub ticket: i64,
    pub order: Option<i64>,
    pub position_id: Option<i64>,
    pub time: DateTime<Utc>,
    pub time_msc: i64,
    pub r#type: String,
    pub entry: String,
    pub symbol: Option<String>,
    pub volume: f64,
    pub price: f64,
    pub sl: Option<f64>,
    pub tp: Option<f64>,
    pub commission: f64,
    pub fee: f64,
    pub swap: f64,
    pub profit: f64,
    pub reason: Option<String>,
    pub magic: Option<i64>,
    pub comment: Option<String>,
}

impl Deal {
    pub fn from_row(row: &Row) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get("id")?,
            account_id: row.get("account_id")?,
            ticket: row.get("ticket")?,
            order: row.get("order")?,
            position_id: row.get("position_id")?,
            time: dt_req(row, "time")?,
            time_msc: row.get("time_msc")?,
            r#type: row.get("type")?,
            entry: row.get("entry")?,
            symbol: row.get("symbol")?,
            volume: row.get("volume")?,
            price: row.get("price")?,
            sl: row.get("sl")?,
            tp: row.get("tp")?,
            commission: row.get("commission")?,
            fee: row.get("fee")?,
            swap: row.get("swap")?,
            profit: row.get("profit")?,
            reason: row.get("reason")?,
            magic: row.get("magic")?,
            comment: row.get("comment")?,
        })
    }
}

#[derive(Clone, Debug)]
pub struct Screenshot {
    pub id: i64,
    pub trade_id: i64,
    pub filename: String,
    pub caption: Option<String>,
    pub created_at: DateTime<Utc>,
}

impl Screenshot {
    pub fn from_row(row: &Row) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get("id")?,
            trade_id: row.get("trade_id")?,
            filename: row.get("filename")?,
            caption: row.get("caption")?,
            created_at: dt_req(row, "created_at")?,
        })
    }
}

#[derive(Clone, Debug)]
pub struct DayNote {
    pub id: i64,
    pub date: NaiveDate,
    pub pre_session_plan: Option<String>,
    pub post_session_review: Option<String>,
    pub mood: Option<String>,
    pub rules_followed: Option<bool>,
}

impl DayNote {
    pub fn from_row(row: &Row) -> rusqlite::Result<Self> {
        let date: String = row.get("date")?;
        Ok(Self {
            id: row.get("id")?,
            date: NaiveDate::parse_from_str(&date, "%Y-%m-%d")
                .unwrap_or_else(|_| NaiveDate::from_ymd_opt(1970, 1, 1).unwrap()),
            pre_session_plan: row.get("pre_session_plan")?,
            post_session_review: row.get("post_session_review")?,
            mood: row.get("mood")?,
            rules_followed: flag(row, "rules_followed")?,
        })
    }
}

#[derive(Clone, Debug)]
pub struct AIReport {
    pub id: i64,
    pub created_at: DateTime<Utc>,
    pub kind: String,
    pub symbol: Option<String>,
    pub period_start: Option<NaiveDate>,
    pub period_end: Option<NaiveDate>,
    pub title: String,
    pub summary: String,
    pub content: serde_json::Value,
    pub source: String,
}

impl AIReport {
    pub fn from_row(row: &Row) -> rusqlite::Result<Self> {
        let date = |name: &str| -> rusqlite::Result<Option<NaiveDate>> {
            let text: Option<String> = row.get(name)?;
            Ok(text.and_then(|s| NaiveDate::parse_from_str(&s, "%Y-%m-%d").ok()))
        };
        let content: String = row.get("content")?;
        Ok(Self {
            id: row.get("id")?,
            created_at: dt_req(row, "created_at")?,
            kind: row.get("kind")?,
            symbol: row.get("symbol")?,
            period_start: date("period_start")?,
            period_end: date("period_end")?,
            title: row.get("title")?,
            summary: row.get("summary")?,
            content: serde_json::from_str(&content).unwrap_or(serde_json::Value::Null),
            source: row.get("source")?,
        })
    }
}

#[derive(Clone, Debug)]
pub struct CashFlow {
    pub id: i64,
    pub account_id: i64,
    pub ticket: i64,
    pub time: DateTime<Utc>,
    pub amount: f64,
    pub r#type: String,
    pub comment: Option<String>,
}

impl CashFlow {
    pub fn from_row(row: &Row) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get("id")?,
            account_id: row.get("account_id")?,
            ticket: row.get("ticket")?,
            time: dt_req(row, "time")?,
            amount: row.get("amount")?,
            r#type: row.get("type")?,
            comment: row.get("comment")?,
        })
    }
}
