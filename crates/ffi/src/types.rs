//! Plain records that cross the bridge. Money is in paise, prices ×10,000, quantities ×1,000.
use bos_domain::{Discount as CoreDiscount, RateBp};
use bos_storage_sqlite as s;

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum CoreError {
    /// `code` selects the translated message; `detail` fills its gap.
    #[error("{code}: {detail}")]
    Failed { code: String, detail: String },
}

impl From<s::Error> for CoreError {
    fn from(e: s::Error) -> Self {
        let (code, detail) = e.code();
        Self::Failed {
            code: code.into(),
            detail,
        }
    }
}

pub type Result<T> = std::result::Result<T, CoreError>;

#[derive(Clone, uniffi::Record)]
pub struct Business {
    pub name: String,
    pub name_alt: String,
    pub business_type: String,
    pub address: String,
    pub phone: String,
    pub registration: String,
    pub gstin: String,
    pub state_code: Option<String>,
}

impl From<Business> for s::BusinessInput {
    fn from(b: Business) -> Self {
        Self {
            name: b.name,
            name_alt: b.name_alt,
            business_type: b.business_type,
            address: b.address,
            phone: b.phone,
            registration: b.registration,
            gstin: b.gstin,
            state_code: b.state_code,
        }
    }
}

impl From<s::Business> for Business {
    fn from(b: s::Business) -> Self {
        Self {
            name: b.name,
            name_alt: b.name_alt,
            business_type: b.business_type,
            address: b.address,
            phone: b.phone,
            registration: b.registration,
            gstin: b.gstin,
            state_code: b.state_code,
        }
    }
}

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
    /// Read only: worked out from the ledger.
    pub due_paise: i64,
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
            due_paise: r.due_paise,
        }
    }
}

#[derive(Clone, uniffi::Enum)]
pub enum Discount {
    None,
    Amount { paise: i64 },
    Percent { bp: i64 },
}

impl From<Discount> for CoreDiscount {
    fn from(d: Discount) -> Self {
        match d {
            Discount::None => Self::None,
            Discount::Amount { paise } => Self::Amount(paise),
            Discount::Percent { bp } => Self::Percent(RateBp(bp)),
        }
    }
}

#[derive(Clone, uniffi::Record)]
pub struct BillLine {
    pub product_id: String,
    pub qty_e3: i64,
    pub free_qty_e3: i64,
    pub unit_price_e4: i64,
    pub price_includes_tax: bool,
    pub discount: Discount,
}

#[derive(Clone, uniffi::Record)]
pub struct Payment {
    pub id: String,
    pub method: String,
    pub amount_paise: i64,
    pub reference: String,
}

impl From<Payment> for s::PaymentInput {
    fn from(p: Payment) -> Self {
        Self {
            id: p.id,
            method: p.method,
            amount_paise: p.amount_paise,
            reference: p.reference,
        }
    }
}

#[derive(Clone, uniffi::Record)]
pub struct Bill {
    pub id: String,
    pub party_id: Option<String>,
    pub lines: Vec<BillLine>,
    pub discount: Discount,
    pub notes: String,
    pub oversell_reason: Option<String>,
    pub payment: Option<Payment>,
}

impl From<Bill> for s::BillInput {
    fn from(b: Bill) -> Self {
        Self {
            id: b.id,
            party_id: b.party_id,
            lines: b
                .lines
                .into_iter()
                .map(|l| s::BillLineInput {
                    product_id: l.product_id,
                    qty_e3: l.qty_e3,
                    free_qty_e3: l.free_qty_e3,
                    unit_price_e4: l.unit_price_e4,
                    price_includes_tax: l.price_includes_tax,
                    discount: l.discount.into(),
                })
                .collect(),
            discount: b.discount.into(),
            notes: b.notes,
            oversell_reason: b.oversell_reason,
            payment: b.payment.map(Into::into),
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

#[derive(uniffi::Record)]
pub struct BillPreview {
    /// Amount with tax, one per line.
    pub line_totals: Vec<i64>,
    pub totals: Totals,
    /// same_state, other_state, at_shop, not_registered, composition_scheme, all_items_exempt
    pub reason: String,
    pub short: Vec<String>,
}

#[derive(uniffi::Enum)]
pub enum BillStatus {
    Unpaid,
    PartlyPaid,
    Paid,
    Cancelled,
}

#[derive(uniffi::Record)]
pub struct BillRow {
    pub id: String,
    pub number: String,
    /// dd-mm-yyyy
    pub date: String,
    pub buyer_name: String,
    pub payable: i64,
    pub due: i64,
    pub status: BillStatus,
}

impl From<s::BillRow> for BillRow {
    fn from(r: s::BillRow) -> Self {
        use bos_documents::PaymentStatus as P;
        let cancelled = r.status == P::Cancelled;
        Self {
            id: r.id,
            number: r.number,
            date: r.date.indian(),
            buyer_name: r.buyer_name,
            payable: r.payable_paise,
            due: if cancelled {
                0
            } else {
                r.payable_paise - r.paid_paise
            },
            status: match r.status {
                P::Unpaid => BillStatus::Unpaid,
                P::PartlyPaid => BillStatus::PartlyPaid,
                P::Paid => BillStatus::Paid,
                P::Cancelled => BillStatus::Cancelled,
            },
        }
    }
}

#[derive(uniffi::Record)]
pub struct BillItem {
    pub name: String,
    pub qty_e3: i64,
    pub unit: String,
    pub unit_price_e4: i64,
    pub rate_bp: i64,
    pub total: i64,
}

#[derive(uniffi::Record)]
pub struct PaymentRow {
    pub date: String,
    pub method: String,
    pub amount: i64,
    pub reference: String,
}

#[derive(uniffi::Record)]
pub struct BillDetail {
    pub row: BillRow,
    pub bill_of_supply: bool,
    pub buyer_phone: String,
    pub items: Vec<BillItem>,
    pub totals: Totals,
    pub payments: Vec<PaymentRow>,
    pub cancel_reason: String,
}

impl From<s::BillDetail> for BillDetail {
    fn from(d: s::BillDetail) -> Self {
        let p = d.print;
        Self {
            row: d.row.into(),
            bill_of_supply: p.doc_type == bos_documents::DocType::BillOfSupply,
            buyer_phone: p.buyer.phone,
            items: p
                .lines
                .into_iter()
                .map(|l| BillItem {
                    name: l.name,
                    qty_e3: l.qty.0 + l.free_qty.0,
                    unit: l.unit,
                    unit_price_e4: l.unit_price,
                    rate_bp: l.rate_bp,
                    total: l.total,
                })
                .collect(),
            totals: Totals {
                discount: p.discount_total,
                taxable: p.taxable,
                cgst: p.cgst,
                sgst: p.sgst,
                igst: p.igst,
                round_off: p.round_off,
                payable: p.payable,
            },
            payments: d
                .payments
                .into_iter()
                .map(|p| PaymentRow {
                    date: p.date.indian(),
                    method: p.method,
                    amount: p.amount_paise,
                    reference: p.reference,
                })
                .collect(),
            cancel_reason: d.cancel_reason,
        }
    }
}

#[derive(uniffi::Record)]
pub struct DaySales {
    /// dd-mm-yyyy
    pub date: String,
    pub amount: i64,
}

#[derive(uniffi::Record)]
pub struct Home {
    pub sales_today: i64,
    pub bills_today: i64,
    pub received_today: i64,
    pub receivable: i64,
    pub low_stock: i64,
    pub products: i64,
    pub week: Vec<DaySales>,
}

#[derive(uniffi::Record)]
pub struct DataProblem {
    pub check: String,
    pub record: String,
}
