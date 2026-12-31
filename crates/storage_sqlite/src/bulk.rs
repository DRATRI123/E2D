//! Many bills from one table, with a preview. Rows with the same bill number make one bill.
use crate::import::{ImportKind, ImportOptions, RowError, fields, number, row_error};
use crate::{BillInput, BillLineInput, Error, PaymentInput, Result, Store};
use bos_domain::{Discount, Paise, RateBp};
use bos_reports::read::Table;
use rusqlite::{OptionalExtension, params};
use sha2::{Digest, Sha256};

/// One bill of the file: made, or as it would be made.
#[derive(Debug, Clone)]
pub struct BulkBill {
    /// Row of its first line, from 0.
    pub row: usize,
    pub customer: String,
    pub lines: usize,
    pub payable: Paise,
    /// Number of the bill, once it is made.
    pub number: String,
    /// It was made from the same file before, today.
    pub already: bool,
}

#[derive(Debug, Clone, Default)]
pub struct BulkResult {
    pub bills: Vec<BulkBill>,
    pub errors: Vec<RowError>,
}

struct Draft {
    row: usize,
    customer: String,
    method: String,
    bill: BillInput,
}

/// The same file on the same day gives the same ids, so no bill is ever made twice, even when
/// the work was interrupted.
fn bill_id(day_ms: i64, file: &str, key: &str) -> String {
    let h = Sha256::digest(format!("{day_ms} {file} {key}"));
    let mut tail = [0u8; 10];
    tail.copy_from_slice(&h[..10]);
    bos_domain::new_id(day_ms, tail)
}

impl Store {
    /// Without `save` nothing is written: the bills come back as they would be made.
    pub fn bulk_bills(
        &mut self,
        table: &Table,
        o: &ImportOptions,
        save: bool,
    ) -> Result<BulkResult> {
        if o.columns.len() != fields(ImportKind::Bills).len() || o.columns[2].is_none() {
            return Err(Error::Required("item"));
        }
        let mut out = BulkResult::default();
        let drafts = self.read_bills(table, o, &mut out.errors)?;
        // What all bills together take, to warn before the first one is made.
        let mut together = BillInput::default();
        for d in drafts {
            let before = together.lines.len();
            // Bills that are made have taken their goods already.
            if save {
                together.lines.clear();
            }
            together.lines.extend(d.bill.lines.iter().cloned());
            match self.one_bill(&d, &together, save) {
                Ok(b) => out.bills.push(b),
                Err(e) => {
                    together.lines.truncate(if save { 0 } else { before });
                    out.errors.push(row_error(d.row, e)?);
                }
            }
        }
        out.errors.sort_by_key(|e| e.row);
        Ok(out)
    }

    fn one_bill(&mut self, d: &Draft, together: &BillInput, save: bool) -> Result<BulkBill> {
        let mut made = BulkBill {
            row: d.row,
            customer: d.customer.clone(),
            lines: d.bill.lines.len(),
            payable: 0,
            number: String::new(),
            already: self.document_exists(&d.bill.id)?,
        };
        let done = if made.already {
            self.bill(&d.bill.id)?
        } else {
            let mut bill = d.bill.clone();
            made.payable = self.preview_bill(&bill)?.calc.payable;
            if !d.method.is_empty() {
                bill.payments = vec![PaymentInput {
                    id: self.new_id(),
                    method: d.method.clone(),
                    amount_paise: made.payable,
                    ..Default::default()
                }];
            }
            let p = self.preview_bill(&bill)?;
            if let Some(name) = p.prescription_for.into_iter().next() {
                return Err(Error::PrescriptionNeeded(name));
            }
            if let Some(name) = p.expired.into_iter().next() {
                return Err(Error::Expired(name));
            }
            if p.over_limit > 0 {
                return Err(Error::OverLimit(p.over_limit));
            }
            if let Some(name) = self.preview_bill(together)?.short.into_iter().next() {
                let available = String::new();
                return Err(Error::NotEnoughStock { name, available });
            }
            if !save {
                return Ok(made);
            }
            self.finalize_bill(&bill)?
        };
        made.payable = done.row.payable_paise;
        made.number = done.row.number;
        Ok(made)
    }

