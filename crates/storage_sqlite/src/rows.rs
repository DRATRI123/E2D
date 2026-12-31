//! Writes the rows of documents: head with its number, lines, charges, and the picture of all rows
//! for the event log. Used by sales, purchases, returns and vouchers.
use crate::billing::{ChargeLine, Part};
use crate::db::{Action, rows_json};
use crate::{Error, Result};
use bos_documents::{Contact, DocType, Extras, Side, number};
use bos_domain::*;
use bos_ledger::Amounts;
use rusqlite::{OptionalExtension, params};
use serde_json::{Value, json};

/// The fields of a new row in `documents`.
pub(crate) struct Header<'a> {
    pub id: &'a str,
    pub doc_type: DocType,
    pub party: Option<&'a str>,
    pub registration: &'a str,
    pub seller: &'a Contact,
    pub buyer: &'a Contact,
    pub place_of_supply: Option<&'a str>,
    pub supply: &'a str,
    pub reason: &'a str,
    pub discount: Paise,
    pub amounts: Amounts,
    pub notes: String,
    pub terms: String,
    pub due_date: Option<Date>,
    pub source: Option<&'a str>,
    pub extras: Extras,
    pub bought: Option<BoughtHead<'a>>,
}

/// What only the documents of a purchase have.
#[derive(Default)]
pub(crate) struct BoughtHead<'a> {
    /// Day in the books. None is today.
    pub date: Option<Date>,
    /// Number and date on the supplier's paper.
    pub ref_number: &'a str,
    pub ref_date: Option<Date>,
    pub reverse_charge: bool,
    pub claimed: bool,
}

/// The fields of a new row in `document_items`.
pub(crate) struct Item<'a> {
    pub document: &'a str,
    pub line_no: usize,
    pub product: &'a str,
    pub name: &'a str,
    pub name_alt: &'a str,
    pub hsn: &'a str,
    pub unit: &'a str,
    pub tax_category: &'a str,
    pub qty: i64,
    pub free_qty: i64,
    pub unit_price: i64,
    pub includes_tax: bool,
    pub rate: i64,
    pub gross: Paise,
    pub line_discount: Paise,
    pub invoice_discount: Paise,
    pub tax: Tax,
    pub cost: Paise,
    pub restocked: bool,
    pub unit_base: i64,
    pub mrp: Option<Paise>,
    pub parts: &'a [Part],
}

