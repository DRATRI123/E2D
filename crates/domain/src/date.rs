//! A plain calendar date (no time, no zone) and the Indian financial year.
use serde::{Deserialize, Serialize};
use std::{fmt, str::FromStr};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Date {
    y: i32,
    m: u8,
    d: u8,
}

impl Date {
    pub fn new(y: i32, m: u8, d: u8) -> Option<Self> {
        let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
        let last = match m {
            4 | 6 | 9 | 11 => 30,
            2 => 28 + leap as u8,
            1..=12 => 31,
            _ => return None,
        };
        ((1900..=9999).contains(&y) && (1..=last).contains(&d)).then_some(Self { y, m, d })
    }

    /// Local calendar date of a UTC instant, for a fixed offset (India is +330 minutes).
    pub fn from_utc_ms(ms: i64, offset_minutes: i32) -> Self {
        Self::from_days((ms + offset_minutes as i64 * 60_000).div_euclid(86_400_000))
    }

    /// Days since 1970-01-01 (algorithm: H. Hinnant, "civil_from_days").
    pub fn days(self) -> i64 {
        let y = self.y as i64 - (self.m <= 2) as i64;
        let era = y.div_euclid(400);
        let yoe = y.rem_euclid(400);
        let doy = (153 * ((self.m as i64 + 9) % 12) + 2) / 5 + self.d as i64 - 1;
        era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
    }

    pub fn from_days(days: i64) -> Self {
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let y = yoe + era * 400 + (m <= 2) as i64;
        Self {
            y: y as i32,
            m: m as u8,
            d: (doy - (153 * mp + 2) / 5 + 1) as u8,
        }
    }

    pub fn add_days(self, n: i64) -> Self {
        Self::from_days(self.days() + n)
    }

    /// First calendar year of the financial year (1 April to 31 March).
    pub fn fy_start_year(self) -> i32 {
        if self.m >= 4 { self.y } else { self.y - 1 }
    }

    /// 1 April of the financial year of this date.
    pub fn fy_start(self) -> Self {
        Self {
            y: self.fy_start_year(),
            m: 4,
            d: 1,
        }
    }

    /// 31 March of the financial year of this date.
    pub fn fy_end(self) -> Self {
        Self {
            y: self.fy_start_year() + 1,
            m: 3,
            d: 31,
        }
    }

    pub fn year(self) -> i32 {
        self.y
    }
    pub fn month(self) -> u8 {
        self.m
    }

    pub fn month_start(self) -> Self {
        Self { d: 1, ..self }
    }
    pub fn month_end(self) -> Self {
        (28..=31)
            .rev()
            .find_map(|d| Self::new(self.y, self.m, d))
            .unwrap_or(self)
    }

    /// UTC time at which this day begins, for a fixed offset.
    pub fn start_ms(self, offset_minutes: i32) -> i64 {
        self.days() * 86_400_000 - offset_minutes as i64 * 60_000
    }

    /// "26-27" for any date from 1 April 2026 to 31 March 2027.
    pub fn fy_label(self) -> String {
        let y = self.fy_start_year();
        format!("{:02}-{:02}", y % 100, (y + 1) % 100)
    }

    /// dd-mm-yyyy, as used on Indian bills.
    pub fn indian(self) -> String {
        format!("{:02}-{:02}-{}", self.d, self.m, self.y)
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.y, self.m, self.d)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("not a valid date: {0}")]
pub struct BadDate(pub String);

impl FromStr for Date {
    type Err = BadDate;
    fn from_str(s: &str) -> Result<Self, BadDate> {
        let bad = || BadDate(s.to_string());
        if s.len() != 10 {
            return Err(bad());
        }
        let mut it = s.split('-');
        let mut next = || it.next().ok_or_else(bad);
        let y = next()?.parse().map_err(|_| bad())?;
        let m = next()?.parse().map_err(|_| bad())?;
        let d = next()?.parse().map_err(|_| bad())?;
        Date::new(y, m, d).ok_or_else(bad)
    }
}

impl TryFrom<String> for Date {
    type Error = BadDate;
    fn try_from(s: String) -> Result<Self, BadDate> {
        s.parse()
    }
}

impl From<Date> for String {
    fn from(d: Date) -> String {
        d.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_every_day_for_two_centuries() {
        let mut d = Date::new(1900, 1, 1).unwrap();
        for n in d.days()..Date::new(2100, 1, 1).unwrap().days() {
            assert_eq!(d.days(), n);
            assert_eq!(Date::from_days(n), d);
            assert_eq!(d.to_string().parse::<Date>().unwrap(), d);
            d = d.add_days(1);
        }
    }

    #[test]
    fn financial_year_changes_at_indian_midnight() {
        // 31 March 2027, 23:59:59.999 IST and one millisecond later.
        let last = Date::new(2027, 4, 1).unwrap().days() * 86_400_000 - 330 * 60_000 - 1;
        assert_eq!(Date::from_utc_ms(last, 330).fy_label(), "26-27");
        assert_eq!(Date::from_utc_ms(last + 1, 330).fy_label(), "27-28");
        assert_eq!(Date::new(1999, 5, 1).unwrap().fy_label(), "99-00");
    }

    #[test]
    fn refuses_impossible_dates() {
        for s in [
            "2026-02-29",
            "2026-13-01",
            "2026-04-31",
            "26-1-1",
            "2026/01/01",
            "",
        ] {
            assert!(s.parse::<Date>().is_err(), "{s}");
        }
        assert!("2028-02-29".parse::<Date>().is_ok());
    }
}
