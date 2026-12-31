//! Types of the storage crate that cross the bridge as they are. The fields are written here
//! again for the generator; the compiler checks that both stay the same.
use bos_domain::{Date, RateBp};
use bos_storage_sqlite as s;

// 2026-12-31
uniffi::custom_type!(Date, String, {
    remote,
    lower: |d| d.to_string(),
    try_lift: |t| Ok(t.parse()?),
});
// Basis points: 250 is 2.5%.
uniffi::custom_type!(RateBp, i64, {
    remote,
    lower: |r| r.0,
    try_lift: |v| Ok(RateBp(v)),
});

pub type DocType = bos_documents::DocType;
#[uniffi::remote(Enum)]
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
    OpeningDue,
    OpeningAdvance,
    WriteOff,
}

pub type DocStatus = bos_documents::DocStatus;
#[uniffi::remote(Enum)]
pub enum DocStatus {
    Unpaid,
    PartlyPaid,
    Paid,
    Settled,
    Overdue,
    Open,
    PartlyDone,
    Done,
    Expired,
    Closed,
    CreditLeft,
    CreditUsed,
    Cancelled,
}

pub type Paper = bos_documents::Paper;
#[uniffi::remote(Enum)]
pub enum Paper {
    A4,
    A5,
    Mm80,
    Mm58,
}

pub type PrintOptions = bos_documents::PrintOptions;
#[uniffi::remote(Record)]
pub struct PrintOptions {
    pub paper: Paper,
    pub color: String,
    pub logo: bool,
    pub hsn: bool,
    pub tax_summary: bool,
    pub bank: bool,
    pub upi_qr: bool,
    pub signature: bool,
    pub terms: bool,
}

pub type Discount = bos_domain::Discount;
#[uniffi::remote(Enum)]
pub enum Discount {
    None,
    Amount(i64),
    Percent(RateBp),
}

pub type Group = s::Group;
#[uniffi::remote(Enum)]
pub enum Group {
    Bills,
    Offers,
    Orders,
    Challans,
    Notes,
}

pub type NoteKind = s::NoteKind;
#[uniffi::remote(Enum)]
pub enum NoteKind {
    Return,
    PriceCut,
    PriceRise,
}

pub type ImportKind = s::ImportKind;
#[uniffi::remote(Enum)]
pub enum ImportKind {
    Products,
    Parties,
}

pub type Business = s::BusinessInput;
#[uniffi::remote(Record)]
pub struct Business {
    pub name: String,
    pub name_alt: String,
    pub business_type: String,
    pub address: String,
    pub phone: String,
    /// regular, composition or unregistered
    pub registration: String,
    pub gstin: String,
    pub state_code: Option<String>,
    /// Number of the letter of undertaking, for export and SEZ bills without tax.
    pub lut: String,
}

pub type BranchRow = s::BranchRow;
#[uniffi::remote(Record)]
pub struct BranchRow {
    pub id: String,
    pub name: String,
    pub registration: String,
    pub gstin: String,
    pub current: bool,
}

pub type PaymentInput = s::PaymentInput;
#[uniffi::remote(Record)]
pub struct PaymentInput {
    /// From `new_id`. Sending the same id twice records one payment.
    pub id: String,
    /// cash, upi, bank, card or cheque
    pub method: String,
    pub amount_paise: i64,
    pub reference: String,
}

pub type PaymentListRow = s::PaymentListRow;
#[uniffi::remote(Record)]
pub struct PaymentListRow {
    pub id: String,
    pub number: String,
    pub date: Date,
    pub incoming: bool,
    pub party_name: String,
    pub method: String,
    pub amount_paise: i64,
    pub used_paise: i64,
    pub reference: String,
    pub notes: String,
    pub cancelled: bool,
    pub cancel_reason: String,
}

pub type BillLineInput = s::BillLineInput;
#[uniffi::remote(Record)]
pub struct BillLineInput {
    pub product_id: String,
    pub qty_e3: i64,
    pub free_qty_e3: i64,
    pub unit_price_e4: i64,
    pub price_includes_tax: bool,
    pub discount: Discount,
    /// Line of the quotation, order or challan that this line comes from.
    pub source_item_id: Option<String>,
}

pub type ChargeLine = s::ChargeLine;
#[uniffi::remote(Record)]
pub struct ChargeLine {
    pub name: String,
    pub amount_paise: i64,
    pub includes_tax: bool,
    /// Empty uses the highest rate on the bill, as for the main goods.
    pub tax_category: String,
}

pub type BillInput = s::BillInput;
#[uniffi::remote(Record)]
pub struct BillInput {
    /// From `new_id`. Sending the same id twice makes one bill.
    pub id: String,
    /// `TaxInvoice` means "a bill": it becomes a bill of supply by itself when no tax applies.
    pub doc_type: DocType,
    /// None is a walk-in customer.
    pub party_id: Option<String>,
    pub lines: Vec<BillLineInput>,
    pub charges: Vec<ChargeLine>,
    pub discount: Discount,
    pub notes: String,
    /// None uses the terms from the settings.
    pub terms: Option<String>,
    /// Last day to pay, or the day until which an offer is valid.
    pub due_date: Option<Date>,
    /// Another place of supply than the customer's state.
    pub place_of_supply: Option<String>,
    /// SEZ and export only: charge IGST.
    pub zero_rated_with_tax: bool,
    /// Document this one is made from.
    pub source_id: Option<String>,
    /// Reason for selling more than the recorded stock, when the user allowed it.
    pub oversell_reason: Option<String>,
    /// Money taken together with the bill. Several rows for split payment.
    pub payments: Vec<PaymentInput>,
    /// Part of the customer's advance to use for this bill.
    pub use_credit_paise: i64,
}

