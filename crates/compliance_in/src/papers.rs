//! One final document as the GST files need it. Filled from the stored document, never calculated anew.
use crate::SupplyReason;
use bos_domain::{Date, Paise};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaperKind {
    /// Tax invoice or bill of supply.
    Invoice {
        bill_of_supply: bool,
    },
    CreditNote,
    DebitNote,
    Challan,
    /// Own invoice for a purchase under reverse charge from somebody without GST registration.
    SelfInvoice,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Place {
    pub name: String,
    pub gstin: String,
    pub address: String,
    pub city: String,
    /// Six digits, or empty.
    pub pin: String,
    pub state: String,
}

/// Why a line has no tax.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Untaxed {
    Nil,
    Exempt,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TaxLine {
    pub name: String,
    pub hsn: String,
    pub unit: String,
    pub qty_e3: i64,
    pub free_e3: i64,
    pub rate_bp: i64,
    pub taxable: Paise,
    pub cgst: Paise,
    pub sgst: Paise,
    pub igst: Paise,
    pub untaxed: Option<Untaxed>,
    /// Number and expiry date of the batch, when the whole line is one batch.
    pub batch: Option<(String, Option<Date>)>,
    /// Freight, packing and the like.
    pub is_charge: bool,
}

impl TaxLine {
    pub fn total(&self) -> Paise {
        self.taxable + self.cgst + self.sgst + self.igst
    }
    pub fn is_service(&self) -> bool {
        self.hsn.starts_with("99")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Original {
    pub number: String,
    pub date: Date,
    pub payable: Paise,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paper {
    pub id: String,
    pub kind: PaperKind,
    pub number: String,
    pub date: Date,
    pub seller: Place,
    pub buyer: Place,
    /// State code; empty when not known.
    pub place_of_supply: String,
    pub reason: SupplyReason,
    pub lines: Vec<TaxLine>,
    pub round_off: Paise,
    pub payable: Paise,
    /// The bill that a credit or debit note belongs to.
    pub original: Option<Original>,
}

impl Paper {
    /// Code of the charge lines: freight belongs to the goods it was charged for, so it takes the
    /// HSN of the line with the highest value.
    pub fn main_hsn(&self) -> &str {
        (self.lines.iter().filter(|l| !l.is_charge))
            .max_by_key(|l| l.taxable)
            .map_or("", |l| &l.hsn)
    }
    pub fn hsn<'a>(&'a self, l: &'a TaxLine) -> &'a str {
        if l.is_charge { self.main_hsn() } else { &l.hsn }
    }
    pub fn inter_state(&self) -> bool {
        match self.reason {
            SupplyReason::SezWithTax
            | SupplyReason::SezWithoutTax
            | SupplyReason::ExportWithTax
            | SupplyReason::ExportWithoutTax => true,
            _ => !self.place_of_supply.is_empty() && self.place_of_supply != self.seller.state,
        }
    }
    /// A bill lowers nothing, a credit note lowers sales.
    pub fn sign(&self) -> i64 {
        if self.kind == PaperKind::CreditNote {
            -1
        } else {
            1
        }
    }
}

/// Something that the portal would refuse. Shown with the number of the document.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Problem {
    /// Key of a text in the app.
    pub code: &'static str,
    /// Number of the document, or empty.
    pub document: String,
    /// The product or value it is about.
    pub detail: String,
}

pub(crate) fn problem(code: &'static str, p: &Paper, detail: &str) -> Problem {
    Problem {
        code,
        document: p.number.clone(),
        detail: detail.into(),
    }
}

/// Text for a government file: one line, without characters the portals refuse, of a length they take.
pub(crate) fn plain(s: &str, max: usize) -> String {
    let words = s
        .split(|c: char| c.is_whitespace() || "\"\\<>".contains(c))
        .filter(|w| !w.is_empty());
    let one_line = words.collect::<Vec<_>>().join(" ");
    one_line.chars().take(max).collect::<String>().trim().into()
}

/// An address in two parts of at most `max` characters, cut between words.
pub(crate) fn address(s: &str, max: usize) -> (String, String) {
    let all = plain(s, max * 2);
    if all.chars().count() <= max {
        return (all, String::new());
    }
    let mut first = String::new();
    let mut rest = all.split(' ').peekable();
    while let Some(w) = rest.next_if(|w| first.chars().count() + 1 + w.chars().count() <= max) {
        if !first.is_empty() {
            first.push(' ');
        }
        first.push_str(w);
    }
    let second: Vec<_> = rest.collect();
    (first, plain(&second.join(" "), max))
}

/// Six digits that do not start with 0.
pub fn is_pin(s: &str) -> bool {
    s.len() == 6 && s.bytes().all(|b| b.is_ascii_digit()) && !s.starts_with('0')
}
