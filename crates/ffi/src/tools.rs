//! Prices, cash shifts, labels, bills from a table, pictures and the medicine packs.
use crate::files::{failed, write};
use crate::{Core, language, types::*};
use bos_storage_sqlite as s;
use std::sync::Arc;

#[derive(uniffi::Record)]
pub struct BulkBill {
    /// Row in the file; the title is row 1.
    pub row: u32,
    pub customer: String,
    pub lines: u32,
    pub payable: i64,
    pub number: String,
    pub already: bool,
}

#[derive(uniffi::Record)]
pub struct BulkOutcome {
    pub bills: Vec<BulkBill>,
    pub errors: Vec<ImportError>,
}

#[derive(uniffi::Record)]
pub struct LabelCount {
    pub product_id: String,
    pub count: u32,
}

/// One point of the label list with its text.
#[derive(uniffi::Record)]
pub struct LabelTask {
    pub key: String,
    pub title: String,
    pub done: bool,
    pub automatic: bool,
}

#[uniffi::export]
impl Core {
    pub fn price_lists(&self) -> Result<Vec<PriceList>> {
        Ok(self.lock().price_lists()?)
    }
    pub fn save_price_list(&self, list: PriceList) -> Result<()> {
        Ok(self.lock().save_price_list(&list)?)
    }
    pub fn archive_price_list(&self, id: String) -> Result<()> {
        Ok(self.lock().archive_price_list(&id)?)
    }
    pub fn list_prices(&self, list: String) -> Result<Vec<ListPrice>> {
        Ok(self.lock().list_prices(&list)?)
    }
    pub fn set_list_prices(
        &self,
        list: String,
        product: String,
        prices: Vec<ListPrice>,
    ) -> Result<()> {
        Ok(self.lock().set_list_prices(&list, &product, &prices)?)
    }
    pub fn schemes(&self) -> Result<Vec<Scheme>> {
        Ok(self.lock().schemes()?)
    }
    pub fn save_scheme(&self, scheme: Scheme) -> Result<()> {
        Ok(self.lock().save_scheme(&scheme)?)
    }
    pub fn archive_scheme(&self, id: String) -> Result<()> {
        Ok(self.lock().archive_scheme(&id)?)
    }
    pub fn coupons(&self) -> Result<Vec<Coupon>> {
        Ok(self.lock().coupons()?)
    }
    pub fn save_coupon(&self, coupon: Coupon) -> Result<()> {
        Ok(self.lock().save_coupon(&coupon)?)
    }
    pub fn archive_coupon(&self, id: String) -> Result<()> {
        Ok(self.lock().archive_coupon(&id)?)
    }
    /// Price and free goods for this customer and quantity, today.
    pub fn offer(
        &self,
        product: String,
        unit: String,
        qty_e3: i64,
        party: Option<String>,
    ) -> Result<Offer> {
        Ok(self
            .lock()
            .offer(&product, &unit, qty_e3, party.as_deref())?)
    }

    pub fn open_shift(&self) -> Result<Option<ShiftRow>> {
        Ok(self.lock().open_shift()?)
    }
    pub fn shifts(&self, limit: u32) -> Result<Vec<ShiftRow>> {
        Ok(self.lock().shifts(limit)?)
    }
    pub fn start_shift(&self, id: String, cash_paise: i64) -> Result<()> {
        Ok(self.lock().start_shift(&id, cash_paise)?)
    }
    pub fn close_shift(&self, counted_paise: i64, notes: String) -> Result<ShiftRow> {
        Ok(self.lock().close_shift(counted_paise, &notes)?)
    }

