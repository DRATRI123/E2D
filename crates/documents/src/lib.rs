//! Document types, numbers and the printed-bill model.
use bos_domain::{Date, Paise, Qty};
use serde::{Deserialize, Serialize};

/// Every kind of record that gets its own number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocType {
    TaxInvoice,
    BillOfSupply,
    Quotation,
    Estimate,
    ProForma,
    SalesOrder,
    DeliveryChallan,
    CreditNote,
    SalesDebitNote,
    ReceiptVoucher,
    RefundVoucher,
    /// Money a customer owed, or had paid ahead, before the app was used.
    OpeningDue,
    OpeningAdvance,
    /// Dues that the owner gave up.
    WriteOff,
    PurchaseOrder,
    GoodsReceipt,
    PurchaseInvoice,
    /// Goods or money back from a supplier.
    PurchaseReturn,
    /// Own invoice for a reverse-charge purchase from a supplier without GST registration.
    SelfInvoice,
    /// GST that this business pays itself on the bill of a registered supplier.
    ReverseCharge,
    PaymentVoucher,
    /// Money owed to a supplier, or paid ahead, before the app was used.
    OpeningPayable,
    OpeningPaidAhead,
}

/// Which ledger of a party a record belongs to. The two are never mixed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    #[default]
    Customer,
    Supplier,
}

impl Side {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Customer => "customer",
            Self::Supplier => "supplier",
        }
    }
    pub fn parse(s: &str) -> Self {
        if s == "supplier" {
            Self::Supplier
        } else {
            Self::Customer
        }
    }
}

use DocType::*;

/// Type, stored name and the letter added to the device code, so each type has its own series.
const TYPES: [(DocType, &str, &str); 23] = [
    (TaxInvoice, "tax_invoice", ""),
    (BillOfSupply, "bill_of_supply", "B"),
    (Quotation, "quotation", "Q"),
    (Estimate, "estimate", "E"),
    (ProForma, "pro_forma", "P"),
    (SalesOrder, "sales_order", "S"),
    (DeliveryChallan, "delivery_challan", "D"),
    (CreditNote, "credit_note", "C"),
    (SalesDebitNote, "sales_debit_note", "N"),
    (ReceiptVoucher, "receipt_voucher", "R"),
    (RefundVoucher, "refund_voucher", "V"),
    (OpeningDue, "opening_due", "X"),
    (OpeningAdvance, "opening_advance", "Y"),
    (WriteOff, "write_off", "W"),
    (PurchaseOrder, "purchase_order", "O"),
    (GoodsReceipt, "goods_receipt", "G"),
    (PurchaseInvoice, "purchase_invoice", "I"),
    (PurchaseReturn, "purchase_return", "T"),
    (SelfInvoice, "self_invoice", "Z"),
    (ReverseCharge, "reverse_charge", "H"),
    (PaymentVoucher, "payment_voucher", "M"),
    (OpeningPayable, "opening_payable", "J"),
    (OpeningPaidAhead, "opening_paid_ahead", "K"),
];

