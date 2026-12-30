use crate::catalog::{ProductRow, above_mrp, tax_rate};
use crate::db::{Action, Change, rows_json};
use crate::journal::Source;
use crate::payments::PaymentInput;
use crate::setup::{Business, business, clean};
use crate::stock::Movement;
use crate::{Error, Result, Store};
use bos_compliance_in::{Decision, Registration, SupplyReason, decide};
use bos_documents::{
    Contact, DocType, PaymentStatus, PrintBill, PrintLine, PrintTax, number, status,
};
use bos_domain::*;
use bos_ledger::{Account, cost_of_sale, sale, stock_change};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

#[derive(Debug, Clone)]
pub struct BillLineInput {
    pub product_id: String,
    pub qty_e3: i64,
    pub free_qty_e3: i64,
    pub unit_price_e4: i64,
    pub price_includes_tax: bool,
    pub discount: Discount,
}

#[derive(Debug, Clone)]
pub struct BillInput {
    /// From `new_id`. Sending the same id twice makes one bill.
    pub id: String,
    /// None is a walk-in customer.
    pub party_id: Option<String>,
    pub lines: Vec<BillLineInput>,
    pub discount: Discount,
    pub notes: String,
    /// Reason for selling more than the recorded stock, when the user allowed it.
    pub oversell_reason: Option<String>,
    /// Money taken together with the bill.
    pub payment: Option<PaymentInput>,
}

#[derive(Debug, Clone)]
pub struct BillPreview {
    pub calc: InvoiceCalc,
    pub reason: SupplyReason,
    pub doc_type: DocType,
    /// Names of items that are not in stock in this quantity.
    pub short: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct BillRow {
    pub id: String,
    pub number: String,
    pub date: Date,
    pub buyer_name: String,
    pub payable_paise: Paise,
    pub paid_paise: Paise,
    pub status: PaymentStatus,
}

#[derive(Debug, Clone)]
pub struct PaymentRow {
    pub date: Date,
    pub method: String,
    pub amount_paise: Paise,
    pub reference: String,
}

#[derive(Debug, Clone)]
pub struct BillDetail {
    pub row: BillRow,
    pub print: PrintBill,
    pub payments: Vec<PaymentRow>,
    pub cancel_reason: String,
}

/// A bill with prices, tax rates and document type worked out, before anything is saved.
struct Prepared {
    products: Vec<ProductRow>,
    rates: Vec<i64>,
    calc: InvoiceCalc,
    decision: Decision,
    doc_type: DocType,
    seller: Business,
    buyer: Contact,
}

fn prepare(s: &Store, bill: &BillInput) -> Result<Prepared> {
    let today = s.today();
    let seller = business(&s.conn, &s.context()?)?;
    let registration =
        Registration::parse(&seller.registration).ok_or(Error::Invalid("registration"))?;
    let buyer = match &bill.party_id {
        None => Contact::default(),
        Some(id) => {
            let p = s.party(id)?.party;
            Contact {
                name: p.name,
                name_alt: p.name_alt,
                address: p.address,
                phone: p.phone,
                gstin: p.gstin,
                state_code: p.state_code.unwrap_or_default(),
            }
        }
    };
    let (mut products, mut rates, mut lines) = (vec![], vec![], vec![]);
    let mut all_exempt = !bill.lines.is_empty();
    for l in &bill.lines {
        let p = s.product(&l.product_id)?;
        let (rate, exempt) = tax_rate(&s.conn, &p.tax_category, today)?;
        all_exempt &= exempt;
        let charged = if registration == Registration::Regular {
            rate
        } else {
            0
        };
        if above_mrp(l.unit_price_e4, l.price_includes_tax, charged, p.mrp_paise) {
            return Err(Error::AboveMrp(p.name));
        }
        lines.push(LineInput {
            qty: Qty(l.qty_e3),
            free_qty: Qty(l.free_qty_e3),
            unit_price: Price(l.unit_price_e4),
            price_includes_tax: l.price_includes_tax,
            discount: l.discount,
            rate: RateBp(charged),
        });
        rates.push(charged);
        products.push(p);
    }
    let buyer_state = (!buyer.state_code.is_empty()).then_some(buyer.state_code.as_str());
    let decision = decide(
        registration,
        seller.state_code.as_deref(),
        buyer_state,
        all_exempt,
    )?;
    let calc = calculate(&InvoiceInput {
        lines,
        charges: vec![],
        discount: bill.discount,
        supply: decision.supply,
        round_to_rupee: true,
    })?;
    let doc_type = if decision.bill_of_supply {
        DocType::BillOfSupply
    } else {
        DocType::TaxInvoice
    };
    Ok(Prepared {
        products,
        rates,
        calc,
        decision,
        doc_type,
        seller,
        buyer,
    })
}

/// The plain name of a unit enum value, as it is stored.
fn tag<T: serde::Serialize>(v: &T) -> Result<String> {
    Ok(serde_json::to_value(v)?
        .as_str()
        .unwrap_or_default()
        .to_string())
}

impl Store {
    /// Totals while the user is typing. Saves nothing.
    pub fn preview_bill(&self, bill: &BillInput) -> Result<BillPreview> {
        let p = prepare(self, bill)?;
        let mut short: Vec<String> = vec![];
        for (i, prod) in p.products.iter().enumerate() {
            let wanted: i64 = (0..p.products.len())
                .filter(|&j| p.products[j].id == prod.id)
                .map(|j| p.calc.lines[j].stock_qty.0)
                .sum();
            let first = p.products[..i].iter().all(|q| q.id != prod.id);
            if first && prod.track_stock && wanted > prod.stock_e3 {
                short.push(prod.name.clone());
            }
        }
        Ok(BillPreview {
            calc: p.calc,
            reason: p.decision.reason,
            doc_type: p.doc_type,
            short,
        })
    }

