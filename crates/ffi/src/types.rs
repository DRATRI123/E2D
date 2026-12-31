//! Plain records that cross the bridge. Money is in paise, prices ×10,000, quantities ×1,000.
use bos_documents::PrintBill;
use bos_domain::{Date, Tax};
use bos_render::Language;
use bos_reports::{Cell, Report as CoreReport};
use bos_storage_sqlite as s;

pub use crate::{files::ImportTable, remote::*, remote_more::*};

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum CoreError {
    /// `code` selects the translated message; `detail` fills its gap.
    #[error("{code}: {detail}")]
    Failed { code: String, detail: String },
    /// The person lacks a right. Somebody with more rights can allow it with an approval.
    #[error("not_allowed")]
    NotAllowed {
        entity: String,
        needs: Vec<s::AskedNeed>,
    },
}

impl From<bos_client::Fault> for CoreError {
    fn from(e: bos_client::Fault) -> Self {
        let code = e.code();
        match e {
            bos_client::Fault::Store(e) => e.into(),
            _ => Self::Failed {
                code,
                detail: String::new(),
            },
        }
    }
}

impl From<s::Error> for CoreError {
    fn from(e: s::Error) -> Self {
        if let s::Error::NotAllowed { entity, needs } = e {
            return Self::NotAllowed {
                entity,
                needs: crate::list(needs),
            };
        }
        let (code, detail) = e.code();
        Self::Failed {
            code: code.into(),
            detail,
        }
    }
}

pub type Result<T> = std::result::Result<T, CoreError>;

/// A choice with its name in both app languages.
#[derive(uniffi::Record)]
pub struct Choice {
    pub code: String,
    pub name_en: String,
    pub name_hi: String,
}

#[derive(Clone, uniffi::Record)]
pub struct Product {
    pub id: String,
    pub name: String,
    pub name_alt: String,
    pub barcode: String,
    pub hsn: String,
    pub unit: String,
    pub tax_category: String,
    pub track_stock: bool,
    pub selling_price_e4: i64,
    pub price_includes_tax: bool,
    pub purchase_price_e4: i64,
    pub mrp_paise: Option<i64>,
    pub low_stock_e3: i64,
    /// Stock on hand. When a product is created this is its opening stock.
    pub stock_e3: i64,
    pub stock_value_paise: i64,
    /// Read only: promised in open sales orders.
    pub reserved_e3: i64,
    /// none, batch, expiry or serial
    #[uniffi(default = "none")]
    pub tracking: String,
    #[uniffi(default = "")]
    pub sku: String,
    #[uniffi(default = "")]
    pub category: String,
    #[uniffi(default = "")]
    pub brand: String,
    #[uniffi(default = "")]
    pub manufacturer: String,
    #[uniffi(default = "")]
    pub description: String,
    /// The MRP is for this much of the product's own unit.
    #[uniffi(default = 1000)]
    pub pack_base_e3: i64,
    /// Read only.
    #[uniffi(default = false)]
    pub is_combo: bool,
    #[uniffi(default = "")]
    pub rack: String,
}

/// Everything on the product form.
#[derive(Clone, uniffi::Record)]
pub struct ProductDetails {
    pub product: Product,
    /// Batch of the opening stock.
    #[uniffi(default = None)]
    pub opening_batch: Option<BatchInput>,
    #[uniffi(default = [])]
    pub units: Vec<UnitRow>,
    /// Parts of a set. Not empty means this product is a set.
    #[uniffi(default = [])]
    pub parts: Vec<ComboPart>,
}

/// A scanned code belongs to a product, or to one of its units.
#[derive(Clone, uniffi::Record)]
pub struct Scanned {
    pub product: Product,
    /// Empty is the product's own unit.
    pub unit: String,
    /// Weight from the label of a scale.
    pub qty_e3: Option<i64>,
}

impl From<ProductDetails> for s::ProductInput {
    fn from(f: ProductDetails) -> Self {
        Self {
            opening_batch: f.opening_batch.unwrap_or_default(),
            units: f.units,
            parts: f.parts,
            ..f.product.into()
        }
    }
}

impl From<Product> for s::ProductInput {
    fn from(p: Product) -> Self {
        Self {
            id: p.id,
            name: p.name,
            name_alt: p.name_alt,
            barcode: p.barcode,
            hsn: p.hsn,
            unit: p.unit,
            tax_category: p.tax_category,
            track_stock: p.track_stock,
            selling_price_e4: p.selling_price_e4,
            price_includes_tax: p.price_includes_tax,
            purchase_price_e4: p.purchase_price_e4,
            mrp_paise: p.mrp_paise,
            low_stock_e3: p.low_stock_e3,
            opening_qty_e3: p.stock_e3,
            tracking: p.tracking,
            sku: p.sku,
            category: p.category,
            brand: p.brand,
            manufacturer: p.manufacturer,
            description: p.description,
            pack_base_e3: p.pack_base_e3,
            ..Default::default()
        }
    }
}

