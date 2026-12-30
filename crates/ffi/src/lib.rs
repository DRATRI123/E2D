//! The only surface that the Android app sees. It converts types and holds no business rules.
mod types;

pub use types::*;

use bos_compliance_in::STATES;
use bos_domain::{Qty, format, parse_scaled};
use bos_render::{Language, bill_pdf};
use bos_storage_sqlite::{Env, Error, Store};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

uniffi::setup_scaffolding!();

struct SystemEnv;

impl Env for SystemEnv {
    fn now_ms(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64)
    }
    fn random(&self) -> [u8; 16] {
        let mut b = [0; 16];
        getrandom::fill(&mut b).expect("the system has random numbers");
        b
    }
}

#[derive(uniffi::Object)]
pub struct Core {
    store: Mutex<Store>,
}

type Cursor = Option<Vec<String>>;

/// Name and id of the last row on the previous page.
fn cursor(after: &Cursor) -> Option<(&str, &str)> {
    match after.as_deref() {
        Some([name, id]) => Some((name, id)),
        _ => None,
    }
}

fn list<A, B: From<A>>(rows: Vec<A>) -> Vec<B> {
    rows.into_iter().map(Into::into).collect()
}

impl Core {
    fn lock(&self) -> MutexGuard<'_, Store> {
        // A panic cannot leave the store half changed: open transactions roll back.
        self.store.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[uniffi::export]
impl Core {
    /// Opens the encrypted database. The key is 32 bytes from the phone's keystore.
    #[uniffi::constructor]
    pub fn open(path: String, key: Vec<u8>) -> Result<Arc<Self>> {
        let key: [u8; 32] = key
            .try_into()
            .map_err(|_| CoreError::from(Error::CannotOpen))?;
        let store = Store::open(path.as_ref(), &key, Box::new(SystemEnv))?;
        Ok(Arc::new(Self {
            store: Mutex::new(store),
        }))
    }

    pub fn new_id(&self) -> String {
        self.lock().new_id()
    }

    pub fn business(&self) -> Result<Option<Business>> {
        Ok(self.lock().business()?.map(Into::into))
    }
    pub fn setup_business(&self, business: Business) -> Result<()> {
        Ok(self.lock().setup_business(&business.into())?)
    }
    pub fn update_business(&self, business: Business) -> Result<()> {
        Ok(self.lock().update_business(&business.into())?)
    }

    pub fn setting(&self, key: String) -> Result<Option<String>> {
        Ok(self.lock().setting(&key)?)
    }
    pub fn set_setting(&self, key: String, value: String) -> Result<()> {
        Ok(self.lock().set_setting(&key, &value)?)
    }

    pub fn has_pin(&self) -> Result<bool> {
        Ok(self.lock().has_pin()?)
    }
    /// An empty new PIN removes the lock.
    pub fn set_pin(&self, current: String, new: String) -> Result<()> {
        Ok(self.lock().set_pin(&current, &new)?)
    }
    pub fn check_pin(&self, pin: String) -> Result<()> {
        Ok(self.lock().check_pin(&pin)?)
    }

    pub fn tax_categories(&self) -> Result<Vec<Choice>> {
        let rows = self.lock().tax_categories()?;
        let choice = |c: bos_storage_sqlite::TaxCategoryRow| Choice {
            code: c.code,
            name_en: c.name_en,
            name_hi: c.name_hi,
        };
        Ok(rows.into_iter().map(choice).collect())
    }

    pub fn save_product(&self, product: Product) -> Result<()> {
        Ok(self.lock().save_product(&product.into())?)
    }
    pub fn archive_product(&self, id: String) -> Result<()> {
        Ok(self.lock().archive_product(&id)?)
    }
    pub fn product(&self, id: String) -> Result<Product> {
        Ok(self.lock().product(&id)?.into())
    }
    pub fn product_by_barcode(&self, barcode: String) -> Result<Option<Product>> {
        Ok(self.lock().product_by_barcode(&barcode)?.map(Into::into))
    }
    /// `after` holds the name and id of the last row already shown.
    pub fn products(&self, query: String, after: Cursor, limit: u32) -> Result<Vec<Product>> {
        Ok(list(self.lock().products(&query, cursor(&after), limit)?))
    }
    pub fn adjust_stock(&self, product_id: String, change_e3: i64, reason: String) -> Result<()> {
        Ok(self
            .lock()
            .adjust_stock(&product_id, Qty(change_e3), &reason)?)
    }

