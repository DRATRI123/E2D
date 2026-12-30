//! Indian number formats.
use crate::{Paise, Qty};

fn group(mut n: u64) -> String {
    let mut out = format!("{}", n % 1000);
    n /= 1000;
    if n > 0 {
        out = format!("{:0>3}", out);
    }
    while n > 0 {
        let part = n % 100;
        n /= 100;
        out = if n > 0 {
            format!("{part:02},{out}")
        } else {
            format!("{part},{out}")
        };
    }
    out
}

/// 1,00,000.00 (no currency sign).
pub fn money(p: Paise) -> String {
    let a = p.unsigned_abs();
    format!(
        "{}{}.{:02}",
        if p < 0 { "-" } else { "" },
        group(a / 100),
        a % 100
    )
}

/// 2, 1.5, 0.125: no trailing zeros.
pub fn quantity(q: Qty) -> String {
    let a = q.0.unsigned_abs();
    let s = format!(
        "{}{}.{:03}",
        if q.0 < 0 { "-" } else { "" },
        group(a / 1000),
        a % 1000
    );
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Basis points as a percentage: 500 → "5", 250 → "2.5".
pub fn percent(bp: i64) -> String {
    format!("{}.{:02}", bp / 100, bp % 100)
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indian_grouping() {
        assert_eq!(money(0), "0.00");
        assert_eq!(money(99_999), "999.99");
        assert_eq!(money(100_000), "1,000.00");
        assert_eq!(money(10_000_000), "1,00,000.00");
        assert_eq!(money(-1_234_567_890), "-1,23,45,678.90");
        assert_eq!(money(10_050_000_000), "10,05,00,000.00");
        assert_eq!(quantity(Qty(1_000)), "1");
        assert_eq!(quantity(Qty(100_000)), "100");
        assert_eq!(quantity(Qty(1_250)), "1.25");
        assert_eq!(percent(500), "5");
        assert_eq!(percent(25), "0.25");
        assert_eq!(percent(1000), "10");
    }
}
