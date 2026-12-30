//! Document types, numbers and the printed-bill model.
use bos_domain::{Date, Paise, Qty};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocType {
    TaxInvoice,
    BillOfSupply,
}

impl DocType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TaxInvoice => "tax_invoice",
            Self::BillOfSupply => "bill_of_supply",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        [Self::TaxInvoice, Self::BillOfSupply]
            .into_iter()
            .find(|t| t.as_str() == s)
    }
    /// Added to the device code, so each document type has its own series.
    fn suffix(self) -> &'static str {
        match self {
            Self::TaxInvoice => "",
            Self::BillOfSupply => "B",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NumberError {
    #[error("series code must be 1 to 3 capital letters or digits")]
    BadSeries,
    #[error("this series is full for the year; add a new series")]
    SeriesFull,
}

/// `A1/26-27/00042`: device series, financial year, counter. At most 16 characters.
pub fn number(series: &str, t: DocType, date: Date, counter: i64) -> Result<String, NumberError> {
    let ok = (1..=3).contains(&series.len())
        && series
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
    if !ok {
        return Err(NumberError::BadSeries);
    }
    let n = format!("{series}{}/{}/{counter:05}", t.suffix(), date.fy_label());
    if counter < 1 || n.len() > 16 {
        Err(NumberError::SeriesFull)
    } else {
        Ok(n)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaymentStatus {
    Unpaid,
    PartlyPaid,
    Paid,
    Cancelled,
}

pub fn status(cancelled: bool, payable: Paise, paid: Paise) -> PaymentStatus {
    match () {
        _ if cancelled => PaymentStatus::Cancelled,
        _ if paid >= payable => PaymentStatus::Paid,
        _ if paid > 0 => PaymentStatus::PartlyPaid,
        _ => PaymentStatus::Unpaid,
    }
}

/// Name and address block, copied into the document when it is finalized.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Contact {
    pub name: String,
    #[serde(default)]
    pub name_alt: String,
    #[serde(default)]
    pub address: String,
    #[serde(default)]
    pub phone: String,
    #[serde(default)]
    pub gstin: String,
    #[serde(default)]
    pub state_code: String,
}

/// Everything needed to print a final bill. Built only from the stored document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrintBill {
    pub doc_type: DocType,
    pub composition: bool,
    pub number: String,
    pub date: Date,
    pub seller: Contact,
    pub buyer: Contact,
    pub place_of_supply: String,
    pub inter_state: bool,
    pub lines: Vec<PrintLine>,
    pub tax_rows: Vec<PrintTax>,
    pub discount_total: Paise,
    pub taxable: Paise,
    pub cgst: Paise,
    pub sgst: Paise,
    pub igst: Paise,
    pub round_off: Paise,
    pub payable: Paise,
    pub cancelled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrintLine {
    pub name: String,
    pub name_alt: String,
    pub hsn: String,
    pub qty: Qty,
    pub free_qty: Qty,
    pub unit: String,
    /// Unit price with 4 decimals.
    pub unit_price: i64,
    pub discount: Paise,
    pub rate_bp: i64,
    pub taxable: Paise,
    pub total: Paise,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrintTax {
    pub hsn: String,
    pub rate_bp: i64,
    pub taxable: Paise,
    pub cgst: Paise,
    pub sgst: Paise,
    pub igst: Paise,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        let d: Date = "2026-12-30".parse().unwrap();
        assert_eq!(
            number("A1", DocType::TaxInvoice, d, 42).unwrap(),
            "A1/26-27/00042"
        );
        assert_eq!(
            number("A1", DocType::BillOfSupply, d, 1).unwrap(),
            "A1B/26-27/00001"
        );
        assert_eq!(
            number("ABC", DocType::BillOfSupply, d, 99_999)
                .unwrap()
                .len(),
            16
        );
        assert_eq!(
            number("ABC", DocType::BillOfSupply, d, 100_000),
            Err(NumberError::SeriesFull)
        );
        assert_eq!(
            number("a1", DocType::TaxInvoice, d, 1),
            Err(NumberError::BadSeries)
        );
    }
}