    pub fn save_party(&self, party: Party) -> Result<()> {
        Ok(self.lock().save_party(&party.into())?)
    }
    pub fn party(&self, id: String) -> Result<Party> {
        Ok(self.lock().party(&id)?.into())
    }
    pub fn parties(&self, query: String, after: Cursor, limit: u32) -> Result<Vec<Party>> {
        Ok(list(self.lock().parties(&query, cursor(&after), limit)?))
    }

    pub fn preview_bill(&self, bill: Bill) -> Result<BillPreview> {
        let p = self.lock().preview_bill(&bill.into())?;
        let c = p.calc;
        let reason = serde_json::to_value(p.reason).map_err(Error::from)?;
        Ok(BillPreview {
            line_totals: c.lines.iter().map(|l| l.tax.total()).collect(),
            totals: Totals {
                discount: c.discount_total,
                taxable: c.sum.taxable,
                cgst: c.sum.cgst,
                sgst: c.sum.sgst,
                igst: c.sum.igst,
                round_off: c.round_off,
                payable: c.payable,
            },
            reason: reason.as_str().unwrap_or_default().to_string(),
            short: p.short,
        })
    }
    pub fn finalize_bill(&self, bill: Bill) -> Result<BillDetail> {
        Ok(self.lock().finalize_bill(&bill.into())?.into())
    }
    pub fn cancel_bill(&self, id: String, reason: String) -> Result<()> {
        Ok(self.lock().cancel_bill(&id, &reason)?)
    }
    pub fn bill(&self, id: String) -> Result<BillDetail> {
        Ok(self.lock().bill(&id)?.into())
    }
    /// Newest first. `after` is the id of the last row already shown.
    pub fn bills(
        &self,
        party_id: Option<String>,
        after: Option<String>,
        limit: u32,
    ) -> Result<Vec<BillRow>> {
        Ok(list(self.lock().bills(
            party_id.as_deref(),
            after.as_deref(),
            limit,
        )?))
    }
    pub fn record_payment(&self, bill_id: String, payment: Payment) -> Result<()> {
        Ok(self.lock().record_payment(&bill_id, &payment.into())?)
    }

    /// The bill as PDF. `language` is en, hi or both.
    pub fn bill_pdf(&self, id: String, language: String) -> Result<Vec<u8>> {
        let print = self.lock().bill(&id)?.print;
        bill_pdf(&print, Language::parse(&language)).map_err(|e| CoreError::Failed {
            code: "pdf_failed".into(),
            detail: e.to_string(),
        })
    }

    pub fn home(&self) -> Result<Home> {
        let h = self.lock().home()?;
        Ok(Home {
            sales_today: h.sales_today,
            bills_today: h.bills_today,
            received_today: h.received_today,
            receivable: h.receivable,
            low_stock: h.low_stock,
            products: h.products,
            week: h
                .week
                .iter()
                .map(|(d, a)| DaySales {
                    date: d.indian(),
                    amount: *a,
                })
                .collect(),
        })
    }

    pub fn check_data(&self) -> Result<Vec<DataProblem>> {
        let problems = self.lock().check_data()?;
        let row = |p: bos_storage_sqlite::Problem| DataProblem {
            check: p.check.into(),
            record: p.record,
        };
        Ok(problems.into_iter().map(row).collect())
    }
}

#[uniffi::export]
pub fn states() -> Vec<Choice> {
    STATES
        .iter()
        .map(|s| Choice {
            code: s.0.clone(),
            name_en: s.1.clone(),
            name_hi: s.2.clone(),
        })
        .collect()
}

/// 1,00,000.00
#[uniffi::export]
pub fn format_money(paise: i64) -> String {
    format::money(paise)
}

/// 1.5
#[uniffi::export]
pub fn format_quantity(e3: i64) -> String {
    format::quantity(Qty(e3))
}

/// Basis points as percent: 250 → 2.5
#[uniffi::export]
pub fn format_percent(bp: i64) -> String {
    format::percent(bp)
}

/// Typed text to a whole number scaled by 10^decimals. None when it is not a valid number.
#[uniffi::export]
pub fn parse_number(text: String, decimals: u32) -> Option<i64> {
    parse_scaled(&text, decimals).ok()
}