impl From<s::ProductRow> for Product {
    fn from(p: s::ProductRow) -> Self {
        Self {
            id: p.id,
            name: p.name,
            name_alt: p.name_alt,
            barcode: p.barcode,
            hsn: p.hsn,
            unit: p.unit,
            tax_category: p.tax_category,
            track_stock: p.track_stock,
            selling_price_e4: p.selling_price_e4,
            price_includes_tax: p.price_includes_tax,
            purchase_price_e4: p.purchase_price_e4,
            mrp_paise: p.mrp_paise,
            low_stock_e3: p.low_stock_e3,
            stock_e3: p.stock_e3,
            stock_value_paise: p.stock_value_paise,
            reserved_e3: p.reserved_e3,
            tracking: p.tracking,
            sku: p.sku,
            category: p.category,
            brand: p.brand,
            manufacturer: p.manufacturer,
            description: p.description,
            pack_base_e3: p.pack_base_e3,
            is_combo: p.is_combo,
            rack: p.rack,
        }
    }
}

#[derive(Clone, uniffi::Record)]
pub struct Party {
    pub id: String,
    pub name: String,
    pub name_alt: String,
    pub phone: String,
    pub gstin: String,
    pub state_code: Option<String>,
    pub address: String,
    /// normal, sez or export
    pub gst_treatment: String,
    pub credit_days: Option<i64>,
    /// Read only: worked out from the ledger.
    pub due_paise: i64,
    pub advance_paise: i64,
    /// Read only: what this business owes the party as a supplier, and paid ahead.
    #[uniffi(default = 0)]
    pub payable_paise: i64,
    #[uniffi(default = 0)]
    pub paid_ahead_paise: i64,
    #[uniffi(default = true)]
    pub is_customer: bool,
    #[uniffi(default = false)]
    pub is_supplier: bool,
    #[uniffi(default = "")]
    pub pan: String,
    /// Most this customer may owe. None: no limit.
    #[uniffi(default = None)]
    pub credit_limit_paise: Option<i64>,
    #[uniffi(default = None)]
    pub price_list_id: Option<String>,
    #[uniffi(default = "")]
    pub licence_no: String,
    #[uniffi(default = "")]
    pub city: String,
    #[uniffi(default = "")]
    pub pin: String,
}

impl From<Party> for s::PartyInput {
    fn from(p: Party) -> Self {
        Self {
            id: p.id,
            name: p.name,
            name_alt: p.name_alt,
            phone: p.phone,
            gstin: p.gstin,
            state_code: p.state_code,
            address: p.address,
            gst_treatment: p.gst_treatment,
            credit_days: p.credit_days,
            is_customer: p.is_customer,
            is_supplier: p.is_supplier,
            pan: p.pan,
            credit_limit_paise: p.credit_limit_paise,
            price_list_id: p.price_list_id,
            licence_no: p.licence_no,
            city: p.city,
            pin: p.pin,
        }
    }
}

impl From<s::PartyRow> for Party {
    fn from(r: s::PartyRow) -> Self {
        let p = r.party;
        Self {
            id: p.id,
            name: p.name,
            name_alt: p.name_alt,
            phone: p.phone,
            gstin: p.gstin,
            state_code: p.state_code,
            address: p.address,
            gst_treatment: p.gst_treatment,
            credit_days: p.credit_days,
            due_paise: r.due_paise,
            advance_paise: r.advance_paise,
            payable_paise: r.payable_paise,
            paid_ahead_paise: r.paid_ahead_paise,
            is_customer: p.is_customer,
            is_supplier: p.is_supplier,
            pan: p.pan,
            credit_limit_paise: p.credit_limit_paise,
            price_list_id: p.price_list_id,
            licence_no: p.licence_no,
            city: p.city,
            pin: p.pin,
        }
    }
}

#[derive(uniffi::Record)]
pub struct Totals {
    pub discount: i64,
    pub taxable: i64,
    pub cgst: i64,
    pub sgst: i64,
    pub igst: i64,
    pub round_off: i64,
    pub payable: i64,
}

impl Totals {
    pub(crate) fn new(tax: Tax, discount: i64, round_off: i64, payable: i64) -> Self {
        Self {
            discount,
            taxable: tax.taxable,
            cgst: tax.cgst,
            sgst: tax.sgst,
            igst: tax.igst,
            round_off,
            payable,
        }
    }
}