    /// Reads the rows. A bill with a mistake in any row is left out whole.
    fn read_bills(
        &self,
        table: &Table,
        o: &ImportOptions,
        errors: &mut Vec<RowError>,
    ) -> Result<Vec<Draft>> {
        let day_ms = self.today().days() * 86_400_000;
        let text: Vec<String> = table.rows.iter().map(|r| r.join("\u{1f}")).collect();
        let file = text.join("\n");
        let mut drafts: Vec<(String, Draft, bool)> = vec![];
        let mut now: Option<usize> = None;
        for (n, row) in table.rows.iter().enumerate() {
            let get = |i: usize| {
                o.columns[i]
                    .and_then(|c| row.get(c))
                    .map_or("", |s| s.trim())
            };
            let (number, customer) = (get(0), get(1));
            // An empty number and customer continue the bill above.
            let found = if number.is_empty() {
                now.filter(|i| {
                    customer.is_empty()
                        || (drafts[*i].0.is_empty() && drafts[*i].1.customer == customer)
                })
            } else {
                drafts.iter().position(|d| d.0 == number)
            };
            let at = match found {
                Some(i) => i,
                None => {
                    let id = bill_id(day_ms, &file, &format!("{n} {number}"));
                    let draft = Draft {
                        row: n,
                        customer: customer.into(),
                        method: String::new(),
                        bill: BillInput {
                            id,
                            ..Default::default()
                        },
                    };
                    drafts.push((number.into(), draft, true));
                    drafts.len() - 1
                }
            };
            now = Some(at);
            if let Err(e) = self.read_line(&mut drafts[at].1, &get) {
                drafts[at].2 = false;
                errors.push(row_error(n, e)?);
            }
        }
        Ok(drafts.into_iter().filter(|d| d.2).map(|d| d.1).collect())
    }

    fn read_line<'t>(&self, d: &mut Draft, get: &dyn Fn(usize) -> &'t str) -> Result<()> {
        let customer = get(1);
        if !customer.is_empty() {
            let id = self.party_by_text(customer)?;
            if d.bill.party_id.as_ref().is_some_and(|p| *p != id)
                || (d.bill.party_id.is_none() && !d.bill.lines.is_empty())
            {
                return Err(Error::Invalid("customer"));
            }
            d.customer = customer.into();
            d.bill.party_id = Some(id);
        }
        let (product, unit) = self.product_by_text(get(2))?;
        let unit = if get(4).is_empty() {
            unit
        } else {
            get(4).to_string()
        };
        let qty = number(get(3), 3, "quantity")?;
        if qty <= 0 {
            return Err(Error::Invalid("quantity"));
        }
        let offer = self.offer(&product, &unit, qty, d.bill.party_id.as_deref())?;
        let price = match get(5) {
            "" => offer.unit_price_e4,
            t => number(t, 4, "price")?,
        };
        let percent = number(get(6).trim_end_matches('%'), 2, "discount")?;
        if !(0..=10_000).contains(&percent) {
            return Err(Error::Invalid("discount"));
        }
        let method = match get(7).to_lowercase().as_str() {
            "" | "credit" | "due" | "no" | "उधार" => String::new(),
            "cash" | "नकद" => "cash".into(),
            m @ ("upi" | "bank" | "card" | "cheque") => m.to_string(),
            _ => return Err(Error::Invalid("payment")),
        };
        if !method.is_empty() {
            d.method = method;
        }
        d.bill.lines.push(BillLineInput {
            product_id: product.clone(),
            qty_e3: qty,
            free_qty_e3: offer.free_qty_e3,
            unit_price_e4: price,
            price_includes_tax: self.product(&product)?.price_includes_tax,
            discount: if percent > 0 {
                Discount::Percent(RateBp(percent))
            } else {
                Discount::None
            },
            unit,
            ..Default::default()
        });
        Ok(())
    }

    /// A customer by the whole name, phone number or GSTIN. Never made silently.
    fn party_by_text(&self, text: &str) -> Result<String> {
        let digits: String = text.chars().filter(char::is_ascii_digit).collect();
        let phone = if digits.len() >= 10 {
            &digits[digits.len() - 10..]
        } else {
            "-"
        };
        let mut st = self.conn.prepare_cached(
            "SELECT id FROM parties WHERE org_id=?1 AND archived=0 AND is_customer=1
               AND (name=?2 COLLATE NOCASE OR (gstin<>'' AND gstin=upper(?2)) OR (phone<>'' AND substr(phone,-10)=?3)) LIMIT 2",
        )?;
        let ids = st
            .query_map(params![self.context()?.org, text, phone], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        match ids.as_slice() {
            [id] => Ok(id.clone()),
            [] => Err(Error::NotFound("customer")),
            _ => Err(Error::Invalid("customer")),
        }
    }

    /// A product by its barcode or whole name.
    fn product_by_text(&self, text: &str) -> Result<(String, String)> {
        if text.is_empty() {
            return Err(Error::Required("item"));
        }
        if let Some((p, unit)) = self.product_by_barcode(text)? {
            return Ok((p.id, unit));
        }
        self.conn
            .prepare_cached("SELECT id FROM products WHERE org_id=?1 AND archived=0 AND (name=?2 COLLATE NOCASE OR name_alt=?2) LIMIT 1")?
            .query_row(params![self.context()?.org, text], |r| Ok((r.get(0)?, String::new())))
            .optional()?
            .ok_or(Error::NotFound("item"))
    }
}
