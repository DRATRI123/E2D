//! Unfinished documents, and new ones started from an old one.
use crate::billing::{BillInput, BillLineInput, ChargeLine};
use crate::links::rank;
use crate::{Error, Result, Store};
use bos_documents::DocType;
use bos_domain::{Discount, Paise, proportion};
use rusqlite::{OptionalExtension, params};

#[derive(Debug, Clone)]
pub struct DraftRow {
    pub id: String,
    pub doc_type: DocType,
    /// Customer name, or empty for a walk-in customer.
    pub title: String,
    pub payable_paise: Paise,
    pub updated_ms: i64,
    /// Made on this device. Another one has to be taken over first.
    pub mine: bool,
    pub person: String,
}

impl Store {
    /// Keeps an unfinished document. It has no number and touches neither stock nor ledger.
    pub fn save_draft(&mut self, bill: &BillInput) -> Result<()> {
        let c = self.context()?;
        if bill.lines.is_empty() {
            return Err(Error::Calc(bos_domain::CalcError::Empty));
        }
        if self.document_exists(&bill.id)? {
            return Err(Error::Invalid("document_type"));
        }
        let title = match &bill.party_id {
            Some(p) => self.party(p)?.party.name,
            None => String::new(),
        };
        // A half-typed bill may not add up yet. It is kept all the same.
        let payable = self.preview_bill(bill).map_or(0, |p| p.calc.payable);
        // Money is recorded only with the finished bill.
        let kept = BillInput {
            payments: vec![],
            use_credit_paise: 0,
            ..bill.clone()
        };
        let body = serde_json::to_string(&kept)?;
        self.act(|a| {
            let n = a.tx.execute(
                "INSERT INTO drafts VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9) ON CONFLICT (id) DO UPDATE SET
                 kind=excluded.kind,title=excluded.title,payable_paise=excluded.payable_paise,
                 body_json=excluded.body_json,updated_ms=excluded.updated_ms WHERE device_id=excluded.device_id",
                params![bill.id, c.org, c.device, bill.doc_type.as_str(), title, payable, body, a.now, c.user],
            )?;
            // Somebody took it over in the meantime.
            if n == 0 { Err(Error::OtherDevice) } else { Ok(()) }
        })
    }