    /// Makes the bill final: number, document, stock, ledger, payment, change log and outbox
    /// are written together or not at all.
    pub fn finalize_bill(&mut self, bill: &BillInput) -> Result<BillDetail> {
        if self.bill_exists(&bill.id)? {
            return self.bill(&bill.id);
        }
        let p = prepare(self, bill)?;
        self.action(|a| a.save_bill(bill, &p))?;
        self.bill(&bill.id)
    }

    fn bill_exists(&self, id: &str) -> Result<bool> {
        Ok(self
            .conn
            .query_row("SELECT count(*) FROM documents WHERE id=?1", [id], |r| {
                Ok(r.get::<_, i64>(0)? > 0)
            })?)
    }

    /// Cancels by reversal. The bill and its number stay.
    pub fn cancel_bill(&mut self, id: &str, reason: &str) -> Result<()> {
        let reason = clean(reason);
        if reason.is_empty() {
            return Err(Error::Required("reason"));
        }
        self.action(|a| a.cancel(id, &reason))
    }

    /// Newest first. `after` is the id of the last row of the previous page.
    pub fn bills(
        &self,
        party: Option<&str>,
        after: Option<&str>,
        limit: u32,
    ) -> Result<Vec<BillRow>> {
        let c = self.context()?;
        // "+" stops SQLite from choosing the date index and then sorting every bill.
        let one_party = if party.is_some() {
            "d.party_id=?2"
        } else {
            "?2 IS NULL"
        };
        let mut st = self.conn.prepare_cached(&format!(
            "SELECT d.id,d.number,d.doc_date,d.buyer_name,d.payable_paise,s.paid_paise,s.cancelled_ms IS NOT NULL
             FROM documents d CROSS JOIN document_status s ON s.document_id=d.id
             WHERE +d.org_id=?1 AND {one_party} AND d.id<coalesce(?3,'~')
             ORDER BY d.id DESC LIMIT ?4"
        ))?;
        let rows = st.query_map(params![c.org, party, after, limit], bill_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn bill(&self, id: &str) -> Result<BillDetail> {
        let c = self.context()?;
        let row = self
            .conn
            .query_row(
                "SELECT d.id,d.number,d.doc_date,d.buyer_name,d.payable_paise,s.paid_paise,s.cancelled_ms IS NOT NULL
                 FROM documents d JOIN document_status s ON s.document_id=d.id WHERE d.id=?1 AND d.org_id=?2",
                [id, &c.org],
                bill_row,
            )
            .optional()?
            .ok_or(Error::NotFound("bill"))?;
        let cancel_reason = self.conn.query_row(
            "SELECT cancel_reason FROM document_status WHERE document_id=?1",
            [id],
            |r| r.get(0),
        )?;
        let mut st = self.conn.prepare_cached(
            "SELECT p.pay_date,p.method,a.amount_paise,p.reference FROM payment_allocations a
             JOIN payments p ON p.id=a.payment_id WHERE a.document_id=?1 ORDER BY p.id",
        )?;
        let payments = st
            .query_map([id], |r| {
                Ok(PaymentRow {
                    date: date_col(r, 0)?,
                    method: r.get(1)?,
                    amount_paise: r.get(2)?,
                    reference: r.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let print = print_bill(&self.conn, id, row.status == PaymentStatus::Cancelled)?;
        Ok(BillDetail {
            row,
            print,
            payments,
            cancel_reason,
        })
    }
}

fn date_col(r: &rusqlite::Row, i: usize) -> rusqlite::Result<Date> {
    let s: String = r.get(i)?;
    s.parse().map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(i, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn bill_row(r: &rusqlite::Row) -> rusqlite::Result<BillRow> {
    let (payable, paid, cancelled) = (r.get(4)?, r.get(5)?, r.get(6)?);
    Ok(BillRow {
        id: r.get(0)?,
        number: r.get(1)?,
        date: date_col(r, 2)?,
        buyer_name: r.get(3)?,
        payable_paise: payable,
        paid_paise: paid,
        status: status(cancelled, payable, paid),
    })
}

/// Reads the printed bill only from the stored document, never from today's product or party.
fn print_bill(conn: &Connection, id: &str, cancelled: bool) -> Result<PrintBill> {
    let mut st = conn.prepare_cached(
        "SELECT name,name_alt,hsn,qty_e3,free_qty_e3,unit,unit_price_e4,
                line_discount_paise+invoice_discount_paise,rate_bp,taxable_paise,cgst_paise,sgst_paise,igst_paise
         FROM document_items WHERE document_id=?1 ORDER BY line_no",
    )?;
    let mut lines: Vec<PrintLine> = vec![];
    let mut tax_rows: Vec<PrintTax> = vec![];
    let mut rows = st.query([id])?;
    while let Some(r) = rows.next()? {
        let (taxable, cgst, sgst, igst): (i64, i64, i64, i64) =
            (r.get(9)?, r.get(10)?, r.get(11)?, r.get(12)?);
        let l = PrintLine {
            name: r.get(0)?,
            name_alt: r.get(1)?,
            hsn: r.get(2)?,
            qty: Qty(r.get(3)?),
            free_qty: Qty(r.get(4)?),
            unit: r.get(5)?,
            unit_price: r.get(6)?,
            discount: r.get(7)?,
            rate_bp: r.get(8)?,
            taxable,
            total: taxable + cgst + sgst + igst,
        };
        match tax_rows
            .iter_mut()
            .find(|t| t.hsn == l.hsn && t.rate_bp == l.rate_bp)
        {
            Some(t) => {
                t.taxable += taxable;
                t.cgst += cgst;
                t.sgst += sgst;
                t.igst += igst;
            }
            None => tax_rows.push(PrintTax {
                hsn: l.hsn.clone(),
                rate_bp: l.rate_bp,
                taxable,
                cgst,
                sgst,
                igst,
            }),
        }
        lines.push(l);
    }
    let (doc_type, seller, buyer): (String, String, String) = conn.query_row(
        "SELECT doc_type,seller_json,buyer_json FROM documents WHERE id=?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let doc_type = DocType::parse(&doc_type).ok_or(Error::Invalid("document type"))?;
    let (seller, buyer) = (
        serde_json::from_str(&seller)?,
        serde_json::from_str(&buyer)?,
    );
    Ok(conn.query_row(
        "SELECT number,doc_date,registration_type,coalesce(place_of_supply,''),supply,discount_paise,
                taxable_paise,cgst_paise,sgst_paise,igst_paise,round_off_paise,payable_paise
         FROM documents WHERE id=?1",
        [id],
        |r| {
            Ok(PrintBill {
                doc_type,
                composition: r.get::<_, String>(2)? == Registration::Composition.as_str(),
                number: r.get(0)?,
                date: date_col(r, 1)?,
                seller,
                buyer,
                place_of_supply: r.get(3)?,
                inter_state: r.get::<_, String>(4)? == "inter_state",
                lines,
                tax_rows,
                discount_total: r.get(5)?,
                taxable: r.get(6)?,
                cgst: r.get(7)?,
                sgst: r.get(8)?,
                igst: r.get(9)?,
                round_off: r.get(10)?,
                payable: r.get(11)?,
                cancelled,
            })
        },
    )?)
}

impl Action<'_> {
    /// Takes the next number of this phone's series, inside the open transaction.
    fn next_number(&self, t: DocType) -> Result<String> {
        let key = params![
            self.ctx.registration,
            self.ctx.device,
            t.as_str(),
            self.today.fy_label()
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
        let text = number(&self.ctx.series, t, self.today, n)?;
        self.tx.execute(
            "INSERT INTO number_series VALUES (?1,?2,?3,?4,?5,?6,?7)
             ON CONFLICT (gst_registration_id,device_id,doc_type,fy)
             DO UPDATE SET last_number=excluded.last_number,last_date=excluded.last_date",
            params![
                self.ctx.org,
                self.ctx.registration,
                self.ctx.device,
                t.as_str(),
                self.today.fy_label(),
                n,
                self.today.to_string()
            ],
        )?;
        Ok(text)
    }

    fn save_bill(&self, bill: &BillInput, p: &Prepared) -> Result<()> {
        let c = &p.calc;
        let number = self.next_number(p.doc_type)?;
        let seller = Contact {
            name: p.seller.name.clone(),
            name_alt: p.seller.name_alt.clone(),
            address: p.seller.address.clone(),
            phone: p.seller.phone.clone(),
            gstin: p.seller.gstin.clone(),
            state_code: p.seller.state_code.clone().unwrap_or_default(),
        };
        self.tx.execute(
            "INSERT INTO documents VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,
             ?18,?19,?20,?21,?22,?23,?24,?25,?26,?27,?28)",
            params![
                bill.id, self.ctx.org, self.ctx.branch, self.ctx.registration, self.ctx.device,
                self.ctx.user, p.doc_type.as_str(), number, self.today.fy_label(), self.today.to_string(),
                bill.party_id, p.seller.registration, serde_json::to_string(&seller)?,
                serde_json::to_string(&p.buyer)?, p.buyer.name, p.buyer.gstin, p.decision.place_of_supply,
                tag(&p.decision.supply)?, tag(&p.decision.reason)?, c.discount_total, c.sum.taxable,
                c.sum.cgst, c.sum.sgst, c.sum.igst, c.round_off, c.payable, clean(&bill.notes), self.now
            ],
        )?;
        self.tx.execute(
            "INSERT INTO document_status (document_id) VALUES (?1)",
            [&bill.id],
        )?;
        let oversell = bill
            .oversell_reason
            .as_deref()
            .map(clean)
            .filter(|r| !r.is_empty());
        let mut cost = 0;
        for (i, ((l, k), prod)) in bill.lines.iter().zip(&c.lines).zip(&p.products).enumerate() {
            self.tx.prepare_cached(
                "INSERT INTO document_items VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,
                 ?17,?18,?19,?20,?21)",
            )?
            .execute(params![
                self.id(), bill.id, i as i64 + 1, prod.id, prod.name, prod.name_alt, prod.hsn, prod.unit,
                prod.tax_category, l.qty_e3, l.free_qty_e3, l.unit_price_e4, l.price_includes_tax,
                p.rates[i], k.gross, k.line_discount, k.invoice_discount, k.tax.taxable, k.tax.cgst,
                k.tax.sgst, k.tax.igst
            ])?;
            if prod.track_stock {
                let m = Movement {
                    kind: "sale",
                    product: &prod.id,
                    document: Some(&bill.id),
                    reason: oversell.as_deref().unwrap_or(""),
                };
                cost += self.issue(
                    m,
                    k.stock_qty,
                    Price(prod.purchase_price_e4),
                    oversell.is_some(),
                    &prod.name,
                )?;
            }
        }
        let source = || Source {
            kind: "document",
            id: &bill.id,
            party: bill.party_id.as_deref(),
            reverses: None,
        };
        self.post(&sale(c)?, source())?;
        self.post(&cost_of_sale(cost)?, source())?;
        let after = self.bill_json(&bill.id, "document")?;
        self.record(
            "document.finalized",
            &bill.id,
            Change {
                after,
                reason: oversell.as_deref().unwrap_or(""),
                ..Default::default()
            },
        )?;
        match &bill.payment {
            Some(pay) => self.pay(&bill.id, pay),
            None => Ok(()),
        }
    }

    fn cancel(&self, id: &str, reason: &str) -> Result<()> {
        let (paid, cancelled): (i64, bool) = self
            .tx
            .query_row(
                "SELECT s.paid_paise,s.cancelled_ms IS NOT NULL FROM document_status s
                 JOIN documents d ON d.id=s.document_id WHERE d.id=?1 AND d.org_id=?2",
                [id, &self.ctx.org],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or(Error::NotFound("bill"))?;
        if cancelled {
            return Err(Error::BillCancelled);
        }
        if paid > 0 {
            return Err(Error::BillHasPayments);
        }
        let mut st = self.tx.prepare(
            "SELECT product_id,-qty_e3,-value_paise FROM inventory_movements WHERE document_id=?1 AND kind='sale'",
        )?;
        let sold = st
            .query_map([id], |r| {
                Ok((r.get::<_, String>(0)?, Qty(r.get(1)?), r.get::<_, i64>(2)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let (mut value, mut correction) = (0, 0);
        for (product, qty, cost) in &sold {
            let m = Movement {
                kind: "sale_cancel",
                product,
                document: Some(id),
                reason,
            };
            let r = self.receive(m, *qty, *cost)?;
            value += r.stock_value;
            correction += r.cost_correction;
        }
        let mut st = self.tx.prepare(
            "SELECT e.id FROM journal_entries e WHERE e.source_type='document' AND e.source_id=?1
             AND EXISTS (SELECT 1 FROM journal_lines l JOIN accounts a ON a.id=l.account_id
                         WHERE l.entry_id=e.id AND a.code=?2)",
        )?;
        let entries = st
            .query_map([id, Account::Receivable.code()], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for e in &entries {
            self.reverse(e, "document_cancel", id)?;
        }
        // Goods come back at the cost they left with.
        self.post(
            &stock_change(Account::CostOfGoods, value, correction)?,
            Source {
                kind: "document_cancel",
                id,
                party: None,
                reverses: None,
            },
        )?;
        self.tx.execute(
            "UPDATE document_status SET cancelled_ms=?2, cancel_reason=?3 WHERE document_id=?1",
            params![id, self.now, reason],
        )?;
        let after = self.bill_json(id, "document_cancel")?;
        self.record(
            "document.cancelled",
            id,
            Change {
                after,
                reason,
                ..Default::default()
            },
        )
    }

    fn bill_json(&self, id: &str, source: &str) -> Result<Value> {
        Ok(json!({
            "documents": rows_json(&self.tx, "documents", "id", id)?,
            "document_items": rows_json(&self.tx, "document_items", "document_id", id)?,
            "document_status": rows_json(&self.tx, "document_status", "document_id", id)?,
            "inventory_movements": rows_json(&self.tx, "inventory_movements", "document_id", id)?,
            "journal": self.journal_json(source, id)?,
        }))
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
