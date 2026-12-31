//! More types of the storage crate, as in `remote`: prices, books, bank, GST and medicines.
use bos_domain::Date;
use bos_storage_sqlite as s;

pub type PriceList = s::PriceList;
#[uniffi::remote(Record)]
pub struct PriceList {
    pub id: String,
    pub name: String,
    /// Taken off the usual price of products without a price of their own in this list.
    pub percent_off_bp: i64,
    pub valid_from: Option<Date>,
    pub valid_to: Option<Date>,
    /// Used on this phone's branch for customers without a list of their own.
    pub usual: bool,
}

pub type ListPrice = s::ListPrice;
#[uniffi::remote(Record)]
pub struct ListPrice {
    pub product_id: String,
    pub name: String,
    pub unit: String,
    pub min_qty_e3: i64,
    pub price_e4: i64,
}

pub type Scheme = s::Scheme;
#[uniffi::remote(Record)]
pub struct Scheme {
    pub id: String,
    pub product_id: String,
    pub product_name: String,
    pub unit: String,
    pub buy_qty_e3: i64,
    pub free_qty_e3: i64,
    pub valid_from: Option<Date>,
    pub valid_to: Option<Date>,
}

pub type Coupon = s::Coupon;
#[uniffi::remote(Record)]
pub struct Coupon {
    pub id: String,
    pub code: String,
    /// One of the two: a part of the bill, or a fixed amount.
    pub percent_bp: Option<i64>,
    pub amount_paise: Option<i64>,
    pub min_bill_paise: i64,
    pub valid_from: Option<Date>,
    pub valid_to: Option<Date>,
    pub max_uses: Option<i64>,
    /// Read only: bills that used it and are not cancelled.
    pub uses: i64,
}

pub type Offer = s::Offer;
#[uniffi::remote(Record)]
pub struct Offer {
    pub unit_price_e4: i64,
    pub free_qty_e3: i64,
    /// Name of the price list behind the price, or empty.
    pub price_list: String,
}

pub type ShiftRow = s::ShiftRow;
#[uniffi::remote(Record)]
pub struct ShiftRow {
    pub id: String,
    pub opened_ms: i64,
    pub opening_paise: i64,
    /// Opening cash, plus cash in, less cash out. For an open shift: until now.
    pub expected_paise: i64,
    pub closed_ms: Option<i64>,
    pub counted_paise: Option<i64>,
    pub notes: String,
}

pub type StatementResult = s::StatementResult;
#[uniffi::remote(Record)]
pub struct StatementResult {
    pub added: u32,
    /// Rows that were imported before.
    pub known: u32,
    /// Row numbers, from 0, that could not be read.
    pub bad_rows: Vec<u32>,
}

pub type StatementLine = s::StatementLine;
#[uniffi::remote(Record)]
pub struct StatementLine {
    pub id: String,
    pub date: Date,
    pub details: String,
    /// Above zero: money came in.
    pub amount_paise: i64,
    /// Entries of the books that the user confirmed.
    pub matched: Vec<BookEntry>,
    /// The entry that fits best, for the user to confirm.
    pub suggestion: Option<BookEntry>,
}

pub type BookEntry = s::BookEntry;
#[uniffi::remote(Record)]
pub struct BookEntry {
    pub id: String,
    pub date: Date,
    /// payment, expense, journal, cheque, ...
    pub kind: String,
    pub number: String,
    pub party_name: String,
    pub reference: String,
    pub amount_paise: i64,
}

pub type BankState = s::BankState;
#[uniffi::remote(Record)]
pub struct BankState {
    pub book_balance: i64,
    /// Lines of the statement without an entry in the books.
    pub open_lines: i64,
    pub open_lines_paise: i64,
    /// Entries of the books that are not on the statement yet.
    pub open_entries: i64,
    pub open_entries_paise: i64,
}

pub type ChequeRow = s::ChequeRow;
#[uniffi::remote(Record)]
pub struct ChequeRow {
    pub payment_id: String,
    pub number: String,
    pub party_name: String,
    pub incoming: bool,
    pub amount_paise: i64,
    pub reference: String,
    pub cheque_date: Date,
    /// waiting, cleared or bounced
    pub state: String,
}

pub type AccountRow = s::AccountRow;
#[uniffi::remote(Record)]
pub struct AccountRow {
    pub id: String,
    pub code: String,
    pub name: String,
    /// asset, liability, equity, income or expense
    pub kind: String,
    /// The name of a built-in account is translated.
    pub built_in: bool,
    /// Cash, bank and similar.
    pub money: bool,
    /// Documents write into it, so it takes no entries by hand.
    pub protected: bool,
    pub last4: String,
    /// Debit less credit.
    pub balance_paise: i64,
}

pub type VoucherKind = s::VoucherKind;
#[uniffi::remote(Enum)]
pub enum VoucherKind {
    Journal,
    /// Between cash, bank and similar.
    Contra,
    /// Balances from before the app. The other side is "Opening balance".
    Opening,
}

pub type VoucherLine = s::VoucherLine;
#[uniffi::remote(Record)]
pub struct VoucherLine {
    pub account_id: String,
    /// Above zero is debit, below zero is credit.
    pub amount_paise: i64,
}

pub type VoucherInput = s::VoucherInput;
#[uniffi::remote(Record)]
pub struct VoucherInput {
    pub id: String,
    pub kind: VoucherKind,
    /// None is today.
    pub date: Option<Date>,
    pub lines: Vec<VoucherLine>,
    pub notes: String,
}

pub type VoucherRow = s::VoucherRow;
#[uniffi::remote(Record)]
pub struct VoucherRow {
    pub id: String,
    /// journal, contra, opening, shift or year_close
    pub kind: String,
    pub number: String,
    pub date: Date,
    pub notes: String,
    pub cancelled: bool,
    pub cancel_reason: String,
    pub lines: Vec<VoucherEntry>,
}

