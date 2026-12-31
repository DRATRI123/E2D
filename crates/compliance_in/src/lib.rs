//! India-specific rules. Rates, dates and state codes are data files, not code.
pub mod einvoice;
pub mod eway;
pub mod gstr1;
mod json;
mod limits;
pub mod medicine;
pub mod papers;

pub use limits::{LIMITS, Limit, credit_note_until, limit, uqc};

use bos_domain::{Date, Supply};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[derive(Debug, Clone, Deserialize)]
pub struct TaxRule {
    pub rate_bp: i64,
    pub from: Date,
    pub to: Option<Date>,
    pub source: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TaxCategory {
    pub code: String,
    pub name_en: String,
    pub name_hi: String,
    /// Nil-rated or exempt: a bill with only such items is a bill of supply.
    pub exempt: bool,
    pub rules: Vec<TaxRule>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TaxData {
    pub version: i64,
    pub checked_on: Date,
    pub categories: Vec<TaxCategory>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct State(pub String, pub String, pub String);

pub static TAX_DATA: LazyLock<TaxData> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../data/tax_rules.json")).expect("tax_rules.json")
});

pub static STATES: LazyLock<Vec<State>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../data/states.json")).expect("states.json")
});

pub fn state(code: &str) -> Option<&'static State> {
    STATES.iter().find(|s| s.0 == code)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Registration {
    Regular,
    Composition,
    Unregistered,
}

impl Registration {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Regular => "regular",
            Self::Composition => "composition",
            Self::Unregistered => "unregistered",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        [Self::Regular, Self::Composition, Self::Unregistered]
            .into_iter()
            .find(|r| r.as_str() == s)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum GstinError {
    #[error("GSTIN must have 15 letters and digits")]
    Format,
    #[error("GSTIN starts with an unknown state code")]
    State,
    #[error("GSTIN check letter does not match; look for a typing mistake")]
    Checksum,
}

/// Offline check of format, state code and check character. Returns the clean GSTIN.
/// It does not prove that the GSTIN is active; only the GST portal can do that.
pub fn check_gstin(input: &str) -> Result<String, GstinError> {
    const ALPHABET: &[u8; 36] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
    let g = input.trim().to_uppercase();
    let b = g.as_bytes();
    let shape_ok = b.len() == 15
        && b.iter().enumerate().all(|(i, c)| match i {
            0 | 1 | 7..=10 => c.is_ascii_digit(),
            2..=6 | 11 => c.is_ascii_uppercase(),
            _ => c.is_ascii_alphanumeric(),
        });
    if !shape_ok {
        return Err(GstinError::Format);
    }
    state(&g[..2]).ok_or(GstinError::State)?;
    let sum: usize = b[..14]
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let p = ALPHABET.iter().position(|a| a == c).unwrap() * (1 + i % 2);
            p / 36 + p % 36
        })
        .sum();
    if ALPHABET[(36 - sum % 36) % 36] != b[14] {
        return Err(GstinError::Checksum);
    }
    Ok(g)
}

/// Why CGST+SGST, IGST or no tax was chosen. Shown to the user on the bill screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SupplyReason {
    SameState,
    OtherState,
    /// The customer's state is not known, so the sale is treated as made at the shop.
    AtShop,
    NotRegistered,
    CompositionScheme,
    AllItemsExempt,
    SezWithTax,
    SezWithoutTax,
    ExportWithTax,
    ExportWithoutTax,
}

/// Special customers. Both are zero-rated: with IGST, or without tax under a letter of undertaking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Treatment {
    #[default]
    Normal,
    Sez,
    Export,
}

impl Treatment {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "normal" => Some(Self::Normal),
            "sez" => Some(Self::Sez),
            "export" => Some(Self::Export),
            _ => None,
        }
    }
}

/// Code for a place of supply outside India.
pub const OTHER_COUNTRY: &str = "96";

/// Facts that decide tax type and document type.
#[derive(Debug, Clone, Copy)]
pub struct Sale<'a> {
    pub registration: Registration,
    pub seller_state: Option<&'a str>,
    /// State of the customer, or the place of supply chosen by the user.
    pub buyer_state: Option<&'a str>,
    pub all_exempt: bool,
    pub treatment: Treatment,
    /// For SEZ and export: charge IGST instead of using the letter of undertaking.
    pub with_tax: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    pub supply: Supply,
    pub reason: SupplyReason,
    pub place_of_supply: Option<String>,
    /// Bill of supply instead of tax invoice.
    pub bill_of_supply: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DecisionError {
    #[error("the state of the business is needed to choose CGST+SGST or IGST")]
    SellerStateMissing,
    #[error("a composition business cannot sell to another state")]
    CompositionInterState,
    #[error("a composition business cannot sell to an SEZ or export")]
    CompositionZeroRated,
}