impl DocType {
    fn row(self) -> &'static (DocType, &'static str, &'static str) {
        TYPES
            .iter()
            .find(|t| t.0 == self)
            .expect("every type is in the table")
    }
    pub fn as_str(self) -> &'static str {
        self.row().1
    }
    pub fn parse(s: &str) -> Option<Self> {
        TYPES.iter().find(|t| t.1 == s).map(|t| t.0)
    }
    fn suffix(self) -> &'static str {
        self.row().2
    }
    /// A sale that is billed: tax invoice or bill of supply.
    pub fn is_bill(self) -> bool {
        matches!(self, TaxInvoice | BillOfSupply)
    }
    /// The customer owes money because of it.
    pub fn is_debit(self) -> bool {
        self.is_bill() || matches!(self, SalesDebitNote | OpeningDue)
    }
    /// It lowers what the customer owes.
    pub fn is_credit(self) -> bool {
        matches!(self, CreditNote | OpeningAdvance | WriteOff)
    }
    /// An offer or a promise: no stock movement and no ledger entry.
    pub fn is_offer(self) -> bool {
        matches!(self, Quotation | Estimate | ProForma | SalesOrder)
    }
    /// It can be turned into an order, challan or bill.
    pub fn converts(self) -> bool {
        self.is_offer() || matches!(self, DeliveryChallan | PurchaseOrder | GoodsReceipt)
    }
    /// This business owes a supplier because of it.
    pub fn is_payable(self) -> bool {
        matches!(self, PurchaseInvoice | OpeningPayable)
    }
    /// A supplier owes goods or money because of it.
    pub fn is_claim(self) -> bool {
        matches!(self, PurchaseReturn | OpeningPaidAhead)
    }
    pub fn side(self) -> Side {
        match self {
            PurchaseOrder | GoodsReceipt | PurchaseInvoice | PurchaseReturn | SelfInvoice
            | ReverseCharge | PaymentVoucher | OpeningPayable | OpeningPaidAhead => Side::Supplier,
            _ => Side::Customer,
        }
    }
    /// It changes a bill that exists already.
    pub fn is_note(self) -> bool {
        matches!(self, CreditNote | SalesDebitNote | PurchaseReturn)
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocStatus {
    /// Bills: how much is paid.
    Unpaid,
    PartlyPaid,
    Paid,
    /// Nothing is left, but not all of it came as money: a return or a write-off is part of it.
    Settled,
    Overdue,
    /// Quotations, orders and challans: how much has been turned into the next document.
    Open,
    PartlyDone,
    Done,
    Expired,
    /// The rest will not be delivered or billed.
    Closed,
    /// Credit notes: money still waits for the customer, or it is all used.
    CreditLeft,
    CreditUsed,
    /// Final, and nothing has to follow.
    Final,
    Cancelled,
}

/// Facts about a stored document that decide its status.
#[derive(Debug, Clone, Copy, Default)]
pub struct Progress {
    pub cancelled: bool,
    pub closed: bool,
    pub payable: Paise,
    /// Paid part of a bill, or used part of a credit note.
    pub settled: Paise,
    /// Part of `settled` that came from credit notes and write-offs.
    pub without_money: Paise,
    pub due_date: Option<Date>,
    /// Quantity on the document and the part that was turned into later documents.
    pub quantity: i64,
    pub converted: i64,
}

pub fn status(t: DocType, p: Progress, today: Date) -> DocStatus {
    let late = p.due_date.is_some_and(|d| d < today);
    match () {
        _ if p.cancelled => DocStatus::Cancelled,
        _ if matches!(t, SelfInvoice | ReverseCharge) => DocStatus::Final,
        _ if (t.is_credit() || t.is_claim()) && p.settled < p.payable => DocStatus::CreditLeft,
        _ if t.is_credit() || t.is_claim() => DocStatus::CreditUsed,
        _ if t.converts() && p.converted >= p.quantity && p.quantity > 0 => DocStatus::Done,
        _ if p.closed => DocStatus::Closed,
        _ if t.converts() && p.converted > 0 => DocStatus::PartlyDone,
        _ if t.is_offer() && late => DocStatus::Expired,
        _ if t.converts() => DocStatus::Open,
        _ if p.settled >= p.payable && p.without_money > 0 => DocStatus::Settled,
        _ if p.settled >= p.payable => DocStatus::Paid,
        _ if late => DocStatus::Overdue,
        _ if p.settled > 0 => DocStatus::PartlyPaid,
        _ => DocStatus::Unpaid,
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
    /// Town and PIN code, for the e-invoice and e-way bill portals.
    #[serde(default)]
    pub city: String,
    #[serde(default)]
    pub pin: String,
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
    /// sez_with_tax, sez_without_tax, export_with_tax, export_without_tax or empty.
    pub zero_rated: String,
    pub due_date: Option<Date>,
    /// Number and date of the bill that a credit or debit note belongs to.
    pub against: Option<(String, Date)>,
    pub lines: Vec<PrintLine>,
    pub charges: Vec<PrintCharge>,
    pub tax_rows: Vec<PrintTax>,
    pub discount_total: Paise,
    pub taxable: Paise,
    pub cgst: Paise,
    pub sgst: Paise,
    pub igst: Paise,
    pub round_off: Paise,
    pub payable: Paise,
    pub notes: String,
    pub terms: String,
    pub extras: Extras,
    /// Still to pay when this was read. The only number here that changes after the bill is final.
    pub left: Paise,
    pub cancelled: bool,
    /// Number on the supplier's paper, vehicle, delivery address: word key and value.
    pub details: Vec<(String, String)>,
    /// From the e-invoice portal. Empty when the bill has none.
    pub irn: Vec<(String, String)>,
    /// Text of the signed QR code, exactly as the portal gave it.
    pub signed_qr: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Paper {
    #[default]
    A4,
    A5,
    /// Receipt printers with 80 mm and 58 mm paper.
    Mm80,
    Mm58,
}

/// How documents look. It changes the paper, never the amounts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrintOptions {
    pub paper: Paper,
    /// Main colour as rrggbb.
    pub color: String,
    pub logo: bool,
    pub hsn: bool,
    pub tax_summary: bool,
    pub bank: bool,
    pub upi_qr: bool,
    pub signature: bool,
    pub terms: bool,
}

impl Default for PrintOptions {
    fn default() -> Self {
        Self {
            paper: Paper::A4,
            color: "0b6e4f".into(),
            logo: true,
            hsn: true,
            tax_summary: true,
            bank: true,
            upi_qr: true,
            signature: true,
            terms: true,
        }
    }
}

/// Marks on the copies of a bill for goods.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CopyMark {
    #[default]
    Original,
    Duplicate,
    Triplicate,
}

/// Receipt for money received or given back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrintReceipt {
    pub refund: bool,
    pub number: String,
    pub date: Date,
    pub seller: Contact,
    pub party: String,
    pub party_alt: String,
    pub amount: Paise,
    pub method: String,
    pub reference: String,
    /// Number of each bill it was used for, with the amount.
    pub used_for: Vec<(String, Paise)>,
    pub cancelled: bool,
}