pub type VoucherEntry = s::VoucherEntry;
#[uniffi::remote(Record)]
pub struct VoucherEntry {
    pub code: String,
    pub name: String,
    pub built_in: bool,
    pub amount_paise: i64,
}

pub type YearRow = s::YearRow;
#[uniffi::remote(Record)]
pub struct YearRow {
    /// 26-27
    pub fy: String,
    pub first_day: Date,
    pub last_day: Date,
    pub closed: bool,
    /// The year is over and every earlier one is closed.
    pub can_close: bool,
}

pub type GovernmentNumber = s::GovernmentNumber;
#[uniffi::remote(Record)]
pub struct GovernmentNumber {
    /// irn or eway_bill
    pub kind: String,
    pub number: String,
    pub ack_number: String,
    pub date: Option<Date>,
    pub valid_until: Option<Date>,
    pub signed_qr: String,
    pub cancelled: bool,
}

pub type TransportInput = s::TransportInput;
#[uniffi::remote(Record)]
pub struct TransportInput {
    pub purpose: String,
    pub mode: String,
    pub transporter_id: String,
    pub transporter_name: String,
    pub doc_no: String,
    pub doc_date: Option<Date>,
    pub vehicle_no: String,
    pub distance_km: i64,
    pub ship_to: Option<ShipTo>,
}

pub type ShipTo = s::ShipTo;
#[uniffi::remote(Record)]
pub struct ShipTo {
    pub name: String,
    pub address: String,
    pub city: String,
    pub pin: String,
    pub state_code: String,
}

pub type Papers = s::Papers;
#[uniffi::remote(Record)]
pub struct Papers {
    pub transport: TransportInput,
    pub numbers: Vec<GovernmentNumber>,
    /// The kind of document and customer gets an e-invoice when the business has to make them.
    pub einvoice_possible: bool,
    pub eway_possible: bool,
    /// Value above the limit of the e-way bill.
    pub eway_likely: bool,
}

pub type GstSettings = s::GstSettings;
#[uniffi::remote(Record)]
pub struct GstSettings {
    /// Turnover of the last financial year above 5 crore: longer HSN codes, and e-invoices.
    pub over_5_crore: bool,
    /// 10 crore or more: an e-invoice must be reported within 30 days.
    pub over_10_crore: bool,
    /// Returns for three months at once (QRMP scheme).
    pub quarterly: bool,
}

pub type ReturnRow = s::ReturnRow;
#[uniffi::remote(Record)]
pub struct ReturnRow {
    /// gstr1 or gstr3b
    pub form: String,
    pub from: Date,
    pub to: Date,
    pub file_made_ms: Option<i64>,
    /// Number from the portal. Empty: not filed as far as this app knows.
    pub ack_number: String,
    pub filed_on: Option<Date>,
}

pub type PackSettings = s::PackSettings;
#[uniffi::remote(Record)]
pub struct PackSettings {
    /// None follows the kind of business.
    pub pharmacy: Option<bool>,
    pub ayurveda: Option<bool>,
    /// Numbers of the drug licences, as they must be printed.
    pub drug_licence: String,
    pub pharmacist: String,
    pub pharmacist_reg_no: String,
    pub ayush_licence: String,
    pub food_licence: String,
}

pub type MedicineDetails = s::MedicineDetails;
#[uniffi::remote(Record)]
pub struct MedicineDetails {
    /// Composition with strength: "Paracetamol 500 mg + Caffeine 65 mg".
    pub salt: String,
    /// Empty, G, H, H1 or X.
    pub schedule: String,
    /// Tablet, syrup, churna, vati, taila, ...
    pub dose_form: String,
    pub pack_size: String,
    /// Empty, classical or proprietary.
    pub ayurveda_kind: String,
    /// Book of a classical medicine.
    pub reference_book: String,
    pub licence_no: String,
    pub ingredients: String,
    pub shelf_life_months: Option<i64>,
    /// Keys of label points that somebody has looked at on the real label.
    pub label_seen: Vec<String>,
}

pub type LabelPoint = s::LabelPoint;
#[uniffi::remote(Record)]
pub struct LabelPoint {
    pub key: String,
    pub done: bool,
    /// Known from the product. The others are ticked by hand.
    pub automatic: bool,
}

pub type HealthLook = s::HealthLook;
#[uniffi::remote(Record)]
pub struct HealthLook {
    pub user: String,
    /// bill, print or register, with the number or the period.
    pub what: String,
    pub at_ms: i64,
}

pub type ScaleSettings = s::ScaleSettings;
#[uniffi::remote(Record)]
pub struct ScaleSettings {
    /// First two digits, "20" to "29". Empty: no scale.
    pub prefix: String,
    /// Digits of the item code. The other digits before the last one are the weight or price.
    pub item_digits: u32,
    /// The value is a price in paise and not a weight in grams.
    pub holds_price: bool,
}

pub type Attachment = s::Attachment;
#[uniffi::remote(Record)]
pub struct Attachment {
    pub id: String,
    pub name: String,
    /// Key of the picture.
    pub picture: String,
    pub created_ms: i64,
}

pub type LabelPaper = bos_render::LabelPaper;
#[uniffi::remote(Enum)]
pub enum LabelPaper {
    Sheet65,
    Sheet40,
    Sheet24,
    Roll50,
    Roll38,
}

pub type ClaimCheck = bos_compliance_in::medicine::ClaimCheck;
#[uniffi::remote(Record)]
pub struct ClaimCheck {
    pub promises: Vec<String>,
    pub illnesses: Vec<String>,
}
