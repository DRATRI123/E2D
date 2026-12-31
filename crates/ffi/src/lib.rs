//! The only surface that the Android app sees. It converts types and holds no business rules.
mod files;
mod remote;
mod types;

pub use types::*;

use bos_compliance_in::STATES;
use bos_domain::{Date, Qty, format, parse_scaled};
use bos_render::Language;
use bos_storage_sqlite::{Env, Error, Store};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

uniffi::setup_scaffolding!();

pub(crate) struct SystemEnv;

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
    path: PathBuf,
    key: [u8; 32],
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

fn key(bytes: Vec<u8>) -> Result<[u8; 32]> {
    let wrong = |_| CoreError::from(Error::CannotOpen);
    bytes.try_into().map_err(wrong)
}

impl Core {
    pub(crate) fn lock(&self) -> MutexGuard<'_, Store> {
        // A panic cannot leave the store half changed: open transactions roll back.
        self.store.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[uniffi::export]
impl Core {
    /// Opens the encrypted database. The key is 32 bytes from the phone's keystore.
    #[uniffi::constructor]
    pub fn open(path: String, key: Vec<u8>) -> Result<Arc<Self>> {
        let (path, key) = (PathBuf::from(path), crate::key(key)?);
        let store = Store::open(&path, &key, Box::new(SystemEnv))?;
        Ok(Arc::new(Self {
            store: Mutex::new(store),
            path,
            key,
        }))
    }

    pub fn today(&self) -> Date {
        self.lock().today()
    }
    pub fn new_id(&self) -> String {
        self.lock().new_id()
    }

    pub fn business(&self) -> Result<Option<Business>> {
        Ok(self.lock().business()?)
    }
    pub fn setup_business(&self, business: Business) -> Result<()> {
        Ok(self.lock().setup_business(&business)?)
    }
    pub fn update_business(&self, business: Business) -> Result<()> {
        Ok(self.lock().update_business(&business)?)
    }

    /// Places of business, each with its own GST registration.
    pub fn branches(&self) -> Result<Vec<BranchRow>> {
        Ok(self.lock().branches()?)
    }
    pub fn add_branch(&self, business: Business) -> Result<String> {
        Ok(self.lock().add_branch(&business)?)
    }
    pub fn switch_branch(&self, id: String) -> Result<()> {
        Ok(self.lock().switch_branch(&id)?)
    }