impl Action<'_> {
    /// Takes the next number of this phone's series, inside the open transaction.
    pub(crate) fn next_number(&self, t: DocType) -> Result<String> {
        self.number_for(t, self.today)
    }

    /// The year of the number follows the date in the books: a purchase may be entered late.
    fn number_for(&self, t: DocType, date: Date) -> Result<String> {
        let key = params![
            self.ctx.registration,
            self.ctx.device,
            t.as_str(),
            date.fy_label()
        ];
        let last: Option<(i64, String)> = self
            .tx
            .query_row(
                "SELECT last_number,last_date FROM number_series
                 WHERE gst_registration_id=?1 AND device_id=?2 AND doc_type=?3 AND fy=?4",
                key,
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        // A clock set back into an old year would restart an old series; the newest bill tells.
        let newest: Option<String> = self.tx.query_row(
            "SELECT max(last_date) FROM number_series WHERE device_id=?1",
            [&self.ctx.device],
            |r| r.get(0),
        )?;
        if let Some(d) = newest.and_then(|d| d.parse::<Date>().ok())
            && self.today < d
        {
            return Err(Error::DateBeforeLastBill(d));
        }
        let n = last.map_or(0, |l| l.0) + 1;
        let text = number(&self.ctx.series, t, date, n)?;
        self.tx.execute(
            "INSERT INTO number_series VALUES (?1,?2,?3,?4,?5,?6,?7)
             ON CONFLICT (gst_registration_id,device_id,doc_type,fy)
             DO UPDATE SET last_number=excluded.last_number,last_date=excluded.last_date",
            params![
                self.ctx.org,
                self.ctx.registration,
                self.ctx.device,
                t.as_str(),
                date.fy_label(),
                n,
                self.today.to_string()
            ],
        )?;
        Ok(text)
    }

    /// Writes the document row with its number, and an empty status row.
    pub(crate) fn insert_document(&self, h: &Header) -> Result<String> {
        let none = BoughtHead {
            claimed: true,
            ..Default::default()
        };
        let bought = h.bought.as_ref().unwrap_or(&none);
        let date = bought.date.unwrap_or(self.today);
        self.check_open(date)?;
        let number = self.number_for(h.doc_type, date)?;
        // The list of purchases shows and searches the supplier.
        let other = if h.doc_type.side() == Side::Supplier {
            h.seller
        } else {
            h.buyer
        };
        let a = &h.amounts;
        self.tx.prepare_cached(
            "INSERT INTO documents (id,org_id,branch_id,gst_registration_id,device_id,user_id,doc_type,number,
               fy,doc_date,party_id,registration_type,seller_json,buyer_json,buyer_name,buyer_gstin,
               place_of_supply,supply,supply_reason,discount_paise,taxable_paise,cgst_paise,sgst_paise,igst_paise,
               round_off_paise,payable_paise,notes,created_ms,due_date,terms,source_document_id,print_json,
               ref_number,ref_date,reverse_charge,credit_claimed)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,
               ?25,?26,?27,?28,?29,?30,?31,?32,?33,?34,?35,?36)",
        )?
        .execute(params![
            h.id, self.ctx.org, self.ctx.branch, self.ctx.registration, self.ctx.device, self.ctx.user,
            h.doc_type.as_str(), number, date.fy_label(), date.to_string(), h.party,
            h.registration, serde_json::to_string(h.seller)?, serde_json::to_string(h.buyer)?, other.name,
            other.gstin, h.place_of_supply, h.supply, h.reason, h.discount, a.items + a.charges, a.cgst,
            a.sgst, a.igst, a.round_off, a.payable, h.notes, self.now, h.due_date.map(|d| d.to_string()),
            h.terms, h.source, serde_json::to_string(&h.extras)?, bought.ref_number,
            bought.ref_date.map(|d| d.to_string()), bought.reverse_charge, bought.claimed
        ])?;
        self.tx.execute(
            "INSERT INTO document_status (document_id) VALUES (?1)",
            [h.id],
        )?;
        Ok(number)
    }

    /// Writes one line and returns its id.
    pub(crate) fn insert_item(&self, i: &Item) -> Result<String> {
        let id = self.id();
        self.tx.prepare_cached(
            "INSERT INTO document_items (id,document_id,line_no,product_id,name,name_alt,hsn,unit,
               tax_category_code,qty_e3,free_qty_e3,unit_price_e4,price_includes_tax,rate_bp,gross_paise,
               line_discount_paise,invoice_discount_paise,taxable_paise,cgst_paise,sgst_paise,igst_paise,
               cost_paise,restocked,unit_base_e3,mrp_paise,parts_json)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,
               ?24,?25,?26)",
        )?
        .execute(params![
            id, i.document, i.line_no as i64, i.product, i.name, i.name_alt, i.hsn, i.unit, i.tax_category,
            i.qty, i.free_qty, i.unit_price, i.includes_tax, i.rate, i.gross, i.line_discount,
            i.invoice_discount, i.tax.taxable, i.tax.cgst, i.tax.sgst, i.tax.igst, i.cost, i.restocked,
            i.unit_base, i.mrp, serde_json::to_string(i.parts)?
        ])?;
        Ok(id)
    }

    pub(crate) fn insert_charge(
        &self,
        document: &str,
        n: usize,
        c: &ChargeLine,
        rate: i64,
        t: &Tax,
    ) -> Result<()> {
        self.tx.execute(
            "INSERT INTO document_charges VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
            params![
                document,
                n as i64,
                c.name,
                c.tax_category,
                c.amount_paise,
                c.includes_tax,
                rate,
                t.taxable,
                t.cgst,
                t.sgst,
                t.igst
            ],
        )?;
        Ok(())
    }

    /// Everything that belongs to one document, for the change log.
    pub(crate) fn document_json(&self, id: &str, source: &str) -> Result<Value> {
        let rows = |table, column| rows_json(&self.tx, table, column, id);
        Ok(json!({
            "documents": rows("documents", "id")?,
            "document_items": rows("document_items", "document_id")?,
            "document_charges": rows("document_charges", "document_id")?,
            "document_status": rows("document_status", "document_id")?,
            "document_links": self.links_json(id)?,
            "item_batches": self.item_rows("item_batches", id)?,
            "item_serials": self.item_rows("item_serials", id)?,
            "inventory_movements": rows("inventory_movements", "document_id")?,
            "journal": self.journal_json(source, id)?,
        }))
    }

    /// Rows of a table that hangs on the lines of a document.
    fn item_rows(&self, table: &str, id: &str) -> Result<Value> {
        let mut out = vec![];
        for item in self.items_of(id)? {
            if let Value::Array(rows) = rows_json(&self.tx, table, "item_id", &item)? {
                out.extend(rows);
            }
        }
        Ok(out.into())
    }

    /// Entries of one source with their lines.
    pub(crate) fn journal_json(&self, source: &str, id: &str) -> Result<Value> {
        let mut st = self.tx.prepare_cached(
            "SELECT id FROM journal_entries WHERE source_type=?1 AND source_id=?2 ORDER BY id",
        )?;
        let ids = st
            .query_map([source, id], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        ids.iter()
            .map(|e| {
                Ok(json!({
                    "entry": rows_json(&self.tx, "journal_entries", "id", e)?[0],
                    "lines": rows_json(&self.tx, "journal_lines", "entry_id", e)?,
                }))
            })
            .collect()
    }
}