/// Details copied from the settings on the day the document was made.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Extras {
    pub bank: String,
    pub upi_id: String,
    pub upi_name: String,
    /// Content keys of the pictures.
    pub logo: String,
    pub signature: String,
    /// What the customer owed before this bill, when the shop prints it.
    pub earlier_due: Option<Paise>,
    /// Paid while the bill was made.
    pub paid: Paise,
    /// Licence numbers and the like: word key and value.
    pub facts: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrintCharge {
    pub name: String,
    pub rate_bp: i64,
    pub taxable: Paise,
    pub total: Paise,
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
    /// Batch, expiry, price on the pack, serial numbers: word key and value.
    pub details: Vec<(String, String)>,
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

/// One label to stick on goods.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PriceLabel {
    pub shop: String,
    pub name: String,
    pub name_alt: String,
    pub code: String,
    pub mrp: Option<Paise>,
    /// Selling price with tax, when it differs from the MRP.
    pub price: Option<Paise>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_have_their_own_name_and_series() {
        for (i, a) in TYPES.iter().enumerate() {
            assert_eq!(DocType::parse(a.1), Some(a.0));
            assert_eq!(serde_json_name(a.0), a.1);
            for b in &TYPES[..i] {
                assert!(a.1 != b.1 && a.2 != b.2);
            }
        }
    }

    fn serde_json_name(t: DocType) -> String {
        // The enum name in snake case, the same as serde writes it.
        let mut out = String::new();
        for c in format!("{t:?}").chars() {
            if c.is_ascii_uppercase() && !out.is_empty() {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        }
        out
    }

    #[test]
    fn statuses() {
        let today: Date = "2027-01-10".parse().unwrap();
        let at = |t, f: &dyn Fn(&mut Progress)| {
            let mut p = Progress {
                payable: 100,
                quantity: 5,
                ..Default::default()
            };
            f(&mut p);
            status(t, p, today)
        };
        let late = Some(today.add_days(-1));
        assert_eq!(at(TaxInvoice, &|_| ()), DocStatus::Unpaid);
        assert_eq!(at(TaxInvoice, &|p| p.settled = 40), DocStatus::PartlyPaid);
        assert_eq!(at(TaxInvoice, &|p| p.settled = 100), DocStatus::Paid);
        assert_eq!(
            at(TaxInvoice, &|p| (p.settled, p.without_money) = (100, 30)),
            DocStatus::Settled
        );
        assert_eq!(at(TaxInvoice, &|p| p.due_date = late), DocStatus::Overdue);
        assert_eq!(
            at(TaxInvoice, &|p| p.due_date = Some(today)),
            DocStatus::Unpaid
        );
        assert_eq!(
            at(TaxInvoice, &|p| p.cancelled = true),
            DocStatus::Cancelled
        );
        assert_eq!(at(Quotation, &|p| p.due_date = late), DocStatus::Expired);
        assert_eq!(at(SalesOrder, &|p| p.converted = 2), DocStatus::PartlyDone);
        assert_eq!(at(DeliveryChallan, &|p| p.converted = 5), DocStatus::Done);
        assert_eq!(at(DeliveryChallan, &|p| p.closed = true), DocStatus::Closed);
        assert_eq!(at(CreditNote, &|p| p.settled = 40), DocStatus::CreditLeft);
        assert_eq!(at(CreditNote, &|p| p.settled = 100), DocStatus::CreditUsed);
    }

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