/// Chooses the tax type and document type for a sale of goods.
pub fn decide(sale: Sale) -> Result<Decision, DecisionError> {
    let Sale {
        registration,
        seller_state,
        buyer_state,
        all_exempt,
        treatment,
        ..
    } = sale;
    if treatment != Treatment::Normal && registration != Registration::Unregistered {
        return zero_rated(sale);
    }
    let other_state = matches!((seller_state, buyer_state), (Some(s), Some(b)) if s != b);
    let place = buyer_state.or(seller_state).map(String::from);
    let untaxed = |reason| Decision {
        supply: Supply::Untaxed,
        reason,
        place_of_supply: place.clone(),
        bill_of_supply: true,
    };
    match registration {
        Registration::Unregistered => return Ok(untaxed(SupplyReason::NotRegistered)),
        Registration::Composition if other_state => {
            return Err(DecisionError::CompositionInterState);
        }
        Registration::Composition => return Ok(untaxed(SupplyReason::CompositionScheme)),
        Registration::Regular => {}
    }
    if all_exempt {
        return Ok(untaxed(SupplyReason::AllItemsExempt));
    }
    if seller_state.is_none() {
        return Err(DecisionError::SellerStateMissing);
    }
    let (supply, reason) = match (other_state, buyer_state) {
        (true, _) => (Supply::InterState, SupplyReason::OtherState),
        (_, Some(_)) => (Supply::IntraState, SupplyReason::SameState),
        (_, None) => (Supply::IntraState, SupplyReason::AtShop),
    };
    Ok(Decision {
        supply,
        reason,
        place_of_supply: place,
        bill_of_supply: false,
    })
}

/// Supplies to an SEZ and exports always count as sales to another state.
fn zero_rated(s: Sale) -> Result<Decision, DecisionError> {
    if s.registration == Registration::Composition {
        return Err(DecisionError::CompositionZeroRated);
    }
    let export = s.treatment == Treatment::Export;
    let place = if export {
        Some(OTHER_COUNTRY)
    } else {
        s.buyer_state.or(s.seller_state)
    };
    let (supply, reason) = match (export, s.with_tax) {
        (false, true) => (Supply::InterState, SupplyReason::SezWithTax),
        (false, false) => (Supply::Untaxed, SupplyReason::SezWithoutTax),
        (true, true) => (Supply::InterState, SupplyReason::ExportWithTax),
        (true, false) => (Supply::Untaxed, SupplyReason::ExportWithoutTax),
    };
    Ok(Decision {
        supply,
        reason,
        place_of_supply: place.map(String::from),
        bill_of_supply: s.all_exempt,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gstin_check() {
        // Published sample GSTINs (GST Network documents).
        for g in ["27AAPFU0939F1ZV", "29AAGCB7383J1Z4", " 27aapfu0939f1zv "] {
            assert!(check_gstin(g).is_ok(), "{g}");
        }
        assert_eq!(check_gstin("27AAPFU0939F1ZW"), Err(GstinError::Checksum));
        assert_eq!(check_gstin("27AAPFU0993F1ZV"), Err(GstinError::Checksum));
        assert_eq!(check_gstin("99AAPFU0939F1ZV"), Err(GstinError::State));
        assert_eq!(check_gstin("27AAPFU0939F1Z"), Err(GstinError::Format));
        assert_eq!(check_gstin("हिंदी"), Err(GstinError::Format));
    }

    #[test]
    fn rate_periods_do_not_overlap_or_leave_gaps() {
        for c in &TAX_DATA.categories {
            for w in c.rules.windows(2) {
                assert_eq!(w[0].to.unwrap().add_days(1), w[1].from, "{}", c.code);
            }
        }
        assert_eq!(STATES.len(), 37);
    }

    #[test]
    fn tax_type_and_document_type() {
        use Registration::*;
        let sale = |registration, seller_state, buyer_state, all_exempt| Sale {
            registration,
            seller_state,
            buyer_state,
            all_exempt,
            treatment: Treatment::Normal,
            with_tax: false,
        };
        let d =
            |r, s, b, e| decide(sale(r, s, b, e)).map(|d| (d.supply, d.reason, d.bill_of_supply));
        let gj = Some("24");
        let mh = Some("27");
        assert_eq!(
            d(Regular, gj, gj, false),
            Ok((Supply::IntraState, SupplyReason::SameState, false))
        );
        assert_eq!(
            d(Regular, gj, mh, false),
            Ok((Supply::InterState, SupplyReason::OtherState, false))
        );
        assert_eq!(
            d(Regular, gj, None, false),
            Ok((Supply::IntraState, SupplyReason::AtShop, false))
        );
        assert_eq!(
            d(Regular, gj, mh, true),
            Ok((Supply::Untaxed, SupplyReason::AllItemsExempt, true))
        );
        assert_eq!(
            d(Regular, None, mh, false),
            Err(DecisionError::SellerStateMissing)
        );
        assert_eq!(
            d(Composition, gj, mh, false),
            Err(DecisionError::CompositionInterState)
        );
        assert_eq!(
            d(Composition, gj, None, false),
            Ok((Supply::Untaxed, SupplyReason::CompositionScheme, true))
        );
        assert_eq!(
            d(Unregistered, None, mh, false),
            Ok((Supply::Untaxed, SupplyReason::NotRegistered, true))
        );
        // SEZ in the same state still gets IGST, or no tax under a letter of undertaking.
        let mut z = sale(Regular, gj, gj, false);
        z.treatment = Treatment::Sez;
        let r = decide(z).unwrap();
        assert_eq!(
            (r.supply, r.reason),
            (Supply::Untaxed, SupplyReason::SezWithoutTax)
        );
        assert!(!r.bill_of_supply);
        z.with_tax = true;
        assert_eq!(decide(z).unwrap().supply, Supply::InterState);
        z.treatment = Treatment::Export;
        assert_eq!(decide(z).unwrap().place_of_supply.as_deref(), Some("96"));
        z.registration = Composition;
        assert_eq!(decide(z), Err(DecisionError::CompositionZeroRated));
    }
}
