//! Cancelling and closing documents. Nothing is changed or removed: every effect gets its opposite.
use crate::billing::{Header, seller_contact};
use crate::db::{Action, Change};
use crate::journal::Source;
use crate::money::{Item, PaymentInput};
use crate::setup::{business, clean};
use crate::stock::Movement;
use crate::{Error, Result, Store};
use bos_documents::{Contact, DocType, Extras};
use bos_domain::{Paise, Price, Qty};
use bos_ledger::{Account, Amounts, stock_change, transfer};
use rusqlite::params;

impl Store {
    /// Cancels by reversal. The document and its number stay. When a bill was paid, the money
    /// is given back with `refund`, or it stays as the customer's advance.
    pub fn cancel_bill(
        &mut self,
        id: &str,
        reason: &str,
        refund: Option<&PaymentInput>,
    ) -> Result<()> {
        let reason = clean(reason);
        if reason.is_empty() {
            return Err(Error::Required("reason"));
        }
        self.action(|a| a.cancel_document(id, &reason, refund))
    }

    /// Ends an order or challan early: the rest will not be delivered, or came back.
    pub fn close_document(&mut self, id: &str, reason: &str) -> Result<()> {
        let reason = clean(reason);
        if reason.is_empty() {
            return Err(Error::Required("reason"));
        }
        self.action(|a| a.close(id, &reason))
    }
}

