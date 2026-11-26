//! Importing trades from a CSV exported by another broker.
//!
//! No mapping UI: headers are matched by aliases, and rows land as manual
//! trades, so they can be edited or deleted like any other manual trade.

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension};

use crate::instruments::canonical_symbol;
use crate::trades::{
    find_symbol_spec, get_tz, log_manual_trade, normalise_direction, parse_local_datetime, ManualTrade,
};
use crate::util::db_dt;

/// Header names accepted for each field, compared after lowercasing and
/// dropping everything that is not a letter or digit.
const ALIASES: &[(&str, &[&str])] = &[
    ("symbol", &["symbol", "instrument", "pair", "ticker", "asset", "market", "contract"]),
    ("direction", &["direction", "side", "type", "action"]),
    (
        "entry_price",
        &[
            "entry",
            "entryprice",
            "openprice",
            "openrate",
            "avgprice",
            "averageprice",
            "fillprice",
            "executionprice",
            "price",
        ],
    ),
    ("exit_price", &["exit", "exitprice", "closeprice", "closingprice", "exitrate"]),
    ("volume", &["volume", "lots", "lot", "size", "quantity", "qty", "amount", "units"]),
    (
        "open_time",
        &["opentime", "opendate", "opened", "entrytime", "entrydate", "datetime", "date", "time"],
    ),
    ("close_time", &["closetime", "closedate", "closed", "exittime", "exitdate"]),
    ("stop_loss", &["stop", "stoploss", "sl"]),
    ("take_profit", &["takeprofit", "tp"]),
    (
        "pnl",
        &[
            "pnl",
            "profit",
            "netpnl",
            "netprofit",
            "realizedpnl",
            "realisedpnl",
            "result",
            "grosspnl",
            "pl",
        ],
    ),
    ("commission", &["commission", "fee", "fees"]),
];

const MAX_ERRORS: usize = 10;

#[derive(Debug, Default, PartialEq)]
pub struct ImportResult {
    pub imported: usize,
    pub skipped: usize,
    pub errors: Vec<String>,
}

pub fn import_trades(conn: &Connection, text: &str) -> Result<ImportResult, String> {
    let rows = parse_csv(text);
    if rows.is_empty() {
        return Err("The file is empty.".into());
    }
    let columns = map_columns(&rows[0]);
    for field in ["symbol", "direction", "entry_price"] {
        if !columns.contains_key(field) {
            let found: Vec<&str> = rows[0].iter().map(|h| h.trim()).filter(|h| !h.is_empty()).collect();
            return Err(format!(
                "CSV needs a {field} column; found: {}",
                if found.is_empty() { "nothing".to_string() } else { found.join(", ") }
            ));
        }
    }

    let tz = get_tz(conn);
    let mut result = ImportResult::default();
    for (index, row) in rows.iter().enumerate().skip(1) {
        let cell = |field: &str| {
            columns
                .get(field)
                .and_then(|idx| row.get(*idx))
                .map(|value| value.trim())
                .unwrap_or("")
        };
        let parsed = (|| -> Result<ManualTrade, String> {
            if cell("symbol").is_empty() {
                return Err("symbol is empty".into());
            }
            if cell("direction").is_empty() {
                return Err("direction is empty".into());
            }
            let entry_price = number(cell("entry_price"))
                .ok_or_else(|| format!("entry price '{}' is not a number", cell("entry_price")))?;
            let open_time = time(cell("open_time"));
            let close_time = time(cell("close_time"));
            if open_time.is_none() && close_time.is_none() {
                return Err("open or close time is required".into());
            }
            Ok(ManualTrade {
                symbol: cell("symbol").to_string(),
                direction: cell("direction").to_string(),
                entry_price,
                exit_price: number(cell("exit_price")),
                volume: number(cell("volume")),
                open_time,
                close_time,
                stop_loss: number(cell("stop_loss")),
                take_profit: number(cell("take_profit")),
                pnl: number(cell("pnl")),
                commission: number(cell("commission")).unwrap_or(0.0),
            })
        })();
        let input = match parsed {
            Ok(input) => input,
            Err(err) => {
                fail(&mut result, index + 1, err);
                continue;
            }
        };
        // A closed row without a money result would land as 0 P&L unless the
        // symbol's tick value lets us derive it.
        if input.pnl.is_none() && input.exit_price.is_some() {
            let can_estimate = input.volume.unwrap_or(0.0) != 0.0
                && find_symbol_spec(conn, &canonical_symbol(&input.symbol))
                    .is_some_and(|s| s.tick_size.is_some() && s.tick_value.is_some());
            if !can_estimate {
                fail(
                    &mut result,
                    index + 1,
                    format!(
                        "add a P&L column - it cannot be estimated for {}",
                        input.symbol
                    ),
                );
                continue;
            }
        }
        if is_duplicate(conn, &input, tz) {
            result.skipped += 1;
            continue;
        }
        match log_manual_trade(conn, &input) {
            Ok(_) => result.imported += 1,
            Err(err) => fail(&mut result, index + 1, err),
        }
    }
    Ok(result)
}

fn fail(result: &mut ImportResult, row: usize, err: String) {
    result.skipped += 1;
    if result.errors.len() < MAX_ERRORS {
        result.errors.push(format!("row {row}: {err}"));
    }
}

