//! Scaled integers for money, price, quantity and rate. Floating point is never used.
use serde::{Deserialize, Serialize};

/// Money in paise (1/100 rupee).
pub type Paise = i64;

/// Unit price with 4 decimal places (₹1.00 = 10_000).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Price(pub i64);

/// Quantity with 3 decimal places (1 piece = 1_000).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Qty(pub i64);

/// Tax rate in basis points (5% = 500).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RateBp(pub i64);

/// Limits keep every intermediate value far away from overflow, and catch typing mistakes.
pub const MAX_PAISE: i64 = 100_000_000_000_000;
pub const MAX_PRICE: i64 = 100_000_000 * 10_000;
pub const MAX_QTY: i64 = 100_000_000 * 1_000;

impl Price {
    pub fn from_paise(p: Paise) -> Self {
        Price(p * 100)
    }
}

impl Qty {
    pub fn whole(n: i64) -> Self {
        Qty(n * 1_000)
    }
}

/// `num / den`, rounded half up (half away from zero, so a refund mirrors its sale).
///
/// The exact fraction is held as integers, so nothing is lost before this one rounding.
pub fn div_round(num: i128, den: i128) -> i64 {
    assert!(den > 0, "denominator must be positive");
    let q = (num.abs() * 2 + den) / (den * 2);
    i64::try_from(if num < 0 { -q } else { q }).expect("value outside supported range")
}

/// quantity × unit price, in paise.
pub fn amount(qty: Qty, price: Price) -> Paise {
    // qty/1000 × price/10000 rupees × 100 paise
    div_round(qty.0 as i128 * price.0 as i128, 100_000)
}

/// `value × part ÷ whole`, rounded.
pub fn proportion(value: i64, part: i64, whole: i64) -> i64 {
    div_round(value as i128 * part as i128, whole as i128)
}

/// Why typed text is not a valid number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ParseNumberError {
    #[error("number is empty")]
    Empty,
    #[error("not a number")]
    Invalid,
    #[error("too many decimal places")]
    TooPrecise,
    #[error("number is too large")]
    TooLarge,
}

/// Reads typed text ("1,234.50", "१२३") into a scaled integer. Extra decimals are refused, not cut.
pub fn parse_scaled(text: &str, decimals: u32) -> Result<i64, ParseNumberError> {
    let mut value: i64 = 0;
    let (mut frac, mut digits, mut seen_dot) = (0u32, 0u32, false);
    for c in text.trim().chars() {
        let d = match c {
            '0'..='9' => c as i64 - '0' as i64,
            // Digits of Devanagari and the other Indian scripts sit in blocks 0x80 apart.
            '\u{0966}'..='\u{0D6F}' if (0x66..=0x6F).contains(&((c as u32 - 0x0900) % 0x80)) => {
                (c as i64 - 0x0900) % 0x80 - 0x66
            }
            ',' if !seen_dot => continue,
            '.' if !seen_dot => {
                seen_dot = true;
                continue;
            }
            _ => return Err(ParseNumberError::Invalid),
        };
        digits += 1;
        if seen_dot {
            if frac == decimals {
                if d == 0 {
                    continue;
                }
                return Err(ParseNumberError::TooPrecise);
            }
            frac += 1;
        }
        value = value
            .checked_mul(10)
            .and_then(|v| v.checked_add(d))
            .ok_or(ParseNumberError::TooLarge)?;
    }
    if digits == 0 {
        let empty = text.trim().is_empty();
        return Err(if empty {
            ParseNumberError::Empty
        } else {
            ParseNumberError::Invalid
        });
    }
    value
        .checked_mul(10i64.pow(decimals - frac))
        .ok_or(ParseNumberError::TooLarge)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounding_is_half_up_and_symmetric() {
        assert_eq!(div_round(5, 10), 1);
        assert_eq!(div_round(4, 10), 0);
        assert_eq!(div_round(-5, 10), -1);
        assert_eq!(div_round(15, 10), 2);
    }

    #[test]
    fn parses_typed_numbers() {
        assert_eq!(parse_scaled("1,234.5", 2), Ok(123450));
        assert_eq!(parse_scaled("१२.५", 3), Ok(12500));
        assert_eq!(parse_scaled("௧௨", 0), Ok(12));
        assert_eq!(parse_scaled("0.1250", 3), Ok(125));
        assert_eq!(parse_scaled("0.125", 2), Err(ParseNumberError::TooPrecise));
        assert_eq!(parse_scaled("", 2), Err(ParseNumberError::Empty));
        assert_eq!(parse_scaled("-5", 2), Err(ParseNumberError::Invalid));
        assert_eq!(parse_scaled("1.2.3", 2), Err(ParseNumberError::Invalid));
        assert_eq!(
            parse_scaled("99999999999999999999", 2),
            Err(ParseNumberError::TooLarge)
        );
    }
}