    pub fn doc_settings(&self) -> Result<DocSettings> {
        Ok(self.lock().doc_settings()?)
    }
    pub fn set_doc_settings(&self, settings: DocSettings) -> Result<()> {
        Ok(self.lock().set_doc_settings(&settings)?)
    }
    /// Saves a PNG or JPEG and returns its key.
    pub fn save_picture(&self, content: Vec<u8>) -> Result<String> {
        Ok(self.lock().save_picture(&content)?)
    }
    pub fn picture(&self, key: String) -> Result<Option<Vec<u8>>> {
        Ok(self.lock().picture(&key)?)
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

    /// What the customer owes and has paid ahead.
    pub fn opening_balance(&self, party_id: String) -> Result<i64> {
        Ok(self.lock().opening_balance(&party_id)?)
    }
    /// Above zero: the customer owes money from before. Below zero: an advance.
    pub fn set_opening_balance(&self, party_id: String, amount_paise: i64) -> Result<()> {
        Ok(self.lock().set_opening_balance(&party_id, amount_paise)?)
    }

    pub fn preview_bill(&self, bill: BillInput) -> Result<BillPreview> {
        let p = self.lock().preview_bill(&bill)?;
        let c = p.calc;
        let reason = serde_json::to_value(p.reason).map_err(Error::from)?;
        Ok(BillPreview {
            line_totals: c.lines.iter().map(|l| l.tax.total()).collect(),
            totals: Totals::new(c.sum, c.discount_total, c.round_off, c.payable),
            reason: reason.as_str().unwrap_or_default().to_string(),
            short: p.short,
            below_cost: p.below_cost,
        })
    }
    pub fn finalize_bill(&self, bill: BillInput) -> Result<BillDetail> {
        let done = self.lock().finalize_bill(&bill)?;
        Ok(BillDetail::new(done, Language::English))
    }
    /// `refund` says how money already paid goes back. Without it the money becomes an advance.
    pub fn cancel_bill(
        &self,
        id: String,
        reason: String,
        refund: Option<PaymentInput>,
    ) -> Result<()> {
        Ok(self.lock().cancel_bill(&id, &reason, refund.as_ref())?)
    }
    /// Closes an order, quotation or challan of which the rest will not follow.
    pub fn close_document(&self, id: String, reason: String) -> Result<()> {
        Ok(self.lock().close_document(&id, &reason)?)
    }
    pub fn bill(&self, id: String, hindi: bool) -> Result<BillDetail> {
        Ok(BillDetail::new(self.lock().bill(&id)?, language(hindi)))
    }
    /// Newest first. `after` is the id of the last row already shown.
    pub fn bills(
        &self,
        filter: BillFilter,
        after: Option<String>,
        limit: u32,
    ) -> Result<Vec<BillRow>> {
        Ok(self.lock().bills(&filter, after.as_deref(), limit)?)
    }
    pub fn unpaid_bills(&self, party_id: String) -> Result<Vec<BillRow>> {
        Ok(self.lock().unpaid_bills(&party_id)?)
    }

    pub fn save_draft(&self, bill: BillInput) -> Result<()> {
        Ok(self.lock().save_draft(&bill)?)
    }
    pub fn drafts(&self) -> Result<Vec<DraftRow>> {
        Ok(self.lock().drafts()?)
    }
    pub fn draft(&self, id: String) -> Result<BillInput> {
        Ok(self.lock().draft(&id)?)
    }
    pub fn delete_draft(&self, id: String) -> Result<()> {
        Ok(self.lock().delete_draft(&id)?)
    }
    /// A new document with the same content, not saved yet.
    pub fn duplicate(&self, id: String) -> Result<BillInput> {
        Ok(self.lock().duplicate(&id)?)
    }
    /// The next document made from this one, not saved yet.
    pub fn convert(&self, id: String, to: DocType) -> Result<BillInput> {
        Ok(self.lock().convert(&id, to)?)
    }

    pub fn returnable(&self, bill_id: String) -> Result<Vec<ReturnableLine>> {
        Ok(self.lock().returnable(&bill_id)?)
    }
    pub fn preview_note(&self, note: NoteInput) -> Result<NotePreview> {
        let n = self.lock().preview_note(&note)?;
        Ok(NotePreview {
            totals: Totals::new(n.tax, 0, n.round_off, n.payable),
            against_bill: n.against_bill,
        })
    }
    pub fn save_note(&self, note: NoteInput) -> Result<BillDetail> {
        let done = self.lock().save_note(&note)?;
        Ok(BillDetail::new(done, Language::English))
    }

    pub fn record_payment(&self, bill_id: String, payment: PaymentInput) -> Result<()> {
        Ok(self.lock().record_payment(&bill_id, &payment)?)
    }
    pub fn receive_payment(&self, receipt: Receipt) -> Result<()> {
        Ok(self.lock().receive_payment(&receipt.into())?)
    }
    pub fn use_advance(&self, bill_id: String, amount_paise: i64) -> Result<()> {
        Ok(self.lock().use_advance(&bill_id, amount_paise)?)
    }
    pub fn refund(&self, party_id: String, payment: PaymentInput, notes: String) -> Result<()> {
        Ok(self.lock().refund(&party_id, &payment, &notes)?)
    }
    pub fn cancel_payment(&self, id: String, reason: String) -> Result<()> {
        Ok(self.lock().cancel_payment(&id, &reason)?)
    }
    pub fn write_off(&self, bill_id: String, reason: String) -> Result<()> {
        Ok(self.lock().write_off(&bill_id, &reason)?)
    }
    pub fn payments(
        &self,
        party_id: Option<String>,
        after: Option<String>,
        limit: u32,
    ) -> Result<Vec<PaymentListRow>> {
        let store = self.lock();
        Ok(store.payments(party_id.as_deref(), after.as_deref(), limit)?)
    }
    pub fn payment(&self, id: String) -> Result<PaymentListRow> {
        Ok(self.lock().payment(&id)?)
    }

    pub fn expense_heads(&self) -> Result<Vec<ExpenseHead>> {
        Ok(self.lock().expense_heads()?)
    }
    pub fn add_expense_head(&self, name: String) -> Result<String> {
        Ok(self.lock().add_expense_head(&name)?)
    }
    pub fn save_expense(&self, expense: ExpenseInput) -> Result<()> {
        Ok(self.lock().save_expense(&expense)?)
    }
    pub fn cancel_expense(&self, id: String, reason: String) -> Result<()> {
        Ok(self.lock().cancel_expense(&id, &reason)?)
    }
    pub fn expenses(&self, after: Option<String>, limit: u32) -> Result<Vec<ExpenseRow>> {
        Ok(self.lock().expenses(after.as_deref(), limit)?)
    }

    pub fn home(&self) -> Result<Home> {
        Ok(self.lock().home()?.into())
    }
    pub fn month(&self) -> Result<Month> {
        Ok(self.lock().month()?)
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

pub(crate) fn language(hindi: bool) -> Language {
    if hindi {
        Language::Hindi
    } else {
        Language::English
    }
}

/// Word of a report or document in the language of the app. An unknown key comes back as it is.
#[uniffi::export]
pub fn label(key: String, hindi: bool) -> String {
    language(hindi).text(&key)
}

/// Moves a date by some days, for due dates and report periods.
#[uniffi::export]
pub fn add_days(date: Date, days: i64) -> Date {
    date.add_days(days)
}

/// Makes the demo business in its own database. Real data is never touched.
#[uniffi::export]
pub fn create_demo(path: String, key: Vec<u8>) -> Result<()> {
    let key = crate::key(key)?;
    Ok(bos_storage_sqlite::create_demo(
        path.as_ref(),
        &key,
        Box::new(SystemEnv),
    )?)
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