/// Same instrument, side, open time and entry: importing the same file twice
/// must not double the journal.
fn is_duplicate(conn: &Connection, input: &ManualTrade, tz: chrono_tz::Tz) -> bool {
    let (Ok(side), Some(opened)) = (
        normalise_direction(&input.direction),
        parse_local_datetime(input.open_time.as_deref(), tz),
    ) else {
        return false;
    };
    conn.query_row(
        "SELECT id FROM trades WHERE instrument = ?1 AND direction = ?2 AND open_time = ?3
            AND ABS(entry_price - ?4) < 0.0000001 LIMIT 1",
        rusqlite::params![canonical_symbol(&input.symbol), side, db_dt(&opened), input.entry_price],
        |r| r.get::<_, i64>(0),
    )
    .optional()
    .ok()
    .flatten()
    .is_some()
}

/// RFC 4180 with quoted cells, doubled quotes, embedded newlines and a BOM.
fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut rows = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    cell.push('"');
                }
                '"' => quoted = false,
                _ => cell.push(c),
            }
        } else {
            match c {
                '"' => quoted = true,
                ',' => row.push(std::mem::take(&mut cell)),
                '\r' => {}
                '\n' => {
                    row.push(std::mem::take(&mut cell));
                    rows.push(std::mem::take(&mut row));
                }
                _ => cell.push(c),
            }
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows.retain(|r| !(r.len() == 1 && r[0].trim().is_empty()));
    rows
}

fn map_columns(header: &[String]) -> HashMap<&'static str, usize> {
    let mut map = HashMap::new();
    for (index, name) in header.iter().enumerate() {
        let key: String = name
            .trim()
            .to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect();
        if key.is_empty() {
            continue;
        }
        if let Some((field, _)) = ALIASES.iter().find(|(_, names)| names.contains(&key.as_str())) {
            map.entry(*field).or_insert(index);
        }
    }
    map
}

/// Broker exports mix `1,234.56`, `1.234,56` and `(50.00)`; the rightmost
/// separator is the decimal one.
fn number(raw: &str) -> Option<f64> {
    let mut s: String = raw
        .trim()
        .chars()
        .filter(|c| !matches!(c, ' ' | '\u{00a0}' | '$' | '€' | '£' | '%' | '+'))
        .collect();
    if s.is_empty() {
        return None;
    }
    let negative = s.starts_with('(') && s.ends_with(')');
    if negative {
        s = s[1..s.len() - 1].to_string();
    }
    s = match (s.rfind(','), s.rfind('.')) {
        (Some(comma), Some(dot)) if comma > dot => s.replace('.', "").replace(',', "."),
        (Some(_), Some(_)) => s.replace(',', ""),
        (Some(_), None) => s.replace(',', "."),
        _ => s,
    };
    let value: f64 = s.parse().ok()?;
    Some(if negative { -value } else { value })
}

/// `YYYY.MM.DD`, `DD.MM.YYYY` and space-separated times are common outside
/// ISO exports; the rest goes through `parse_local_datetime`.
fn time(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let bytes = s.as_bytes();
    let normalized = if s.len() >= 10 && s.is_ascii() && bytes[4] == b'.' && bytes[7] == b'.' {
        format!("{}-{}-{}", &s[0..4], &s[5..7], &s[8..])
    } else if s.len() >= 10 && s.is_ascii() && bytes[2] == b'.' && bytes[5] == b'.' {
        format!("{}-{}-{}", &s[6..10], &s[3..5], &s[0..2]) + &s[10..]
    } else {
        s.to_string()
    };
    Some(normalized.replacen(' ', "T", 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("schema.sql")).unwrap();
        conn
    }

    #[test]
    fn parses_quoted_cells() {
        let rows = parse_csv("\u{feff}a,\"b,1\",\"say \"\"hi\"\"\"\r\n2,\"line\nbreak\",3\n");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0], vec!["a", "b,1", "say \"hi\""]);
        assert_eq!(rows[1], vec!["2", "line\nbreak", "3"]);
    }

    #[test]
    fn parses_money_in_both_separator_styles() {
        assert_eq!(number("1,234.56"), Some(1234.56));
        assert_eq!(number("1.234,56"), Some(1234.56));
        assert_eq!(number("$ 1 234,50"), Some(1234.5));
        assert_eq!(number("(50.00)"), Some(-50.0));
        assert_eq!(number("abc"), None);
    }

    #[test]
    fn imports_rows_and_skips_duplicates_and_bad_rows() {
        let conn = conn();
        let csv = "Symbol,Side,Entry Price,Exit Price,Volume,Open Time,Close Time,Profit,Commission\n\
                   EURUSD,Buy,1.1000,1.1050,0.5,2026-01-05 10:00:00,2026-01-05 12:00:00,25,-1\n\
                   XAUUSD,Sell,2400,2390,0.1,2026-01-06 09:00:00,2026-01-06 10:00:00,100,0\n\
                   BAD,nonsense,1,2,0.1,2026-01-07 09:00:00,2026-01-07 10:00:00,5,0\n";
        let first = import_trades(&conn, csv).unwrap();
        assert_eq!((first.imported, first.skipped), (2, 1));
        assert!(first.errors[0].contains("row 4"), "{:?}", first.errors);

        let again = import_trades(&conn, csv).unwrap();
        assert_eq!((again.imported, again.skipped), (0, 3));

        let pnl: f64 = conn
            .query_row("SELECT SUM(net_pnl) FROM trades", [], |r| r.get(0))
            .unwrap();
        assert_eq!(pnl, 124.0);
    }

    #[test]
    fn rejects_a_file_without_required_columns() {
        let conn = conn();
        let err = import_trades(&conn, "foo,bar\n1,2\n").unwrap_err();
        assert!(err.contains("symbol"), "{err}");
    }
}