impl Action<'_> {
    /// A document without items: opening balance or write-off.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn plain_document(
        &self,
        id: &str,
        t: DocType,
        party: Option<&str>,
        registration: &str,
        amount: Paise,
        notes: &str,
        source: Option<&str>,
    ) -> Result<()> {
        let buyer = match party {
            None => Contact::default(),
            Some(p) => Contact {
                name: self
                    .tx
                    .query_row("SELECT name FROM parties WHERE id=?1", [p], |r| r.get(0))?,
                ..Default::default()
            },
        };
        self.insert_document(&Header {
            id,
            doc_type: t,
            party,
            registration,
            seller: &seller_contact(&business(&self.tx, &self.ctx)?),
            buyer: &buyer,
            place_of_supply: None,
            supply: "untaxed",
            reason: "",
            discount: 0,
            amounts: Amounts {
                items: amount,
                payable: amount,
                ..Default::default()
            },
            notes: notes.into(),
            terms: String::new(),
            due_date: None,
            source,
            extras: Extras::default(),
        })?;
        let (debit, credit) = match t {
            DocType::OpeningDue => (Account::Receivable, Account::OpeningEquity),
            DocType::OpeningAdvance => (Account::OpeningEquity, Account::CustomerAdvances),
            DocType::WriteOff => (Account::WrittenOff, Account::CustomerAdvances),
            _ => return Err(Error::Invalid("document_type")),
        };
        self.post(
            &transfer(debit, credit, amount)?,
            Source {
                kind: "document",
                id,
                party,
                reverses: None,
            },
        )?;
        let after = self.document_json(id, "document")?;
        self.record(
            "document.finalized",
            id,
            Change {
                after,
                reason: notes,
                ..Default::default()
            },
        )
    }

    pub(crate) fn cancel_document(
        &self,
        id: &str,
        reason: &str,
        refund: Option<&PaymentInput>,
    ) -> Result<()> {
        let d = self.head_here(id)?;
        if d.cancelled {
            return Err(Error::BillCancelled);
        }
        if d.closed {
            return Err(Error::NotOpen(d.number));
        }
        // A write-off is part of the bill's payment, not a document of its own for the user.
        if let Some(number) = self.follower_except_write_off(id)? {
            return Err(Error::HasFollower(number));
        }
        let party = d.party.as_deref();
        let mut freed = vec![];
        for (other, amount) in self.unsettle(&Item::Document(id.into()), party)? {
            match &other {
                // The money for a walk-in return goes back into the till with the return itself.
                Item::Payment(p) if d.doc_type.is_credit() && party.is_none() => {
                    self.cancel_payment(p, reason, true)?;
                }
                Item::Payment(_) if d.doc_type.is_credit() => return Err(Error::PaymentRefunded),
                Item::Document(w) if self.head(w)?.doc_type == DocType::WriteOff => {
                    self.cancel_document(w, reason, None)?;
                }
                _ if d.doc_type.is_debit() => freed.push((other, amount)),
                _ => {}
            }
        }
        if let Some(p) = refund {
            let mut left = p.amount_paise;
            let mut from = vec![];
            for (item, amount) in &freed {
                let part = left.min(*amount);
                if part > 0 {
                    from.push((item.clone(), part));
                    left -= part;
                }
            }
            self.pay_out(p, party, reason, &from)?;
        }
        let total: Paise = freed.iter().map(|f| f.1).sum();
        if party.is_none() && total != refund.map_or(0, |p| p.amount_paise) {
            return Err(Error::RefundNeeded);
        }

        self.return_goods(id, d.doc_type, reason)?;
        // Cost entries were handled with the goods; the rest is mirrored.
        let mut st = self.tx.prepare(
            "SELECT e.id FROM journal_entries e WHERE e.source_type='document' AND e.source_id=?1
             AND NOT EXISTS (SELECT 1 FROM journal_lines l JOIN accounts a ON a.id=l.account_id
                             WHERE l.entry_id=e.id AND a.code IN (?2,?3,?4))",
        )?;
        let goods = [
            Account::Inventory,
            Account::GoodsOnChallan,
            Account::CostOfGoods,
        ]
        .map(Account::code);
        let entries = st
            .query_map([id, goods[0], goods[1], goods[2]], |r| {
                r.get::<_, String>(0)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for e in &entries {
            self.reverse(e, "document_cancel", id)?;
        }
        self.tx.execute(
            "UPDATE document_status SET cancelled_ms=?2, cancel_reason=?3 WHERE document_id=?1",
            params![id, self.now, reason],
        )?;
        for item in self.sources_of(id)?.iter().chain(&self.items_of(id)?) {
            self.sync_reservation(item)?;
        }
        let after = self.document_json(id, "document_cancel")?;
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

    fn follower_except_write_off(&self, id: &str) -> Result<Option<String>> {
        let Some(number) = self.follower(id)? else {
            return Ok(None);
        };
        let real: i64 = self.tx.query_row(
            "SELECT count(*) FROM documents d JOIN document_status s ON s.document_id=d.id
             WHERE d.source_document_id=?1 AND s.cancelled_ms IS NULL AND d.doc_type<>'write_off'",
            [id],
            |r| r.get(0),
        )?;
        Ok((real > 0).then_some(number))
    }

    /// Moves the goods of a cancelled document back at the cost they moved with.
    fn return_goods(&self, id: &str, t: DocType, reason: &str) -> Result<()> {
        let source = || Source {
            kind: "document_cancel",
            id,
            party: None,
            reverses: None,
        };
        let mut st = self.tx.prepare(
            "SELECT m.product_id,m.qty_e3,m.value_paise,p.name,p.purchase_price_e4 FROM inventory_movements m
             JOIN products p ON p.id=m.product_id
             WHERE m.document_id=?1 AND m.kind IN ('sale','challan_out','sales_return')",
        )?;
        let moved = st
            .query_map([id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let other = if t == DocType::DeliveryChallan {
            Account::GoodsOnChallan
        } else {
            Account::CostOfGoods
        };
        for (product, qty, value, name, price) in &moved {
            let kind = match t {
                DocType::DeliveryChallan => "challan_cancel",
                DocType::CreditNote => "return_cancel",
                _ => "sale_cancel",
            };
            let m = Movement {
                kind,
                product,
                document: Some(id),
                reason,
            };
            if *qty < 0 {
                let r = self.receive(m, Qty(-qty), -value)?;
                self.post(
                    &stock_change(other, r.stock_value, r.cost_correction)?,
                    source(),
                )?;
            } else {
                // Returned goods leave again, at what they are worth now.
                let cost = self.issue(m, Qty(*qty), Price(*price), false, name)?;
                self.post(&stock_change(other, -cost, 0)?, source())?;
            }
        }
        if t.is_bill() {
            self.back_to_challan(id, reason)?;
        }
        Ok(())
    }

    /// Goods billed from a challan go back to "sent on challan", or to the shelf when it was closed.
    fn back_to_challan(&self, id: &str, reason: &str) -> Result<()> {
        let mut st = self.tx.prepare(
            "SELECT i.product_id,l.qty_e3,i.cost_paise,s.closed_ms IS NOT NULL,p.track_stock
             FROM document_items i JOIN document_links l ON l.to_item_id=i.id
             JOIN document_items f ON f.id=l.from_item_id JOIN documents d ON d.id=f.document_id
             JOIN document_status s ON s.document_id=d.id JOIN products p ON p.id=i.product_id
             WHERE i.document_id=?1 AND d.doc_type='delivery_challan'",
        )?;
        let rows = st
            .query_map([id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, bool>(3)?,
                    r.get::<_, bool>(4)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let source = || Source {
            kind: "document_cancel",
            id,
            party: None,
            reverses: None,
        };
        for (product, qty, cost, closed, tracked) in &rows {
            if *closed && *tracked {
                let m = Movement {
                    kind: "sale_cancel",
                    product,
                    document: Some(id),
                    reason,
                };
                let r = self.receive(m, Qty(*qty), *cost)?;
                self.post(
                    &stock_change(Account::CostOfGoods, r.stock_value, r.cost_correction)?,
                    source(),
                )?;
            } else {
                self.post(
                    &transfer(Account::GoodsOnChallan, Account::CostOfGoods, *cost)?,
                    source(),
                )?;
            }
        }
        Ok(())
    }

    fn close(&self, id: &str, reason: &str) -> Result<()> {
        let d = self.head_here(id)?;
        if d.cancelled
            || d.closed
            || !matches!(d.doc_type, DocType::SalesOrder | DocType::DeliveryChallan)
        {
            return Err(Error::NotOpen(d.number));
        }
        let source = || Source {
            kind: "document_close",
            id,
            party: None,
            reverses: None,
        };
        for item in self.items_of(id)? {
            let left = self.left(&item)?;
            let (product, moved): (String, bool) = self.tx.query_row(
                "SELECT i.product_id, EXISTS (SELECT 1 FROM inventory_movements m WHERE m.document_id=i.document_id
                   AND m.product_id=i.product_id) FROM document_items i WHERE i.id=?1",
                [&item],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            if d.doc_type == DocType::DeliveryChallan && left.qty > 0 && moved {
                let m = Movement {
                    kind: "challan_back",
                    product: &product,
                    document: Some(id),
                    reason,
                };
                let r = self.receive(m, Qty(left.qty), left.cost)?;
                self.post(
                    &stock_change(Account::GoodsOnChallan, r.stock_value, r.cost_correction)?,
                    source(),
                )?;
            }
        }
        self.tx.execute(
            "UPDATE document_status SET closed_ms=?2 WHERE document_id=?1",
            params![id, self.now],
        )?;
        for item in self.items_of(id)? {
            self.sync_reservation(&item)?;
        }
        let after = self.document_json(id, "document_close")?;
        self.record(
            "document.closed",
            id,
            Change {
                after,
                reason,
                ..Default::default()
            },
        )
    }
}
