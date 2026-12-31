//! Cancelling and closing documents. Nothing is changed or removed: every effect gets its opposite.
use crate::billing::seller_contact;
use crate::db::{Action, Change};
use crate::journal::Source;
use crate::money::PaymentInput;
use crate::rows::Header;
use crate::settle::Item;
use crate::setup::{business, clean};
use crate::stock::{Movement, Pick, in_base};
use crate::{Error, Result, Store};
use bos_documents::{Contact, DocType, Extras, Side};
use bos_domain::{Paise, Price, Qty};
use bos_ledger::{Account, Amounts, stock_change, transfer};
use rusqlite::{OptionalExtension, params};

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
        let own = seller_contact(&business(&self.tx, &self.ctx)?);
        let (seller, buyer) = match t.side() {
            Side::Customer => (&own, &buyer),
            Side::Supplier => (&buyer, &own),
        };
        self.insert_document(&Header {
            id,
            doc_type: t,
            party,
            registration,
            seller,
            buyer,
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
            bought: None,
        })?;
        let (debit, credit) = match t {
            DocType::OpeningDue => (Account::Receivable, Account::OpeningEquity),
            DocType::OpeningAdvance => (Account::OpeningEquity, Account::CustomerAdvances),
            DocType::WriteOff => (Account::WrittenOff, Account::CustomerAdvances),
            DocType::OpeningPayable => (Account::OpeningEquity, Account::Payable),
            DocType::OpeningPaidAhead => (Account::SupplierAdvances, Account::OpeningEquity),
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
        let (party, side) = (d.party.as_deref(), d.doc_type.side());
        let ahead = d.doc_type.is_credit() || d.doc_type.is_claim();
        let mut freed = vec![];
        for (other, amount) in self.unsettle(side, &Item::Document(id.into()), party)? {
            match &other {
                // The money for a walk-in return goes back into the till with the return itself.
                Item::Payment(p) if ahead && party.is_none() => {
                    self.cancel_payment(p, reason, true)?;
                }
                Item::Payment(_) if ahead => return Err(Error::PaymentRefunded),
                Item::Document(w) if self.head(w)?.doc_type == DocType::WriteOff => {
                    self.cancel_document(w, reason, None)?;
                }
                _ if !ahead => freed.push((other, amount)),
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
            self.pay_back(side, p, party, reason, &from)?;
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
        // The tax under reverse charge belongs to the purchase and goes with it.
        if let Some(own) = self.reverse_charge_of(id)? {
            self.cancel_document(&own, reason, None)?;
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
             WHERE d.source_document_id=?1 AND s.cancelled_ms IS NULL
               AND d.doc_type NOT IN ('write_off','self_invoice','reverse_charge')",
            [id],
            |r| r.get(0),
        )?;
        Ok((real > 0).then_some(number))
    }

    fn reverse_charge_of(&self, id: &str) -> Result<Option<String>> {
        Ok(self
            .tx
            .query_row(
                "SELECT d.id FROM documents d JOIN document_status s ON s.document_id=d.id
                 WHERE d.source_document_id=?1 AND s.cancelled_ms IS NULL
                   AND d.doc_type IN ('self_invoice','reverse_charge')",
                [id],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Moves the goods of a cancelled document back at the cost they moved with.
    fn return_goods(&self, id: &str, t: DocType, reason: &str) -> Result<()> {
        let source = Source {
            kind: "document_cancel",
            id,
            party: None,
            reverses: None,
        };
        let mut st = self.tx.prepare(
            "SELECT m.product_id,m.qty_e3,m.value_paise,p.name,p.purchase_price_e4,m.batch_id,m.warehouse_id
             FROM inventory_movements m JOIN products p ON p.id=m.product_id
             WHERE m.document_id=?1 AND m.kind IN ('sale','challan_out','sales_return','purchase','purchase_return')
             ORDER BY m.id",
        )?;
        type Row = (String, i64, Paise, String, i64, Option<String>, String);
        let moved = st
            .query_map([id], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<Row>>>()?;
        let bought = matches!(t, DocType::PurchaseInvoice | DocType::GoodsReceipt);
        let (kind, other) = match t {
            DocType::DeliveryChallan => ("challan_cancel", Account::GoodsOnChallan),
            DocType::CreditNote => ("return_cancel", Account::CostOfGoods),
            DocType::PurchaseReturn => ("purchase_return_cancel", Account::PriceDifference),
            _ if bought => ("purchase_cancel", Account::PriceDifference),
            _ => ("sale_cancel", Account::CostOfGoods),
        };
        for (product, qty, value, name, price, batch, warehouse) in &moved {
            let m = Movement {
                kind,
                product,
                document: Some(id),
                reason,
                warehouse: Some(warehouse),
            };
            let pick = [Pick {
                batch: batch.clone(),
                qty: qty.abs(),
            }];
            if *qty < 0 {
                let r = self.receive(m, Qty(-qty), -value, &pick)?;
                self.post(
                    &stock_change(other, r.stock_value, r.cost_correction)?,
                    source,
                )?;
            } else {
                // Goods that had come in leave again, at what they are worth now.
                let cost = self.issue(m, Qty(*qty), Price(*price), false, name, &pick)?;
                self.post(&stock_change(other, -cost, 0)?, source)?;
            }
        }
        if bought {
            // What the bill said the goods cost goes back; the difference to today's cost stays above.
            let billed: Paise = self.tx.query_row(
                "SELECT coalesce(sum(i.cost_paise),0) FROM document_items i WHERE i.document_id=?1
                 AND NOT EXISTS (SELECT 1 FROM document_links l JOIN document_items f ON f.id=l.from_item_id
                   JOIN documents d ON d.id=f.document_id WHERE l.to_item_id=i.id AND d.doc_type='goods_receipt')",
                [id],
                |r| r.get(0),
            )?;
            self.post(
                &transfer(Account::GoodsReceived, Account::PriceDifference, billed)?,
                source,
            )?;
        }
        if let Some(place) = moved.first().map(|m| m.6.as_str()) {
            let came_in = moved[0].1 > 0;
            if came_in {
                self.serials_must_be_here(id, place)?;
            }
            self.serials_of_document(id, (!came_in).then_some(place))?;
        }
        if t.is_bill() {
            self.back_to_challan(id, reason)?;
        }
        Ok(())
    }

    /// A piece that was sold on cannot be taken out of the shop's stock again.
    fn serials_must_be_here(&self, document: &str, warehouse: &str) -> Result<()> {
        let gone: Option<String> = self
            .tx
            .query_row(
                "SELECT x.serial_no FROM item_serials n JOIN document_items i ON i.id=n.item_id
                 JOIN serials x ON x.id=n.serial_id WHERE i.document_id=?1 AND x.warehouse_id IS NOT ?2 LIMIT 1",
                [document, warehouse],
                |r| r.get(0),
            )
            .optional()?;
        gone.map_or(Ok(()), |name| {
            Err(Error::NotEnoughStock {
                name,
                available: "0".into(),
            })
        })
    }

    /// Goods billed from a challan go back to "sent on challan", or to the shelf when it was closed.
    fn back_to_challan(&self, id: &str, reason: &str) -> Result<()> {
        let mut st = self.tx.prepare(
            "SELECT i.id,l.qty_e3,i.cost_paise,s.closed_ms IS NOT NULL
             FROM document_items i JOIN document_links l ON l.to_item_id=i.id
             JOIN document_items f ON f.id=l.from_item_id JOIN documents d ON d.id=f.document_id
             JOIN document_status s ON s.document_id=d.id
             WHERE i.document_id=?1 AND d.doc_type='delivery_challan'",
        )?;
        let rows = st
            .query_map([id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, bool>(3)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let source = Source {
            kind: "document_cancel",
            id,
            party: None,
            reverses: None,
        };
        for (item, qty, cost, closed) in &rows {
            if *closed {
                let m = Movement {
                    kind: "sale_cancel",
                    document: Some(id),
                    reason,
                    ..Default::default()
                };
                let picks = self.batches_left(item, "returned", self.base_of(item, *qty)?)?;
                self.shelve(item, *qty, *cost, &picks, m, Account::CostOfGoods, source)?;
            } else {
                self.post(
                    &transfer(Account::GoodsOnChallan, Account::CostOfGoods, *cost)?,
                    source,
                )?;
            }
        }
        Ok(())
    }

    /// Quantity of a line in the product's own unit.
    pub(crate) fn base_of(&self, item: &str, qty: i64) -> Result<i64> {
        let unit = self.tx.query_row(
            "SELECT unit_base_e3 FROM document_items WHERE id=?1",
            [item],
            |r| r.get(0),
        )?;
        Ok(in_base(qty, unit))
    }

    fn close(&self, id: &str, reason: &str) -> Result<()> {
        let d = self.head_here(id)?;
        let can_close = matches!(
            d.doc_type,
            DocType::SalesOrder
                | DocType::DeliveryChallan
                | DocType::PurchaseOrder
                | DocType::GoodsReceipt
        );
        if d.cancelled || d.closed || !can_close {
            return Err(Error::NotOpen(d.number));
        }
        let source = Source {
            kind: "document_close",
            id,
            party: None,
            reverses: None,
        };
        for item in self.items_of(id)? {
            let left = self.left(&item)?;
            if left.qty == 0 {
                continue;
            }
            match d.doc_type {
                DocType::DeliveryChallan => {
                    let m = Movement {
                        kind: "challan_back",
                        document: Some(id),
                        reason,
                        ..Default::default()
                    };
                    let picks =
                        self.batches_left(&item, "converted", self.base_of(&item, left.qty)?)?;
                    let from = Account::GoodsOnChallan;
                    self.shelve(&item, left.qty, left.cost, &picks, m, from, source)?;
                }
                // The supplier will not send a bill for the rest: the goods were a gain.
                DocType::GoodsReceipt => self.post(
                    &transfer(Account::GoodsReceived, Account::PriceDifference, left.cost)?,
                    source,
                )?,
                _ => {}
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
