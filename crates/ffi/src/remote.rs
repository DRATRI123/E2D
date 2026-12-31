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
    PurchaseOrder,
    GoodsReceipt,
    PurchaseInvoice,
    PurchaseReturn,
    SelfInvoice,
    ReverseCharge,
    PaymentVoucher,
    OpeningPayable,
    OpeningPaidAhead,
}

pub type Side = bos_documents::Side;
#[uniffi::remote(Enum)]
pub enum Side {
    Customer,
    Supplier,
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
    Final,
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
    PurchaseOrders,
    GoodsReceipts,
    Purchases,
    PurchaseReturns,
    ReverseCharge,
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
    Bills,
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
    /// Town and PIN code, for e-invoice and e-way bill.
    #[uniffi(default = "")]
    pub city: String,
    #[uniffi(default = "")]
    pub pin: String,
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
    /// One of the owner's bank accounts. None uses the usual account of the method.
    #[uniffi(default = None)]
    pub bank_account: Option<String>,
    /// Date written on a cheque. None is today.
    #[uniffi(default = None)]
    pub cheque_date: Option<Date>,
}

pub type PaymentListRow = s::PaymentListRow;
#[uniffi::remote(Record)]
pub struct PaymentListRow {
    pub side: Side,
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
    /// Another unit of the product, such as a strip. Empty is the product's own unit.
    #[uniffi(default = "")]
    pub unit: String,
    /// Batch chosen by the user. None takes the one that expires first.
    #[uniffi(default = None)]
    pub batch_id: Option<String>,
    #[uniffi(default = [])]
    pub serials: Vec<String>,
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

pub type Prescription = s::Prescription;
#[uniffi::remote(Record)]
pub struct Prescription {
    pub patient: String,
    #[uniffi(default = "")]
    pub patient_address: String,
    pub prescriber: String,
    #[uniffi(default = "")]
    pub prescriber_reg_no: String,
    #[uniffi(default = "")]
    pub prescriber_address: String,
    #[uniffi(default = None)]
    pub prescribed_on: Option<Date>,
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
    /// Reason for selling an expired batch. A pharmacy can never do that.
    #[uniffi(default = None)]
    pub expired_reason: Option<String>,
    /// Reason for letting a customer owe more than the limit. The settings can forbid it.
    #[uniffi(default = None)]
    pub limit_reason: Option<String>,
    /// Code of a coupon. It takes the place of the discount on the bill.
    #[uniffi(default = "")]
    pub coupon: String,
    /// Money taken together with the bill. Several rows for split payment.
    pub payments: Vec<PaymentInput>,
    /// Part of the customer's advance to use for this bill.
    pub use_credit_paise: i64,
    /// Patient and doctor. Needed for some medicines.
    #[uniffi(default = None)]
    pub prescription: Option<Prescription>,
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
    /// The customer, or the supplier of a purchase.
    pub party_name: String,
    /// Number on the supplier's own paper.
    pub ref_number: String,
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
    pub mine: bool,
    pub person: String,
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
    #[uniffi(default = [])]
    pub serials: Vec<String>,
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
    /// Serial numbers of this line that can still come back.
    pub serials: Vec<String>,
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
    /// A customer over the credit limit cannot get a bill, not even with a reason.
    #[uniffi(default = false)]
    pub stop_over_limit: bool,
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
    pub purchases: Option<i64>,
    pub received: i64,
    pub expenses: Option<i64>,
    pub new_parties: i64,
    pub stock_value: Option<i64>,
    /// Unpaid bills whose due date has passed, at any time.
    pub overdue: i64,
    /// Sales without tax minus the cost of the goods sold.
    pub gross_profit: Option<i64>,
    pub net_profit: Option<i64>,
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

pub type BatchInput = s::BatchInput;
#[uniffi::remote(Record)]
pub struct BatchInput {
    #[uniffi(default = "")]
    pub batch_no: String,
    #[uniffi(default = None)]
    pub made_on: Option<Date>,
    /// Last day on which it may be used.
    #[uniffi(default = None)]
    pub expires_on: Option<Date>,
    #[uniffi(default = None)]
    pub mrp_paise: Option<i64>,
}

pub type BatchRow = s::BatchRow;
#[uniffi::remote(Record)]
pub struct BatchRow {
    pub id: String,
    pub product_id: String,
    pub product_name: String,
    pub unit: String,
    pub batch_no: String,
    pub made_on: Option<Date>,
    pub expires_on: Option<Date>,
    pub mrp_paise: Option<i64>,
    pub blocked: bool,
    pub qty_e3: i64,
}

pub type UnitRow = s::UnitRow;
#[uniffi::remote(Record)]
pub struct UnitRow {
    pub unit: String,
    /// Quantity of the product's own unit in one of these.
    pub base_qty_e3: i64,
    pub barcode: String,
    /// None is worked out from the price of the product.
    pub selling_price_e4: Option<i64>,
}

pub type ComboPart = s::ComboPart;
#[uniffi::remote(Record)]
pub struct ComboPart {
    pub product_id: String,
    pub name: String,
    pub unit: String,
    pub qty_e3: i64,
}

pub type PurchaseLine = s::PurchaseLine;
#[uniffi::remote(Record)]
pub struct PurchaseLine {
    pub product_id: String,
    /// Goods receipt: the pieces that arrived and are good.
    pub qty_e3: i64,
    pub free_qty_e3: i64,
    pub unit: String,
    pub unit_price_e4: i64,
    pub price_includes_tax: bool,
    pub discount: Discount,
    pub source_item_id: Option<String>,
    pub batch: BatchInput,
    pub serials: Vec<String>,
    /// Goods receipt: pieces that did not come, and pieces that were sent back at the door.
    pub short_e3: i64,
    pub damaged_e3: i64,
}

pub type PurchaseInput = s::PurchaseInput;
#[uniffi::remote(Record)]
pub struct PurchaseInput {
    pub id: String,
    /// Order, goods receipt or bill.
    pub doc_type: DocType,
    pub party_id: String,
    pub lines: Vec<PurchaseLine>,
    pub charges: Vec<ChargeLine>,
    pub discount: Discount,
    pub notes: String,
    pub terms: String,
    /// Number and date on the supplier's paper.
    pub ref_number: String,
    pub ref_date: Option<Date>,
    /// Day in the books. None is today.
    pub date: Option<Date>,
    pub due_date: Option<Date>,
    /// This business pays the GST to the government instead of the supplier.
    pub reverse_charge: bool,
    pub without_tax: bool,
    pub claim_credit: bool,
    /// Total printed on the supplier's bill.
    pub supplier_total: Option<i64>,
    pub source_id: Option<String>,
    pub payments: Vec<PaymentInput>,
    pub use_credit_paise: i64,
}

pub type Mismatch = s::Mismatch;
#[uniffi::remote(Enum)]
pub enum Mismatch {
    Quantity,
    Price,
    Dearer,
}

pub type Difference = s::Difference;
#[uniffi::remote(Record)]
pub struct Difference {
    pub name: String,
    pub kind: Mismatch,
    /// Quantity in thousandths, or price in 1/10000 rupee.
    pub before: i64,
    pub now: i64,
}

pub type StockReason = s::StockReason;
#[uniffi::remote(Enum)]
pub enum StockReason {
    Correction,
    Damage,
    Expiry,
    Sample,
    OwnUse,
    Drying,
}

pub type StockChange = s::StockChange;
#[uniffi::remote(Record)]
pub struct StockChange {
    pub product_id: String,
    /// Above zero adds stock. Only a correction can add.
    pub change_e3: i64,
    pub why: StockReason,
    pub reason: String,
    pub batch_id: Option<String>,
    pub batch: BatchInput,
    pub serials: Vec<String>,
}

pub type Costing = s::Costing;
#[uniffi::remote(Enum)]
pub enum Costing {
    Average,
    Fifo,
}

pub type WarehouseRow = s::WarehouseRow;
#[uniffi::remote(Record)]
pub struct WarehouseRow {
    pub id: String,
    pub name: String,
    pub current: bool,
    pub stock_value_paise: i64,
}

pub type TransferLine = s::TransferLine;
#[uniffi::remote(Record)]
pub struct TransferLine {
    pub product_id: String,
    pub batch_id: Option<String>,
    pub qty_e3: i64,
    pub serials: Vec<String>,
}

pub type TransferItem = s::TransferItem;
#[uniffi::remote(Record)]
pub struct TransferItem {
    pub name: String,
    pub batch_no: String,
    pub qty_e3: i64,
}

pub type TransferRow = s::TransferRow;
#[uniffi::remote(Record)]
pub struct TransferRow {
    pub id: String,
    pub from_name: String,
    pub to_name: String,
    pub notes: String,
    pub date: Date,
    pub received: bool,
    pub items: Vec<TransferItem>,
}

pub type CountRow = s::CountRow;
#[uniffi::remote(Record)]
pub struct CountRow {
    pub id: String,
    pub name: String,
    pub date: Date,
    pub finished: bool,
    pub items: i64,
}

pub type CountLine = s::CountLine;
#[uniffi::remote(Record)]
pub struct CountLine {
    pub product_id: String,
    pub product_name: String,
    pub unit: String,
    pub rack: String,
    pub batch_id: String,
    pub batch_no: String,
    pub expected_e3: i64,
    pub counted_e3: Option<i64>,
}

pub type StockLevel = s::StockLevel;
#[uniffi::remote(Record)]
pub struct StockLevel {
    pub product_id: String,
    pub min_e3: i64,
    pub max_e3: Option<i64>,
    pub rack: String,
}
