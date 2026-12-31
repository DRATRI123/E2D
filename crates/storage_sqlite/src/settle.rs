//! Which money pays which bill. A credit is settled against a debit:
//!
//! | side     | due (a bill)                | ahead (waiting money)                 |
//! |----------|-----------------------------|---------------------------------------|
//! | customer | debit, in `Receivable`      | credit, in `CustomerAdvances`         |
//! | supplier | credit, in `Payable`        | debit, in `SupplierAdvances`          |
//!
//! Every settlement of a bill moves its amount from "ahead" to "due". Money given back settles
//! the waiting money itself. The two sides of one party never mix.
use crate::db::{Action, Change, rows_json};
use crate::journal::Source;
use crate::money::{PartyMoney, PaymentInput, account, party_money};
use crate::settings::read;
use crate::setup::{clean, clean_lines};
use crate::{Error, Result};
use bos_documents::{DocType, Side};
use bos_domain::{MAX_PAISE, Paise};
use bos_ledger::{Account, payment_in, payment_out, transfer, transfer_codes};
use rusqlite::{OptionalExtension, params};
use serde_json::json;
use std::collections::BTreeMap;

/// One side of a settlement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Item {
    Payment(String),
    Document(String),
}

impl Item {
    fn parts(&self) -> (Option<&str>, Option<&str>) {
        match self {
            Self::Payment(id) => (Some(id), None),
            Self::Document(id) => (None, Some(id)),
        }
    }
}

struct Settled {
    id: String,
    credit: Item,
    debit: Item,
    amount: Paise,
}

/// Document types for a balance from before the app: owed, and paid ahead.
pub(crate) fn opening_types(side: Side) -> (DocType, DocType) {
    match side {
        Side::Customer => (DocType::OpeningDue, DocType::OpeningAdvance),
        Side::Supplier => (DocType::OpeningPayable, DocType::OpeningPaidAhead),
    }
}

/// Credit and debit of a settlement, from the waiting money and the bill (or the money given back).
fn sides<'a>(side: Side, ahead: &'a Item, due: &'a Item) -> (&'a Item, &'a Item) {
    match side {
        Side::Customer => (ahead, due),
        Side::Supplier => (due, ahead),
    }
}

/// Account of waiting money.
fn ahead_account(side: Side) -> Account {
    match side {
        Side::Customer => Account::CustomerAdvances,
        Side::Supplier => Account::SupplierAdvances,
    }
}