#[derive(uniffi::Record)]
pub struct BillPreview {
    /// Amount with tax, one per line, then one per charge.
    pub line_totals: Vec<i64>,
    pub totals: Totals,
    /// same_state, other_state, at_shop, not_registered, composition_scheme, all_items_exempt, ...
    pub reason: String,
    pub short: Vec<String>,
    pub below_cost: Vec<String>,
    /// Only expired or stopped batches are left of these.
    pub expired: Vec<String>,
    /// How far this bill would take the customer over the credit limit.
    pub over_limit: i64,
    /// Medicines that need a prescription.
    pub prescription_for: Vec<String>,
}

#[derive(uniffi::Record)]
pub struct PurchasePreview {
    pub line_totals: Vec<i64>,
    pub totals: Totals,
    /// GST that this business pays itself.
    pub reverse_tax: i64,
    /// GST that can be claimed back.
    pub claimable: i64,
    pub differences: Vec<Difference>,
}

#[derive(uniffi::Record)]
pub struct NotePreview {
    pub totals: Totals,
    /// Part that lowers the dues of the bill. The rest is refunded or stays as credit.
    pub against_bill: i64,
    /// Too late to lower the GST of the bill: the last day was this.
    pub late_for_gst: Option<Date>,
}

#[derive(uniffi::Record)]
pub struct BillItem {
    pub name: String,
    pub qty_e3: i64,
    pub free_qty_e3: i64,
    pub unit: String,
    pub unit_price_e4: i64,
    pub rate_bp: i64,
    pub total: i64,
}

#[derive(uniffi::Record)]
pub struct BillDetail {
    pub row: BillRow,
    pub party_id: Option<String>,
    pub buyer_phone: String,
    pub items: Vec<BillItem>,
    pub charges: Vec<BillItem>,
    pub totals: Totals,
    pub place_of_supply: String,
    pub against: String,
    pub notes: String,
    pub payments: Vec<PaymentRow>,
    pub linked: Vec<LinkedRow>,
    pub cancel_reason: String,
    pub profit: Option<i64>,
    /// Kinds this document can be turned into now.
    pub next: Vec<DocType>,
    /// Short text for a message.
    pub share_text: String,
    /// Payment request with the amount due, when a UPI id was set.
    pub upi_link: Option<String>,
}

impl BillDetail {
    pub(crate) fn new(d: s::BillDetail, lang: Language) -> Self {
        let share_text = bos_render::share_text(&d.print, lang);
        let upi_link = bos_render::upi_link(&d.print);
        let p: PrintBill = d.print;
        let tax = Tax {
            taxable: p.taxable,
            cgst: p.cgst,
            sgst: p.sgst,
            igst: p.igst,
        };
        let item = |l: bos_documents::PrintLine| BillItem {
            name: l.name,
            qty_e3: l.qty.0,
            free_qty_e3: l.free_qty.0,
            unit: l.unit,
            unit_price_e4: l.unit_price,
            rate_bp: l.rate_bp,
            total: l.total,
        };
        let charge = |c: bos_documents::PrintCharge| BillItem {
            name: c.name,
            qty_e3: 0,
            free_qty_e3: 0,
            unit: String::new(),
            unit_price_e4: 0,
            rate_bp: c.rate_bp,
            total: c.total,
        };
        Self {
            row: d.row,
            party_id: d.party_id,
            buyer_phone: p.buyer.phone,
            items: p.lines.into_iter().map(item).collect(),
            charges: p.charges.into_iter().map(charge).collect(),
            totals: Totals::new(tax, p.discount_total, p.round_off, p.payable),
            place_of_supply: p.place_of_supply,
            against: p.against.map_or(String::new(), |a| a.0),
            notes: p.notes,
            payments: d.payments,
            linked: d.linked,
            cancel_reason: d.cancel_reason,
            profit: d.profit_paise,
            next: d.next,
            share_text,
            upi_link,
        }
    }
}

/// Part of a payment for one bill.
#[derive(uniffi::Record)]
pub struct BillShare {
    pub bill_id: String,
    pub amount_paise: i64,
}

/// Money from a customer, or to a supplier, that is not tied to one bill.
#[derive(uniffi::Record)]
pub struct Receipt {
    pub side: Side,
    pub payment: PaymentInput,
    pub party_id: String,
    pub notes: String,
    /// Bills chosen by hand. The rest is an advance.
    pub bills: Vec<BillShare>,
    pub oldest_first: bool,
}