    pub fn drafts(&self) -> Result<Vec<DraftRow>> {
        let c = self.context()?;
        let mut st = self.conn.prepare_cached(
            "SELECT d.id,d.kind,d.title,d.payable_paise,d.updated_ms,d.device_id=?2,coalesce(u.name,'') FROM drafts d
             LEFT JOIN users u ON u.id=d.user_id WHERE d.org_id=?1 ORDER BY d.device_id<>?2,d.updated_ms DESC",
        )?;
        let rows = st.query_map([&c.org, &c.device], |r| {
            Ok(DraftRow {
                id: r.get(0)?,
                doc_type: DocType::parse(&r.get::<_, String>(1)?).unwrap_or(DocType::TaxInvoice),
                title: r.get(2)?,
                payable_paise: r.get(3)?,
                updated_ms: r.get(4)?,
                mine: r.get(5)?,
                person: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn draft(&self, id: &str) -> Result<BillInput> {
        let body: String = self
            .conn
            .query_row("SELECT body_json FROM drafts WHERE id=?1", [id], |r| {
                r.get(0)
            })
            .optional()?
            .ok_or(Error::NotFound("draft"))?;
        Ok(serde_json::from_str(&body)?)
    }

    pub fn delete_draft(&mut self, id: &str) -> Result<()> {
        self.act(|a| {
            a.tx.execute(
                "DELETE FROM drafts WHERE id=?1 AND device_id=?2",
                [id, &a.ctx.device],
            )?;
            Ok(())
        })
    }

    /// Makes a draft of another device one of this device. The other one can no longer change it.
    pub fn take_draft(&mut self, id: &str) -> Result<()> {
        self.action(|a| {
            let n = a.tx.execute(
                "UPDATE drafts SET device_id=?2,user_id=?3,updated_ms=?4 WHERE id=?1",
                params![id, a.ctx.device, a.ctx.user, a.now],
            )?;
            if n == 0 {
                Err(Error::NotFound("draft"))
            } else {
                Ok(())
            }
        })
    }

    /// A new bill with the same items, or "repeat the last order".
    pub fn duplicate(&self, id: &str) -> Result<BillInput> {
        self.start_from(id, None)
    }

    /// The next document with everything that is still open: quotation to order, challan or bill.
    pub fn convert(&self, id: &str, to: DocType) -> Result<BillInput> {
        self.start_from(id, Some(to))
    }

    fn start_from(&self, id: &str, to: Option<DocType>) -> Result<BillInput> {
        let c = self.context()?;
        let (t, party, notes, terms): (String, Option<String>, String, String) = self
            .conn
            .query_row(
                "SELECT doc_type,party_id,notes,terms FROM documents WHERE id=?1 AND org_id=?2",
                [id, &c.org],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?
            .ok_or(Error::NotFound("bill"))?;
        let from = DocType::parse(&t).ok_or(Error::Invalid("document_type"))?;
        let to_type = to.unwrap_or(from);
        let allowed = match to {
            Some(to) => from.converts() && rank(to) > rank(from),
            None => from.is_bill() || from.converts(),
        };
        if !allowed {
            return Err(Error::Invalid("document_type"));
        }
        let mut st = self.conn.prepare_cached(
            "SELECT i.id,i.product_id,i.qty_e3,i.free_qty_e3,i.unit_price_e4,i.price_includes_tax,i.line_discount_paise,
                    i.invoice_discount_paise,p.archived,
                    (SELECT coalesce(sum(l.qty_e3),0) FROM document_links l JOIN document_items t ON t.id=l.to_item_id
                     JOIN document_status s ON s.document_id=t.document_id
                     WHERE l.from_item_id=i.id AND l.relation='converted' AND s.cancelled_ms IS NULL),i.unit
             FROM document_items i JOIN products p ON p.id=i.product_id WHERE i.document_id=?1 ORDER BY i.line_no",
        )?;
        let (mut lines, mut discount) = (vec![], 0);
        let mut rows = st.query([id])?;
        while let Some(r) = rows.next()? {
            let (qty, free, taken): (i64, i64, i64) = (r.get(2)?, r.get(3)?, r.get(9)?);
            let taken = if to.is_some() { taken } else { 0 };
            // What was taken counts against the billed pieces first, then the free ones.
            let left = (qty - taken).max(0);
            let free_left = free - (taken - qty).max(0);
            if left == 0 || r.get(8)? {
                continue;
            }
            let part = |v: Paise| proportion(v, left, qty);
            let line_discount = part(r.get(6)?);
            discount += part(r.get(7)?);
            lines.push(BillLineInput {
                product_id: r.get(1)?,
                qty_e3: left,
                free_qty_e3: free_left,
                unit_price_e4: r.get(4)?,
                price_includes_tax: r.get(5)?,
                discount: if line_discount > 0 {
                    Discount::Amount(line_discount)
                } else {
                    Discount::None
                },
                source_item_id: to.is_some().then(|| r.get(0)).transpose()?,
                unit: r.get(10)?,
                ..Default::default()
            });
        }
        if lines.is_empty() {
            return Err(Error::Calc(bos_domain::CalcError::Empty));
        }
        let mut st = self.conn.prepare_cached(
            "SELECT name,amount_paise,includes_tax,tax_category_code FROM document_charges WHERE document_id=?1 ORDER BY line_no",
        )?;
        // Charges are billed once, with the first bill made from an offer.
        let first = to.is_none() || !self.has_followers(id)?;
        let charges = st
            .query_map([id], |r| {
                Ok(ChargeLine {
                    name: r.get(0)?,
                    amount_paise: r.get(1)?,
                    includes_tax: r.get(2)?,
                    tax_category: r.get(3)?,
                })
            })?
            .filter(|_| first)
            .collect::<rusqlite::Result<_>>()?;
        Ok(BillInput {
            id: self.new_id(),
            doc_type: if to_type.is_bill() {
                DocType::TaxInvoice
            } else {
                to_type
            },
            party_id: party,
            lines,
            charges,
            discount: if discount > 0 {
                Discount::Amount(discount)
            } else {
                Discount::None
            },
            notes,
            terms: Some(terms),
            source_id: to.is_some().then(|| id.to_string()),
            ..Default::default()
        })
    }

    fn has_followers(&self, id: &str) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM documents d JOIN document_status s ON s.document_id=d.id
             WHERE d.source_document_id=?1 AND s.cancelled_ms IS NULL)",
            [id],
            |r| r.get(0),
        )?)
    }
}