pub type BillFilter = s::BillFilter;
#[uniffi::remote(Record)]
pub struct BillFilter {
    pub group: Group,
    pub party: Option<String>,
    /// Part of the number or the customer name.
    pub query: String,
    /// Only bills with money due.
    pub unpaid: bool,
}

pub type BillRow = s::BillRow;
#[uniffi::remote(Record)]
pub struct BillRow {
    pub id: String,
    pub doc_type: DocType,
    pub number: String,
    pub date: Date,
    pub due_date: Option<Date>,
    pub buyer_name: String,
    pub payable_paise: i64,
    /// Paid part of a bill, or used part of a credit note.
    pub paid_paise: i64,
    pub status: DocStatus,
}

pub type PaymentRow = s::PaymentRow;
#[uniffi::remote(Record)]
pub struct PaymentRow {
    /// Payment, or the credit note or write-off that lowered the bill.
    pub id: String,
    pub kind: DocType,
    pub number: String,
    pub date: Date,
    pub method: String,
    pub amount_paise: i64,
    pub reference: String,
}

pub type LinkedRow = s::LinkedRow;
#[uniffi::remote(Record)]
pub struct LinkedRow {
    pub id: String,
    pub doc_type: DocType,
    pub number: String,
    pub cancelled: bool,
    pub earlier: bool,
}

pub type DraftRow = s::DraftRow;
#[uniffi::remote(Record)]
pub struct DraftRow {
    pub id: String,
    pub doc_type: DocType,
    /// Customer name, or empty for a walk-in customer.
    pub title: String,
    pub payable_paise: i64,
    pub updated_ms: i64,
}

pub type NoteLine = s::NoteLine;
#[uniffi::remote(Record)]
pub struct NoteLine {
    /// Line of the original bill.
    pub item_id: String,
    pub qty_e3: i64,
    pub free_qty_e3: i64,
    /// For price notes: difference for each unit, always positive.
    pub change_e4: i64,
    /// False when the goods are damaged and do not go back on the shelf.
    pub restock: bool,
}

pub type NoteInput = s::NoteInput;
#[uniffi::remote(Record)]
pub struct NoteInput {
    pub id: String,
    pub kind: NoteKind,
    pub bill_id: String,
    pub lines: Vec<NoteLine>,
    /// Also give shipping and other charges back.
    pub with_charges: bool,
    pub reason: String,
    /// Money given back now. What the customer still owes on the bill is lowered first.
    pub refund: Option<PaymentInput>,
}

pub type ReturnableLine = s::ReturnableLine;
#[uniffi::remote(Record)]
pub struct ReturnableLine {
    pub item_id: String,
    pub name: String,
    pub unit: String,
    pub qty_left_e3: i64,
    pub free_left_e3: i64,
    pub unit_price_e4: i64,
    /// Value with tax of what can still be returned.
    pub value_left: i64,
}

pub type ExpenseInput = s::ExpenseInput;
#[uniffi::remote(Record)]
pub struct ExpenseInput {
    /// Id, method, amount and reference.
    pub payment: PaymentInput,
    /// Code of the expense head.
    pub head: String,
    /// None is today. A bill found later can be entered with its own date.
    pub date: Option<Date>,
    pub paid_to: String,
    pub notes: String,
}

pub type ExpenseHead = s::ExpenseHead;
#[uniffi::remote(Record)]
pub struct ExpenseHead {
    pub code: String,
    pub name: String,
    /// False for heads that the owner added.
    pub built_in: bool,
}

pub type ExpenseRow = s::ExpenseRow;
#[uniffi::remote(Record)]
pub struct ExpenseRow {
    pub id: String,
    pub date: Date,
    pub head_code: String,
    pub head_name: String,
    pub method: String,
    pub amount_paise: i64,
    pub paid_to: String,
    pub notes: String,
    pub cancelled: bool,
    pub cancel_reason: String,
}

pub type DocSettings = s::DocSettings;
#[uniffi::remote(Record)]
pub struct DocSettings {
    /// Account details as they are printed.
    pub bank: String,
    pub upi_id: String,
    pub upi_name: String,
    pub terms: String,
    /// Days until a bill is due. None when bills have no due date.
    pub due_days: Option<i64>,
    pub show_earlier_due: bool,
    /// Content keys of pictures saved with `save_picture`.
    pub logo: String,
    pub signature: String,
    pub print: PrintOptions,
}

pub type BackupInfo = s::BackupInfo;
#[uniffi::remote(Record)]
pub struct BackupInfo {
    pub business: String,
    pub made_ms: i64,
    pub documents: i64,
    pub products: i64,
    pub parties: i64,
    /// Date of the newest document, empty when there is none.
    pub last_date: String,
    /// Differences found by the data check. Zero is normal.
    pub problems: u32,
}

pub type BackupState = s::BackupState;
#[uniffi::remote(Record)]
pub struct BackupState {
    pub password_set: bool,
    /// Time of the last backup that was checked after saving.
    pub last_ms: Option<i64>,
    /// The data from before the last restore is still here.
    pub can_undo_restore: bool,
}

pub type Month = s::Month;
#[uniffi::remote(Record)]
pub struct Month {
    pub sales: i64,
    pub received: i64,
    pub expenses: i64,
    pub new_parties: i64,
    pub stock_value: i64,
    /// Unpaid bills whose due date has passed, at any time.
    pub overdue: i64,
    /// Sales without tax minus the cost of the goods sold.
    pub gross_profit: i64,
    pub net_profit: i64,
}

pub type ImportRun = s::ImportRun;
#[uniffi::remote(Record)]
pub struct ImportRun {
    pub id: String,
    pub kind: ImportKind,
    pub file_name: String,
    pub created_ms: i64,
    pub rows: i64,
    pub undone: bool,
}
