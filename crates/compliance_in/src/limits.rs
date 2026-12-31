//! Limits of the GST rules by date, and the unit codes of the GST network. Data files, not code.
use bos_domain::Date;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::LazyLock;

#[derive(Debug, Clone, Deserialize)]
pub struct Limit {
    pub key: String,
    pub value: i64,
    pub from: Date,
    pub to: Option<Date>,
    pub source: String,
}

#[derive(Deserialize)]
struct Limits {
    limits: Vec<Limit>,
}

pub static LIMITS: LazyLock<Vec<Limit>> = LazyLock::new(|| {
    let l: Limits =
        serde_json::from_str(include_str!("../data/gst_limits.json")).expect("gst_limits.json");
    l.limits
});

/// The value that was in force on a day. None before the rule existed.
pub fn limit(key: &str, on: Date) -> Option<i64> {
    LIMITS
        .iter()
        .find(|l| l.key == key && l.from <= on && l.to.is_none_or(|t| on <= t))
        .map(|l| l.value)
}

/// Last day on which a credit note for a sale still lowers the tax. The yearly return may end it earlier.
pub fn credit_note_until(sale: Date) -> Date {
    let end = sale.fy_end();
    limit("credit_note_last_day", end)
        .and_then(|v| Date::new(end.year(), (v / 100) as u8, (v % 100) as u8))
        .unwrap_or(end)
}

#[derive(Deserialize)]
struct Units {
    codes: Vec<String>,
    words: BTreeMap<String, String>,
}

static UNITS: LazyLock<Units> =
    LazyLock::new(|| serde_json::from_str(include_str!("../data/uqc.json")).expect("uqc.json"));

/// Unit code of the GST network for a unit as the shop writes it. Unknown units are "OTH", others.
pub fn uqc(unit: &str) -> &'static str {
    let u = unit.trim().trim_end_matches('.').to_lowercase();
    let code = UNITS.words.get(&u);
    let known = |c: &&String| c.eq_ignore_ascii_case(&u);
    code.or_else(|| UNITS.codes.iter().find(known))
        .map_or("OTH", |c| c.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_follow_the_date() {
        let on = |key, d: &str| limit(key, d.parse().unwrap());
        assert_eq!(on("b2c_large", "2024-07-31"), Some(25_000_000));
        assert_eq!(on("b2c_large", "2024-08-01"), Some(10_000_000));
        assert_eq!(on("einvoice_version", "2026-12-31"), Some(11));
        assert_eq!(on("einvoice_version", "2027-01-01"), Some(12));
        assert_eq!(on("hsn_split", "2025-04-30"), None);
        for (a, b) in LIMITS.iter().zip(LIMITS.iter().skip(1)) {
            if a.key == b.key {
                assert_eq!(a.to.unwrap().add_days(1), b.from, "{}", a.key);
            }
            assert!(!a.source.is_empty());
        }
    }

    #[test]
    fn last_day_for_a_credit_note() {
        for (sale, last) in [
            ("2026-04-01", "2027-11-30"),
            ("2027-03-31", "2027-11-30"),
            ("2027-04-01", "2028-11-30"),
        ] {
            assert_eq!(credit_note_until(sale.parse().unwrap()).to_string(), last);
        }
    }

    #[test]
    fn units() {
        for (unit, code) in [
            ("pcs", "PCS"),
            ("Strip", "PAC"),
            ("KGS", "KGS"),
            ("tab", "TBS"),
            ("पुड़िया", "OTH"),
        ] {
            assert_eq!(uqc(unit), code);
        }
        for c in UNITS.words.values() {
            assert!(UNITS.codes.contains(c), "{c}");
        }
    }
}