impl From<Receipt> for s::ReceiptInput {
    fn from(r: Receipt) -> Self {
        Self {
            side: r.side,
            payment: r.payment,
            party_id: r.party_id,
            notes: r.notes,
            bills: r
                .bills
                .into_iter()
                .map(|b| (b.bill_id, b.amount_paise))
                .collect(),
            oldest_first: r.oldest_first,
        }
    }
}

#[derive(uniffi::Record)]
pub struct DaySales {
    pub date: Date,
    pub amount: i64,
}

#[derive(uniffi::Record)]
pub struct Home {
    pub sales_today: i64,
    pub bills_today: i64,
    pub received_today: i64,
    pub expenses_today: i64,
    pub receivable: i64,
    pub advances: i64,
    pub payable: i64,
    pub expiring: i64,
    pub low_stock: i64,
    pub products: i64,
    pub parties: i64,
    pub drafts: i64,
    pub week: Vec<DaySales>,
}

impl From<s::Home> for Home {
    fn from(h: s::Home) -> Self {
        Self {
            sales_today: h.sales_today,
            bills_today: h.bills_today,
            received_today: h.received_today,
            expenses_today: h.expenses_today,
            receivable: h.receivable,
            advances: h.advances,
            payable: h.payable,
            expiring: h.expiring,
            low_stock: h.low_stock,
            products: h.products,
            parties: h.parties,
            drafts: h.drafts,
            week: h
                .week
                .into_iter()
                .map(|(date, amount)| DaySales { date, amount })
                .collect(),
        }
    }
}

#[derive(uniffi::Record)]
pub struct DataProblem {
    pub check: String,
    pub record: String,
}

/// Which report, for which days. `party_id` is for the statement of account.
#[derive(Clone, uniffi::Record)]
pub struct ReportQuery {
    pub key: String,
    pub party_id: Option<String>,
    pub from: Date,
    pub to: Date,
    pub compare: bool,
}

#[derive(uniffi::Record)]
pub struct ReportName {
    pub key: String,
    pub title: String,
    /// Title of the subject the report belongs to.
    pub group: String,
    /// False for reports about this moment, such as stock.
    pub has_period: bool,
}

#[derive(uniffi::Record)]
pub struct ReportColumn {
    pub title: String,
    pub number: bool,
}

#[derive(uniffi::Record)]
pub struct ReportRow {
    pub cells: Vec<String>,
    pub id: Option<String>,
}

/// A report as text, ready to show.
#[derive(uniffi::Record)]
pub struct ReportView {
    pub title: String,
    pub heading: Vec<String>,
    pub has_period: bool,
    pub columns: Vec<ReportColumn>,
    /// The first rows. Files hold all of them.
    pub rows: Vec<ReportRow>,
    pub row_count: u64,
    pub totals: Vec<String>,
    pub previous: Vec<String>,
    /// bill, product, party, payment, expense or empty
    pub link: String,
}

/// The screen shows this many rows.
const SHOWN: usize = 500;

impl ReportView {
    pub(crate) fn new(r: CoreReport, lang: Language) -> Self {
        let words = |k: &str| lang.text(k);
        let show =
            |cells: &[Cell]| -> Vec<String> { cells.iter().map(|c| c.show(&words)).collect() };
        Self {
            title: words(r.key),
            has_period: r.period.is_some(),
            columns: r
                .columns
                .iter()
                .map(|c| ReportColumn {
                    title: words(c.key),
                    number: c.is_number(),
                })
                .collect(),
            row_count: r.rows.len() as u64,
            rows: r
                .rows
                .iter()
                .take(SHOWN)
                .map(|x| ReportRow {
                    cells: show(&x.cells),
                    id: x.id.clone(),
                })
                .collect(),
            totals: show(&r.totals),
            previous: show(&r.previous),
            link: r.link.into(),
            heading: r.heading,
        }
    }
}

#[derive(uniffi::Record)]
pub struct ImportField {
    pub key: String,
    pub title: String,
}

#[derive(uniffi::Record)]
pub struct ImportSettings {
    /// Column number of each field, in the order of `import_fields`.
    pub columns: Vec<Option<u32>>,
    pub tax_category: String,
    pub price_includes_tax: bool,
}

#[derive(uniffi::Record)]
pub struct ImportError {
    /// Row number as the spreadsheet shows it.
    pub row: u32,
    pub code: String,
    pub detail: String,
}

impl From<s::RowError> for ImportError {
    fn from(e: s::RowError) -> Self {
        Self {
            // The title is row 1.
            row: e.row as u32 + 2,
            code: e.code.into(),
            detail: e.detail,
        }
    }
}

#[derive(uniffi::Record)]
pub struct ImportOutcome {
    pub added: u32,
    pub errors: Vec<ImportError>,
}
