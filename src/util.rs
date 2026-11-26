//! Small shared helpers: storage datetimes, Python-compatible rounding and formatting.

use chrono::{DateTime, LocalResult, NaiveDate, NaiveDateTime, Offset, TimeZone, Timelike, Utc};
use chrono_tz::Tz;

pub fn now() -> DateTime<Utc> {
    Utc::now()
}

/// SQLAlchemy stores naive UTC as `YYYY-MM-DD HH:MM:SS.ffffff`.
pub fn db_dt(dt: &DateTime<Utc>) -> String {
    dt.naive_utc().format("%Y-%m-%d %H:%M:%S%.6f").to_string()
}

pub fn db_dt_opt(dt: Option<DateTime<Utc>>) -> Option<String> {
    dt.map(|d| db_dt(&d))
}

pub fn db_date(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

/// Tolerant reader for the formats either implementation may have written.
pub fn parse_dt(s: &str) -> Option<DateTime<Utc>> {
    let s = s.trim();
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return Some(dt.with_timezone(&Utc));
    }
    if let Ok(dt) = NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S%.f") {
        return Some(dt.and_utc());
    }
    if let Ok(dt) = NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f") {
        return Some(dt.and_utc());
    }
    if let Ok(d) = NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        return d.and_hms_opt(0, 0, 0).map(|d| d.and_utc());
    }
    None
}

/// Python's `dt.astimezone(tz).isoformat()`.
pub fn iso(dt: DateTime<Utc>, tz: Tz) -> String {
    let local = dt.with_timezone(&tz);
    if local.nanosecond() == 0 {
        local.format("%Y-%m-%dT%H:%M:%S%:z").to_string()
    } else {
        local.format("%Y-%m-%dT%H:%M:%S%.6f%:z").to_string()
    }
}

pub fn iso_opt(dt: Option<DateTime<Utc>>, tz: Tz) -> Option<String> {
    dt.map(|d| iso(d, tz))
}

/// Python `datetime.isoformat()` for an aware UTC datetime.
pub fn iso_utc(dt: DateTime<Utc>) -> String {
    if dt.nanosecond() == 0 {
        dt.format("%Y-%m-%dT%H:%M:%S+00:00").to_string()
    } else {
        dt.format("%Y-%m-%dT%H:%M:%S%.6f+00:00").to_string()
    }
}

pub fn tz_of(name: &str) -> Tz {
    name.parse::<Tz>().unwrap_or(chrono_tz::UTC)
}

pub fn local_date(dt: DateTime<Utc>, tz: Tz) -> NaiveDate {
    dt.with_timezone(&tz).date_naive()
}

/// A wall-clock time in `tz` as UTC. Ambiguous times take the earlier offset and a
/// time inside a spring-forward gap keeps the offset from before it, like Python's fold=0.
pub fn local_to_utc(tz: Tz, naive: NaiveDateTime) -> DateTime<Utc> {
    match tz.from_local_datetime(&naive) {
        LocalResult::Single(dt) => dt.with_timezone(&Utc),
        LocalResult::Ambiguous(a, _) => a.with_timezone(&Utc),
        LocalResult::None => {
            let probe = naive - chrono::Duration::hours(1);
            let offset = tz
                .offset_from_local_datetime(&probe)
                .earliest()
                .map(|d| d.fix().local_minus_utc())
                .unwrap_or(0);
            (naive - chrono::Duration::seconds(offset as i64)).and_utc()
        }
    }
}

pub fn local_midnight(date: NaiveDate, tz: Tz) -> DateTime<Utc> {
    local_to_utc(tz, date.and_hms_opt(0, 0, 0).unwrap())
}

pub fn today(tz: Tz) -> NaiveDate {
    Utc::now().with_timezone(&tz).date_naive()
}

/// Python `round(x, n)`: rounds the exact binary value, ties to even.
pub fn round_n(x: f64, n: usize) -> f64 {
    format!("{:.*}", n, x).parse().unwrap_or(x)
}

pub fn round_opt(x: Option<f64>, n: usize) -> Option<f64> {
    x.map(|v| round_n(v, n))
}

fn group_thousands(int_part: &str) -> String {
    let (sign, digits) = match int_part.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", int_part),
    };
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    format!("{sign}{out}")
}

/// `f"{x:,.2f}"`
pub fn fmt_num(x: f64, decimals: usize) -> String {
    let s = format!("{:.*}", decimals, x);
    match s.split_once('.') {
        Some((int, frac)) => format!("{}.{}", group_thousands(int), frac),
        None => group_thousands(&s),
    }
}

/// Behaviour flag money: `+1,234.56` / `-1,234.56`.
pub fn fmt_money(x: f64) -> String {
    let sign = if x < 0.0 { "-" } else { "+" };
    format!("{sign}{}", fmt_num(x.abs(), 2))
}

/// Insight money: `+1,234` / `−1,234` (U+2212 like the Python source).
pub fn fmt_signed0(x: f64) -> String {
    let sign = if x < 0.0 { "\u{2212}" } else { "+" };
    format!("{sign}{}", fmt_num(x.abs(), 0))
}

pub fn fmt_pct(x: Option<f64>) -> String {
    match x {
        Some(v) => format!("{:.0}%", v * 100.0),
        None => "n/a".to_string(),
    }
}

pub fn median(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut v = values.to_vec();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    }
}

pub fn fmean(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        None
    } else {
        Some(values.iter().sum::<f64>() / values.len() as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn python_rounding_and_money() {
        assert_eq!(round_n(2.675, 2), 2.67);
        assert_eq!(round_n(2.5, 0), 2.0);
        assert_eq!(round_n(3.5, 0), 4.0);
        assert_eq!(fmt_money(-1234.5), "-1,234.50");
        assert_eq!(fmt_signed0(-1234.5), "\u{2212}1,234");
        assert_eq!(fmt_pct(Some(0.416)), "42%");
    }
}