    pub fn scale_settings(&self) -> Result<ScaleSettings> {
        Ok(self.lock().scale_settings()?)
    }
    pub fn set_scale_settings(&self, settings: ScaleSettings) -> Result<()> {
        Ok(self.lock().set_scale_settings(&settings)?)
    }
    /// Product, unit or scale label behind a scanned code.
    pub fn scan(&self, code: String) -> Result<Option<Scanned>> {
        let found = self.lock().scan(&code)?;
        Ok(found.map(|f| Scanned {
            product: f.product.into(),
            unit: f.unit,
            qty_e3: f.qty_e3,
        }))
    }
    /// Gives an own barcode to products without one. Returns how many.
    pub fn give_barcodes(&self, products: Vec<String>) -> Result<u32> {
        Ok(self.lock().give_barcodes(&products)? as u32)
    }
    /// `skip` is the number of labels already used on the first sheet.
    pub fn labels_file(
        &self,
        wanted: Vec<LabelCount>,
        paper: LabelPaper,
        skip: u32,
        lang: String,
        path: String,
    ) -> Result<()> {
        let wanted: Vec<_> = wanted
            .into_iter()
            .map(|w| (w.product_id, w.count))
            .collect();
        let labels = self.lock().price_labels(&wanted)?;
        let pdf = bos_render::stickers_pdf(&labels, language(&lang), paper, skip as usize)
            .map_err(|e| failed("pdf_failed", e))?;
        write(&path, &pdf)
    }

    /// Bills from a table. Without `save` it only shows what would happen.
    pub fn bulk_bills(
        &self,
        table: Arc<ImportTable>,
        columns: Vec<Option<u32>>,
        save: bool,
    ) -> Result<BulkOutcome> {
        let options = s::ImportOptions {
            columns: columns.into_iter().map(|c| c.map(|n| n as usize)).collect(),
            ..Default::default()
        };
        let done = self.lock().bulk_bills(&table.table, &options, save)?;
        let bill = |b: s::BulkBill| BulkBill {
            row: b.row as u32 + 2,
            customer: b.customer,
            lines: b.lines as u32,
            payable: b.payable,
            number: b.number,
            already: b.already,
        };
        Ok(BulkOutcome {
            bills: done.bills.into_iter().map(bill).collect(),
            errors: done.errors.into_iter().map(Into::into).collect(),
        })
    }

    /// `entity` is document, payment, product or party.
    pub fn attachments(&self, entity: String, id: String) -> Result<Vec<Attachment>> {
        Ok(self.lock().attachments(&entity, &id)?)
    }
    pub fn attach(
        &self,
        entity: String,
        id: String,
        name: String,
        content: Vec<u8>,
    ) -> Result<String> {
        Ok(self.lock().attach(&entity, &id, &name, &content)?)
    }
    pub fn attachment(&self, id: String) -> Result<Vec<u8>> {
        Ok(self.lock().attachment(&id)?)
    }
    pub fn remove_attachment(&self, id: String) -> Result<()> {
        Ok(self.lock().remove_attachment(&id)?)
    }

    pub fn packs(&self) -> Result<PackSettings> {
        Ok(self.lock().packs()?)
    }
    pub fn set_packs(&self, packs: PackSettings) -> Result<()> {
        Ok(self.lock().set_packs(&packs)?)
    }
    pub fn medicine(&self, product_id: String) -> Result<MedicineDetails> {
        Ok(self.lock().medicine(&product_id)?)
    }
    pub fn save_medicine(&self, product_id: String, details: MedicineDetails) -> Result<()> {
        Ok(self.lock().save_medicine(&product_id, &details)?)
    }
    pub fn substitutes(&self, product_id: String) -> Result<Vec<Product>> {
        Ok(crate::list(self.lock().substitutes(&product_id)?))
    }
    pub fn label_check(&self, product_id: String, lang: String) -> Result<Vec<LabelTask>> {
        let task = |p: LabelPoint| LabelTask {
            title: language(&lang).text(&p.key),
            key: p.key,
            done: p.done,
            automatic: p.automatic,
        };
        Ok(self
            .lock()
            .label_check(&product_id)?
            .into_iter()
            .map(task)
            .collect())
    }
    pub fn claims(&self, text: String) -> ClaimCheck {
        self.lock().claims(&text)
    }
    /// Reading a prescription is written in the log.
    pub fn prescription(&self, document_id: String) -> Result<Option<Prescription>> {
        Ok(self.lock().prescription(&document_id)?)
    }
    pub fn health_looks(&self, limit: u32) -> Result<Vec<HealthLook>> {
        Ok(self.lock().health_looks(limit)?)
    }
}