impl Action<'_> {
    pub(crate) fn party_money(&self, party: &str) -> Result<PartyMoney> {
        party_money(&self.tx, &self.ctx.org, party)
    }

    pub(crate) fn set_opening(
        &self,
        side: Side,
        id: &str,
        party: &str,
        registration: &str,
        amount: Paise,
    ) -> Result<()> {
        let (due, ahead) = opening_types(side);
        let old: Option<String> = self
            .tx
            .query_row(
                "SELECT d.id FROM documents d JOIN document_status s ON s.document_id=d.id WHERE d.party_id=?1
                 AND d.doc_type IN (?2,?3) AND s.cancelled_ms IS NULL",
                [party, due.as_str(), ahead.as_str()],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(old) = old {
            if self.head(&old)?.settled > 0 {
                return Err(Error::OpeningUsed);
            }
            self.cancel_document(&old, "corrected", None)?;
        }
        if amount != 0 {
            self.tx.execute(
                "UPDATE parties SET is_customer=max(is_customer,?2),is_supplier=max(is_supplier,?3) WHERE id=?1",
                params![party, side == Side::Customer, side == Side::Supplier],
            )?;
            let t = if amount > 0 { due } else { ahead };
            self.plain_document(id, t, Some(party), registration, amount.abs(), "", None)?;
        }
        Ok(())
    }

    /// Unpaid bills of a party, oldest first, with the amount left.
    pub(crate) fn open_bills(&self, side: Side, party: &str) -> Result<Vec<(String, Paise)>> {
        let types = match side {
            Side::Customer => "'tax_invoice','bill_of_supply','sales_debit_note','opening_due'",
            Side::Supplier => "'purchase_invoice','opening_payable'",
        };
        let mut st = self.tx.prepare_cached(&format!(
            "SELECT d.id,d.payable_paise-s.paid_paise FROM documents d JOIN document_status s ON s.document_id=d.id
             WHERE d.party_id=?1 AND s.cancelled_ms IS NULL AND d.payable_paise>s.paid_paise
               AND d.doc_type IN ({types})
             ORDER BY d.doc_type NOT IN ('opening_due','opening_payable'), coalesce(d.ref_date,d.doc_date), d.id",
        ))?;
        let rows = st.query_map([party], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Unused advances and notes of a party, oldest first.
    pub(crate) fn open_ahead(&self, side: Side, party: &str) -> Result<Vec<(Item, Paise)>> {
        let (direction, types) = match side {
            Side::Customer => ("in", "'credit_note','opening_advance'"),
            Side::Supplier => ("out", "'purchase_return','opening_paid_ahead'"),
        };
        let mut st = self.tx.prepare_cached(&format!(
            "SELECT p.id,1,p.amount_paise-s.used_paise,p.created_ms t FROM payments p JOIN payment_status s ON s.payment_id=p.id
             WHERE p.party_id=?1 AND p.side='{}' AND p.direction='{direction}' AND s.cancelled_ms IS NULL
               AND p.amount_paise>s.used_paise
             UNION ALL
             SELECT d.id,0,d.payable_paise-s.paid_paise,d.created_ms FROM documents d JOIN document_status s ON s.document_id=d.id
             WHERE d.party_id=?1 AND d.doc_type IN ({types}) AND s.cancelled_ms IS NULL
               AND d.payable_paise>s.paid_paise
             ORDER BY t,1",
            side.as_str(),
        ))?;
        let rows = st.query_map([party], |r| {
            let id: String = r.get(0)?;
            let item = if r.get(1)? {
                Item::Payment(id)
            } else {
                Item::Document(id)
            };
            Ok((item, r.get(2)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Code of the account that a payment goes into or comes from.
    pub(crate) fn money_account(&self, p: &PaymentInput) -> Result<String> {
        let usual = account(&p.method)?;
        let chosen = match &p.bank_account {
            Some(id) if !id.is_empty() => Some(id.clone()),
            _ => read::<BTreeMap<String, String>>(&self.tx, &self.ctx.org, "method_accounts")?
                .remove(&p.method),
        };
        match chosen {
            Some(id) if p.method != "cash" && p.method != "cheque" => self
                .tx
                .query_row(
                    "SELECT a.code FROM accounts a WHERE a.id=?1 AND a.org_id=?2 AND a.role='money'",
                    [&id, &self.ctx.org],
                    |r| r.get(0),
                )
                .optional()?
                .ok_or(Error::NotFound("bank_account")),
            _ => Ok(usual.code().into()),
        }
    }

    pub(crate) fn pay(&self, document: &str, p: &PaymentInput) -> Result<()> {
        let d = self.head(document)?;
        self.take(
            d.doc_type.side(),
            p,
            d.party.as_deref(),
            "",
            &[(document.to_string(), p.amount_paise)],
        )
    }

    fn payment_exists(&self, id: &str) -> Result<bool> {
        Ok(self
            .tx
            .query_row("SELECT 1 FROM payments WHERE id=?1", [id], |_| Ok(()))
            .optional()?
            .is_some())
    }

    fn insert_payment(
        &self,
        side: Side,
        incoming: bool,
        cash: &str,
        p: &PaymentInput,
        party: Option<&str>,
        notes: &str,
    ) -> Result<()> {
        if !(1..=MAX_PAISE).contains(&p.amount_paise) {
            return Err(Error::Invalid("amount"));
        }
        // Rule of the spec: never keep a card number, not even when someone types it here.
        let digits = p.reference.bytes().filter(u8::is_ascii_digit).count();
        if p.method == "card" && digits > 12 {
            return Err(Error::CardNumber);
        }
        let number = self.next_number(match (side, incoming) {
            (_, true) => DocType::ReceiptVoucher,
            (Side::Customer, false) => DocType::RefundVoucher,
            (Side::Supplier, false) => DocType::PaymentVoucher,
        })?;
        let direction = if incoming { "in" } else { "out" };
        self.tx.prepare_cached(
            "INSERT INTO payments (id,org_id,party_id,pay_date,method,amount_paise,reference,user_id,device_id,
               created_ms,direction,number,notes,side,bank_account_id)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,
               (SELECT id FROM accounts WHERE org_id=?2 AND code=?15 AND code<>?16))",
        )?
        .execute(params![
            p.id, self.ctx.org, party, self.today.to_string(), p.method, p.amount_paise, clean(&p.reference),
            self.ctx.user, self.ctx.device, self.now, direction, number, clean_lines(notes), side.as_str(),
            cash, account(&p.method)?.code()
        ])?;
        if p.method == "cheque" {
            self.tx.execute(
                "INSERT INTO cheques VALUES (?1,?2,'waiting',?3)",
                params![
                    p.id,
                    p.cheque_date.unwrap_or(self.today).to_string(),
                    self.now
                ],
            )?;
        }
        self.tx.execute(
            "INSERT INTO payment_status (payment_id) VALUES (?1)",
            [&p.id],
        )?;
        Ok(())
    }

    /// Money from a customer or to a supplier. `bills` are paid by it; the rest is paid ahead.
    pub(crate) fn take(
        &self,
        side: Side,
        p: &PaymentInput,
        party: Option<&str>,
        notes: &str,
        bills: &[(String, Paise)],
    ) -> Result<()> {
        let cash = self.money_account(p)?;
        if self.payment_exists(&p.id)? {
            return Ok(());
        }
        self.insert_payment(side, side == Side::Customer, &cash, p, party, notes)?;
        let used: Paise = bills.iter().map(|b| b.1).sum();
        if used > p.amount_paise {
            return Err(Error::PaymentTooLarge);
        }
        if party.is_none() && used < p.amount_paise {
            return Err(Error::Required("customer"));
        }
        let ahead = Item::Payment(p.id.clone());
        for (bill, amount) in bills {
            self.join(side, &ahead, &Item::Document(bill.clone()), *amount, party)?;
        }
        // One entry for both parts, so an ordinary paid bill does not need two.
        let (journal, event) = match side {
            Side::Customer => (payment_in(&cash, p.amount_paise, used)?, "payment.received"),
            Side::Supplier => (payment_out(&cash, p.amount_paise, used)?, "payment.paid"),
        };
        self.post(&journal, self.payment_source("payment", &p.id, party))?;
        self.record_payment_event(event, &p.id, "payment", "")
    }

    fn payment_source<'a>(&self, kind: &'a str, id: &'a str, party: Option<&'a str>) -> Source<'a> {
        Source {
            kind,
            id,
            party,
            reverses: None,
        }
    }

    /// Waiting money goes back: to a customer, or from a supplier to this business.
    pub(crate) fn pay_back(
        &self,
        side: Side,
        p: &PaymentInput,
        party: Option<&str>,
        notes: &str,
        from: &[(Item, Paise)],
    ) -> Result<()> {
        let cash = self.money_account(p)?;
        if self.payment_exists(&p.id)? {
            return Ok(());
        }
        self.insert_payment(side, side == Side::Supplier, &cash, p, party, notes)?;
        if from.iter().map(|f| f.1).sum::<Paise>() != p.amount_paise {
            return Err(Error::PaymentTooLarge);
        }
        for (ahead, amount) in from {
            self.join(side, ahead, &Item::Payment(p.id.clone()), *amount, party)?;
        }
        let waiting = ahead_account(side).code();
        let journal = match side {
            Side::Customer => transfer_codes(waiting, &cash, p.amount_paise)?,
            Side::Supplier => transfer_codes(&cash, waiting, p.amount_paise)?,
        };
        self.post(&journal, self.payment_source("payment", &p.id, party))?;
        self.record_payment_event("payment.refunded", &p.id, "payment", "")
    }

    fn record_payment_event(&self, kind: &str, id: &str, source: &str, reason: &str) -> Result<()> {
        let after = json!({
            "payments": rows_json(&self.tx, "payments", "id", id)?,
            "payment_status": rows_json(&self.tx, "payment_status", "payment_id", id)?,
            "used_for": rows_json(&self.tx, "settlements", "credit_payment_id", id)?,
            "taken_from": rows_json(&self.tx, "settlements", "debit_payment_id", id)?,
            "journal": self.journal_json(source, id)?,
        });
        self.record(
            kind,
            id,
            Change {
                after,
                reason,
                ..Default::default()
            },
        )
    }

    /// Adds `amount` (may be negative) to the used part of one item and checks its limits.
    fn use_part(
        &self,
        side: Side,
        item: &Item,
        amount: Paise,
        credit: bool,
        party: Option<&str>,
    ) -> Result<()> {
        let sql = match item {
            Item::Payment(_) => {
                "SELECT p.amount_paise,s.used_paise,s.cancelled_ms IS NOT NULL,p.party_id,p.side,p.direction
                 FROM payments p JOIN payment_status s ON s.payment_id=p.id WHERE p.id=?1"
            }
            Item::Document(_) => {
                "SELECT d.payable_paise,s.paid_paise,s.cancelled_ms IS NOT NULL,d.party_id,d.doc_type,''
                 FROM documents d JOIN document_status s ON s.document_id=d.id WHERE d.id=?1"
            }
        };
        let (Item::Payment(id) | Item::Document(id)) = item;
        type Row = (i64, i64, bool, Option<String>, String, String);
        let (total, used, cancelled, of, kind, direction): Row = self
            .tx
            .prepare_cached(sql)?
            .query_row([id], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            })
            .optional()?
            .ok_or(Error::NotFound("bill"))?;
        if cancelled {
            return Err(Error::BillCancelled);
        }
        let fits = match item {
            Item::Payment(_) => Side::parse(&kind) == side && (direction == "in") == credit,
            Item::Document(_) => DocType::parse(&kind).is_some_and(|t| {
                t.side() == side
                    && if credit {
                        t.is_credit() || t.is_payable()
                    } else {
                        t.is_debit() || t.is_claim()
                    }
            }),
        };
        if of.as_deref() != party || !fits {
            return Err(Error::Invalid("payment"));
        }
        if !(0..=total).contains(&(used + amount)) {
            return Err(Error::PaymentTooLarge);
        }
        let sql = match item {
            Item::Payment(_) => {
                "UPDATE payment_status SET used_paise=used_paise+?2 WHERE payment_id=?1"
            }
            Item::Document(_) => {
                "UPDATE document_status SET paid_paise=paid_paise+?2 WHERE document_id=?1"
            }
        };
        self.tx.prepare_cached(sql)?.execute(params![id, amount])?;
        Ok(())
    }

    /// Writes a settlement without a ledger entry.
    fn join(
        &self,
        side: Side,
        ahead: &Item,
        due: &Item,
        amount: Paise,
        party: Option<&str>,
    ) -> Result<()> {
        if amount <= 0 {
            return Err(Error::Invalid("amount"));
        }
        let (credit, debit) = sides(side, ahead, due);
        self.use_part(side, credit, amount, true, party)?;
        self.use_part(side, debit, amount, false, party)?;
        self.insert_settlement(credit, debit, amount, None)
    }

    fn insert_settlement(
        &self,
        credit: &Item,
        debit: &Item,
        amount: Paise,
        reverses: Option<&str>,
    ) -> Result<()> {
        let ((cp, cd), (dp, dd)) = (credit.parts(), debit.parts());
        self.tx
            .prepare_cached("INSERT INTO settlements VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)")?
            .execute(params![
                self.id(),
                self.ctx.org,
                cp,
                cd,
                dp,
                dd,
                amount,
                reverses,
                self.now
            ])?;
        Ok(())
    }

    fn post_settlement(
        &self,
        side: Side,
        document: &str,
        amount: Paise,
        party: Option<&str>,
    ) -> Result<()> {
        let journal = match side {
            Side::Customer => transfer(Account::CustomerAdvances, Account::Receivable, amount)?,
            Side::Supplier => transfer(Account::Payable, Account::SupplierAdvances, amount)?,
        };
        self.post(&journal, self.payment_source("settlement", document, party))
    }

    /// Uses waiting money for a bill.
    pub(crate) fn settle(
        &self,
        side: Side,
        ahead: &Item,
        due: &Item,
        amount: Paise,
        party: Option<&str>,
    ) -> Result<()> {
        self.join(side, ahead, due, amount, party)?;
        match due {
            Item::Document(id) => self.post_settlement(side, id, amount, party),
            Item::Payment(_) => Ok(()),
        }
    }

    pub(crate) fn use_credit(&self, document: &str, amount: Paise) -> Result<()> {
        let d = self.head(document)?;
        let (side, party) = (
            d.doc_type.side(),
            d.party.ok_or(Error::Required("customer"))?,
        );
        if amount <= 0 {
            return Err(Error::Invalid("amount"));
        }
        let mut left = amount;
        for (ahead, open) in self.open_ahead(side, &party)? {
            let part = open.min(left);
            if part > 0 {
                let due = Item::Document(document.into());
                self.settle(side, &ahead, &due, part, Some(&party))?;
                left -= part;
            }
        }
        if left > 0 {
            Err(Error::PaymentTooLarge)
        } else {
            Ok(())
        }
    }

    /// Settlements of one item that were not undone.
    fn live(&self, item: &Item) -> Result<Vec<Settled>> {
        let (payment, document) = item.parts();
        let mut st = self.tx.prepare_cached(
            "SELECT id,credit_payment_id,credit_document_id,debit_payment_id,debit_document_id,amount_paise FROM settlements s
             WHERE (credit_payment_id=?1 OR debit_payment_id=?1 OR credit_document_id=?2 OR debit_document_id=?2)
               AND amount_paise>0 AND NOT EXISTS (SELECT 1 FROM settlements r WHERE r.reverses_id=s.id) ORDER BY id",
        )?;
        let side = |p: Option<String>, d: Option<String>| match (p, d) {
            (Some(p), _) => Item::Payment(p),
            (_, d) => Item::Document(d.unwrap_or_default()),
        };
        let rows = st.query_map([payment, document], |r| {
            Ok(Settled {
                id: r.get(0)?,
                credit: side(r.get(1)?, r.get(2)?),
                debit: side(r.get(3)?, r.get(4)?),
                amount: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Undoes every settlement of an item. Returns the other items with their amounts.
    pub(crate) fn unsettle(
        &self,
        side: Side,
        item: &Item,
        party: Option<&str>,
    ) -> Result<Vec<(Item, Paise)>> {
        let mut out = vec![];
        for s in self.live(item)? {
            self.use_part(side, &s.credit, -s.amount, true, party)?;
            self.use_part(side, &s.debit, -s.amount, false, party)?;
            self.insert_settlement(&s.credit, &s.debit, -s.amount, Some(&s.id))?;
            let due = match side {
                Side::Customer => &s.debit,
                Side::Supplier => &s.credit,
            };
            if let Item::Document(id) = due {
                self.post_settlement(side, id, -s.amount, party)?;
            }
            out.push((if s.credit == *item { s.debit } else { s.credit }, s.amount));
        }
        Ok(out)
    }

    /// `with_document` is true when the bill or credit note of the payment is cancelled too.
    pub(crate) fn cancel_payment(&self, id: &str, reason: &str, with_document: bool) -> Result<()> {
        type Row = (Option<String>, String, Paise, bool, bool, String);
        let (party, cash, amount, incoming, cancelled, side): Row = self
            .tx
            .query_row(
                "SELECT p.party_id,coalesce(b.code,p.method),p.amount_paise,p.direction='in',
                        s.cancelled_ms IS NOT NULL,p.side
                 FROM payments p JOIN payment_status s ON s.payment_id=p.id
                 LEFT JOIN accounts b ON b.id=p.bank_account_id WHERE p.id=?1 AND p.org_id=?2",
                [id, &self.ctx.org],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                    ))
                },
            )
            .optional()?
            .ok_or(Error::NotFound("payment"))?;
        self.check_not_matched(id)?;
        if cancelled {
            return Err(Error::PaymentCancelled);
        }
        let side = Side::parse(&side);
        // Without a customer there is nobody to keep the credit for.
        if party.is_none() && !incoming && !with_document {
            return Err(Error::Required("customer"));
        }
        let item = Item::Payment(id.into());
        let given_back = |s: &Settled| {
            matches!(s.debit, Item::Payment(_)) && matches!(s.credit, Item::Payment(_))
        };
        let is_ahead = incoming == (side == Side::Customer);
        if is_ahead && self.live(&item)?.iter().any(given_back) {
            return Err(Error::PaymentRefunded);
        }
        self.unsettle(side, &item, party.as_deref())?;
        // A cleared cheque has moved on to the bank account.
        let cleared = self.cheque_cleared_into(id)?;
        let cash = match (cleared, account(&cash)) {
            (Some(code), _) => code,
            (None, Ok(a)) => a.code().to_string(),
            // Not a method: the code of a bank account.
            (None, Err(_)) => cash,
        };
        let waiting = ahead_account(side).code();
        let journal = if incoming {
            transfer_codes(waiting, &cash, amount)?
        } else {
            transfer_codes(&cash, waiting, amount)?
        };
        self.post(
            &journal,
            self.payment_source("payment_cancel", id, party.as_deref()),
        )?;
        self.tx.execute(
            "UPDATE cheques SET state='bounced',updated_ms=?2 WHERE payment_id=?1",
            params![id, self.now],
        )?;
        self.tx.execute(
            "UPDATE payment_status SET cancelled_ms=?2,cancel_reason=?3 WHERE payment_id=?1",
            params![id, self.now, reason],
        )?;
        self.record_payment_event("payment.cancelled", id, "payment_cancel", reason)
    }

    /// Bank account that a cleared cheque went into or came from.
    fn cheque_cleared_into(&self, payment: &str) -> Result<Option<String>> {
        Ok(self
            .tx
            .query_row(
                "SELECT a.code FROM cheques c JOIN journal_entries e ON e.source_type='cheque' AND e.source_id=c.payment_id
                 JOIN journal_lines l ON l.entry_id=e.id JOIN accounts a ON a.id=l.account_id
                 WHERE c.payment_id=?1 AND c.state='cleared' AND a.code<>'1040' ORDER BY e.id DESC LIMIT 1",
                [payment],
                |r| r.get(0),
            )
            .optional()?)
    }
}
