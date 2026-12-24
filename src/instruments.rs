//! Symbol naming, asset classes and broker time conversion.

use chrono::{DateTime, Duration, NaiveDateTime, Utc};
use chrono_tz::America::New_York;

use crate::util::local_to_utc;

const CURRENCIES: [&str; 22] = [
    "USD", "EUR", "GBP", "JPY", "CHF", "AUD", "NZD", "CAD", "SEK", "NOK", "DKK", "PLN", "CZK", "HUF",
    "TRY", "ZAR", "MXN", "SGD", "HKD", "CNH", "RUB", "ILS",
];

/// Strip broker decorations: EURUSD.m, EURUSDm, XAUUSD+, #US30, US30.cash -> bare name.
pub fn canonical_symbol(symbol: &str) -> String {
    let mut s = symbol.trim().trim_start_matches('#');
    if let Some(idx) = s.find(['.', '-', '_', '+', '!', '#', '$']) {
        s = &s[..idx];
    }
    if s.is_empty() {
        s = symbol.trim().trim_start_matches('#');
    }
    // `^([A-Z0-9]{3,})[a-z]+$`: drop a lowercase broker suffix.
    let lower = if s.is_ascii() {
        s.chars().rev().take_while(|c| c.is_ascii_lowercase()).count()
    } else {
        0
    };
    if lower > 0 {
        let prefix = &s[..s.len() - lower];
        if prefix.len() >= 3 && prefix.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) {
            s = prefix;
        }
    }
    s.to_uppercase()
}

pub fn asset_class(symbol: &str, path: Option<&str>) -> String {
    let p = path.unwrap_or("").to_lowercase();
    for (needle, class) in [
        ("crypto", "crypto"),
        ("metal", "metals"),
        ("forex", "forex"),
        ("fx", "forex"),
        ("indic", "indices"),
        ("index", "indices"),
        ("energ", "commodities"),
        ("commod", "commodities"),
        ("stock", "stocks"),
        ("share", "stocks"),
        ("equit", "stocks"),
    ] {
        if p.contains(needle) {
            return class.to_string();
        }
    }
    let s = canonical_symbol(symbol);
    if ["XAU", "XAG", "XPT", "XPD", "GOLD", "SILVER"].iter().any(|p| s.starts_with(p)) {
        return "metals".into();
    }
    if ["BTC", "ETH", "LTC", "XRP", "SOL", "ADA", "DOGE", "BNB"].iter().any(|p| s.starts_with(p)) {
        return "crypto".into();
    }
    if s.is_ascii() && s.len() == 6 && CURRENCIES.contains(&&s[..3]) && CURRENCIES.contains(&&s[3..]) {
        return "forex".into();
    }
    if ["US30", "US100", "US500", "NAS", "SPX", "DJ", "GER", "DAX", "UK100", "JP225", "HK50"]
        .iter()
        .any(|k| s.contains(k))
    {
        return "indices".into();
    }
    if ["OIL", "WTI", "BRENT", "NGAS", "USOIL", "UKOIL"].iter().any(|k| s.contains(k)) {
        return "commodities".into();
    }
    "other".into()
}

/// Convert an MT5 server timestamp (server wall clock as epoch) to aware UTC.
///
/// Most retail brokers run on "New York close" time: UTC+2 in winter, UTC+3 while
/// the US is on daylight saving time. When the broker's current offset is +2 or +3
/// and mode is "auto", history is converted with that rule so DST periods line up;
/// otherwise the current offset is applied to every timestamp.
pub fn server_ms_to_utc(server_ms: i64, current_offset_sec: i64, mode: &str) -> DateTime<Utc> {
    let naive: NaiveDateTime = DateTime::from_timestamp_millis(server_ms)
        .map(|d| d.naive_utc())
        .unwrap_or_default();
    if mode == "auto" && (current_offset_sec == 7200 || current_offset_sec == 10800) {
        return local_to_utc(New_York, naive - Duration::hours(7));
    }
    (naive - Duration::seconds(current_offset_sec)).and_utc()
}

/// Currencies whose news moves this instrument: the base and profit
/// currencies reported by the EA, or the two halves of a six-letter pair.
///
/// shortcut: indices, metals and commodities without a symbols row fall back to USD; add a map if a non-USD index must match its own news.
pub fn news_currencies(symbol: &str, base: Option<&str>, profit: Option<&str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for code in [base, profit].into_iter().flatten() {
        let code = code.trim().to_uppercase();
        if CURRENCIES.contains(&code.as_str()) && !out.contains(&code) {
            out.push(code);
        }
    }
    if out.is_empty() {
        let s = canonical_symbol(symbol);
        if s.len() >= 6 && s.is_ascii() {
            for code in [&s[..3], &s[3..6]] {
                if CURRENCIES.contains(&code) && !out.iter().any(|c| c == code) {
                    out.push(code.to_string());
                }
            }
        }
    }
    if out.is_empty() && asset_class(symbol, None) != "other" {
        out.push("USD".into());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_names() {
        assert_eq!(canonical_symbol("EURUSD.m"), "EURUSD");
        assert_eq!(canonical_symbol("EURUSDm"), "EURUSD");
        assert_eq!(canonical_symbol("XAUUSD+"), "XAUUSD");
        assert_eq!(canonical_symbol("#US30"), "US30");
        assert_eq!(canonical_symbol("US30.cash"), "US30");
        assert_eq!(canonical_symbol("eurusd"), "EURUSD");
    }

    #[test]
    fn classes() {
        assert_eq!(asset_class("EURUSD", None), "forex");
        assert_eq!(asset_class("XAUUSD", None), "metals");
        assert_eq!(asset_class("BTCUSD", None), "crypto");
        assert_eq!(asset_class("US500", None), "indices");
        assert_eq!(asset_class("WTI", None), "commodities");
        assert_eq!(asset_class("FOO", None), "other");
    }

    #[test]
    fn news_currencies_follow_the_instrument() {
        assert_eq!(news_currencies("EURUSD", Some("EUR"), Some("USD")), ["EUR", "USD"]);
        assert_eq!(news_currencies("EURJPY.m", None, None), ["EUR", "JPY"]);
        assert_eq!(news_currencies("XAUUSD", Some("XAU"), Some("USD")), ["USD"]);
        assert_eq!(news_currencies("NAS100", None, None), ["USD"]);
        assert!(news_currencies("FOO", None, None).is_empty());
    }
}
