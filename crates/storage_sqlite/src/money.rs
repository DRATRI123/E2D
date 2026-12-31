//! Money in and out. A credit (payment or credit note) is settled against a debit (bill or refund).
//!
//! Ledger rule: `Receivable` holds what unpaid bills are worth, `CustomerAdvances` holds credits
//! that are not used yet. Every settlement of a bill moves its amount from one to the other.
use crate::db::{Action, Change, rows_json};
use crate::journal::Source;
use crate::setup::{clean, clean_lines};
use crate::{Error, Result, Store};
use bos_documents::DocType;
use bos_domain::{Date, MAX_PAISE, Paise};
use bos_ledger::{Account, payment_in, transfer};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PaymentInput {
    /// From `new_id`. Sending the same id twice records one payment.
    pub id: String,
    /// cash, upi, bank, card or cheque
    pub method: String,
    pub amount_paise: Paise,
    pub reference: String,
}

/// Money from a customer that is not tied to one bill.
#[derive(Debug, Clone, Default)]
pub struct ReceiptInput {
    pub payment: PaymentInput,
    pub party_id: String,
    pub notes: String,
    /// Bills chosen by hand with their amounts. The rest is an advance.
    pub bills: Vec<(String, Paise)>,
    /// Pay the oldest bills first instead of choosing.
    pub oldest_first: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PartyMoney {
    /// Unpaid bills.
    pub due_paise: Paise,
    /// Advances and open credit notes.
    pub advance_paise: Paise,
}

#[derive(Debug, Clone)]
pub struct PaymentListRow {
    pub id: String,
    pub number: String,
    pub date: Date,
    pub incoming: bool,
    pub party_name: String,
    pub method: String,
    pub amount_paise: Paise,
    pub used_paise: Paise,
    pub reference: String,
    pub notes: String,
    pub cancelled: bool,
    pub cancel_reason: String,
}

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

pub(crate) fn account(method: &str) -> Result<Account> {
    Ok(match method {
        "cash" => Account::Cash,
        "upi" => Account::Upi,
        "bank" => Account::Bank,
        "card" => Account::Card,
        "cheque" => Account::Cheques,
        _ => return Err(Error::Invalid("payment_method")),
    })
}

pub(crate) fn party_money(conn: &Connection, org: &str, party: &str) -> Result<PartyMoney> {
    let mut m = PartyMoney::default();
    let mut st = conn.prepare_cached(
        "SELECT a.code,sum(l.debit_paise-l.credit_paise) FROM journal_lines l CROSS JOIN accounts a ON a.id=l.account_id
         WHERE l.party_id=?2 AND l.account_id IN
           (SELECT id FROM accounts WHERE org_id=?1 AND code IN ('1100','2000')) GROUP BY a.code",
    )?;
    let mut rows = st.query([org, party])?;
    while let Some(r) = rows.next()? {
        match r.get::<_, String>(0)?.as_str() {
            "1100" => m.due_paise = r.get(1)?,
            _ => m.advance_paise = -r.get::<_, i64>(1)?,
        }
    }
    Ok(m)
}

const PAYMENT_ROW: &str = "SELECT p.id,p.number,p.pay_date,p.direction='in',coalesce(c.name,''),p.method,
    p.amount_paise,s.used_paise,p.reference,p.notes,s.cancelled_ms IS NOT NULL,s.cancel_reason
    FROM payments p CROSS JOIN payment_status s ON s.payment_id=p.id LEFT JOIN parties c ON c.id=p.party_id";

fn payment_row(r: &rusqlite::Row) -> rusqlite::Result<PaymentListRow> {
    Ok(PaymentListRow {
        id: r.get(0)?,
        number: r.get(1)?,
        date: crate::documents::date_col(r, 2)?,
        incoming: r.get(3)?,
        party_name: r.get(4)?,
        method: r.get(5)?,
        amount_paise: r.get(6)?,
        used_paise: r.get(7)?,
        reference: r.get(8)?,
        notes: r.get(9)?,
        cancelled: r.get(10)?,
        cancel_reason: r.get(11)?,
    })
}

impl Store {
    /// Records money received for one bill.
    pub fn record_payment(&mut self, document: &str, p: &PaymentInput) -> Result<()> {
        self.action(|a| a.pay(document, p))
    }

    /// Records money from a customer: for chosen bills, for the oldest bills, or as an advance.
    pub fn receive_payment(&mut self, r: &ReceiptInput) -> Result<()> {
        self.party(&r.party_id)?;
        self.action(|a| {
            let mut left = r.payment.amount_paise;
            let mut bills = r.bills.clone();
            if r.oldest_first {
                bills.clear();
                for (id, due) in a.open_bills(&r.party_id)? {
                    let part = due.min(left);
                    if part > 0 {
                        bills.push((id, part));
                        left -= part;
                    }
                }
            }
            a.take(&r.payment, Some(&r.party_id), &r.notes, &bills)
        })
    }

    /// Uses the customer's advances and open credit notes for a bill, oldest first.
    pub fn use_advance(&mut self, document: &str, amount: Paise) -> Result<()> {
        self.action(|a| {
            a.use_credit(document, amount)?;
            let after = json!({ "document_id": document, "amount_paise": amount });
            a.record(
                "payment.used",
                document,
                Change {
                    after,
                    ..Default::default()
                },
            )
        })
    }

    /// Gives a customer's advance or credit back.
    pub fn refund(&mut self, party: &str, p: &PaymentInput, notes: &str) -> Result<()> {
        self.party(party)?;
        self.action(|a| {
            let mut left = p.amount_paise;
            let mut from = vec![];
            for (item, open) in a.open_credits(party)? {
                let part = open.min(left);
                if part > 0 {
                    from.push((item, part));
                    left -= part;
                }
            }
            if left > 0 {
                return Err(Error::PaymentTooLarge);
            }
            a.pay_out(p, Some(party), notes, &from)
        })
    }

    /// For a wrong entry or a bounced cheque. The bills become unpaid again.
    pub fn cancel_payment(&mut self, id: &str, reason: &str) -> Result<()> {
        let reason = clean(reason);
        if reason.is_empty() {
            return Err(Error::Required("reason"));
        }
        self.action(|a| a.cancel_payment(id, &reason, false))
    }

    pub fn party_money(&self, party: &str) -> Result<PartyMoney> {
        party_money(&self.conn, &self.context()?.org, party)
    }

    /// Newest first. `after` is the id of the last row of the previous page.
    pub fn payments(
        &self,
        party: Option<&str>,
        after: Option<&str>,
        limit: u32,
    ) -> Result<Vec<PaymentListRow>> {
        let c = self.context()?;
        let one = if party.is_some() {
            "p.party_id=?2"
        } else {
            "?2 IS NULL"
        };
        let mut st = self.conn.prepare_cached(&format!(
            "{PAYMENT_ROW} WHERE +p.org_id=?1 AND {one} AND p.id<coalesce(?3,'~') ORDER BY p.id DESC LIMIT ?4"
        ))?;
        let rows = st.query_map(params![c.org, party, after, limit], payment_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn payment(&self, id: &str) -> Result<PaymentListRow> {
        let c = self.context()?;
        self.conn
            .query_row(
                &format!("{PAYMENT_ROW} WHERE p.id=?1 AND p.org_id=?2"),
                [id, &c.org],
                payment_row,
            )
            .optional()?
            .ok_or(Error::NotFound("payment"))
    }

    /// Gives up the rest of a bill, for example a few rupees or a customer who will not pay.
    pub fn write_off(&mut self, document: &str, reason: &str) -> Result<()> {
        let reason = clean(reason);
        if reason.is_empty() {
            return Err(Error::Required("reason"));
        }
        let (id, registration) = (self.new_id(), self.registration_type()?);
        self.action(|a| {
            let d = a.head(document)?;
            if d.cancelled || !d.doc_type.is_debit() {
                return Err(Error::BillCancelled);
            }
            let amount = d.payable - d.settled;
            if amount <= 0 {
                return Err(Error::Invalid("amount"));
            }
            a.plain_document(
                &id,
                DocType::WriteOff,
                d.party.as_deref(),
                &registration,
                amount,
                &reason,
                Some(document),
            )?;
            a.settle(
                &Item::Document(id.clone()),
                &Item::Document(document.into()),
                amount,
                d.party.as_deref(),
            )
        })
    }

    /// Sets what the customer owed (positive) or had paid ahead (negative) before the app was used.
    pub fn set_opening_balance(&mut self, party: &str, amount: Paise) -> Result<()> {
        self.party(party)?;
        if amount.abs() > MAX_PAISE {
            return Err(Error::Invalid("amount"));
        }
        let (id, registration) = (self.new_id(), self.registration_type()?);
        self.action(|a| a.set_opening(&id, party, &registration, amount))
    }

    /// Opening balance as it was entered.
    pub fn opening_balance(&self, party: &str) -> Result<Paise> {
        Ok(self.conn.query_row(
            "SELECT coalesce(sum(CASE d.doc_type WHEN 'opening_due' THEN d.payable_paise ELSE -d.payable_paise END),0)
             FROM documents d JOIN document_status s ON s.document_id=d.id
             WHERE d.party_id=?1 AND d.doc_type IN ('opening_due','opening_advance') AND s.cancelled_ms IS NULL",
            [party],
            |r| r.get(0),
        )?)
    }
}

impl Action<'_> {
    pub(crate) fn party_money(&self, party: &str) -> Result<PartyMoney> {
        party_money(&self.tx, &self.ctx.org, party)
    }

    pub(crate) fn set_opening(
        &self,
        id: &str,
        party: &str,
        registration: &str,
        amount: Paise,
    ) -> Result<()> {
        let old: Option<String> = self
            .tx
            .query_row(
                "SELECT d.id FROM documents d JOIN document_status s ON s.document_id=d.id WHERE d.party_id=?1
                 AND d.doc_type IN ('opening_due','opening_advance') AND s.cancelled_ms IS NULL",
                [party],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(old) = old {
            if self.head(&old)?.settled > 0 {
                return Err(Error::OpeningUsed);
            }
            self.cancel_document(&old, "corrected", None)?;
        }
        match amount {
            0 => Ok(()),
            1.. => self.plain_document(
                id,
                DocType::OpeningDue,
                Some(party),
                registration,
                amount,
                "",
                None,
            ),
            _ => self.plain_document(
                id,
                DocType::OpeningAdvance,
                Some(party),
                registration,
                -amount,
                "",
                None,
            ),
        }
    }

    /// Unpaid bills of a customer, oldest first, with the amount due.
    fn open_bills(&self, party: &str) -> Result<Vec<(String, Paise)>> {
        let mut st = self.tx.prepare_cached(
            "SELECT d.id,d.payable_paise-s.paid_paise FROM documents d JOIN document_status s ON s.document_id=d.id
             WHERE d.party_id=?1 AND s.cancelled_ms IS NULL AND d.payable_paise>s.paid_paise
               AND d.doc_type IN ('tax_invoice','bill_of_supply','sales_debit_note','opening_due')
             ORDER BY d.doc_type<>'opening_due', d.doc_date, d.id",
        )?;
        let rows = st.query_map([party], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Unused advances and credit notes of a customer, oldest first.
    fn open_credits(&self, party: &str) -> Result<Vec<(Item, Paise)>> {
        let mut st = self.tx.prepare_cached(
            "SELECT p.id,1,p.amount_paise-s.used_paise,p.created_ms t FROM payments p JOIN payment_status s ON s.payment_id=p.id
             WHERE p.party_id=?1 AND p.direction='in' AND s.cancelled_ms IS NULL AND p.amount_paise>s.used_paise
             UNION ALL
             SELECT d.id,0,d.payable_paise-s.paid_paise,d.created_ms FROM documents d JOIN document_status s ON s.document_id=d.id
             WHERE d.party_id=?1 AND d.doc_type IN ('credit_note','opening_advance') AND s.cancelled_ms IS NULL
               AND d.payable_paise>s.paid_paise
             ORDER BY t,1",
        )?;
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

    pub(crate) fn pay(&self, document: &str, p: &PaymentInput) -> Result<()> {
        let d = self.head(document)?;
        self.take(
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
        p: &PaymentInput,
        party: Option<&str>,
        notes: &str,
        t: DocType,
    ) -> Result<()> {
        if !(1..=MAX_PAISE).contains(&p.amount_paise) {
            return Err(Error::Invalid("amount"));
        }
        // Rule of the spec: never keep a card number, not even when someone types it here.
        let digits = p.reference.bytes().filter(u8::is_ascii_digit).count();
        if p.method == "card" && digits > 12 {
            return Err(Error::CardNumber);
        }
        let number = self.next_number(t)?;
        let direction = if t == DocType::RefundVoucher {
            "out"
        } else {
            "in"
        };
        self.tx.prepare_cached(
            "INSERT INTO payments (id,org_id,party_id,pay_date,method,amount_paise,reference,user_id,device_id,
               created_ms,direction,number,notes) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
        )?
        .execute(params![
            p.id, self.ctx.org, party, self.today.to_string(), p.method, p.amount_paise, clean(&p.reference),
            self.ctx.user, self.ctx.device, self.now, direction, number, clean_lines(notes)
        ])?;
        self.tx.execute(
            "INSERT INTO payment_status (payment_id) VALUES (?1)",
            [&p.id],
        )?;
        Ok(())
    }

    /// Money in. `bills` are paid by it; the rest is the customer's advance.
    fn take(
        &self,
        p: &PaymentInput,
        party: Option<&str>,
        notes: &str,
        bills: &[(String, Paise)],
    ) -> Result<()> {
        let into = account(&p.method)?;
        if self.payment_exists(&p.id)? {
            return Ok(());
        }
        self.insert_payment(p, party, notes, DocType::ReceiptVoucher)?;
        let used: Paise = bills.iter().map(|b| b.1).sum();
        if used > p.amount_paise {
            return Err(Error::PaymentTooLarge);
        }
        if party.is_none() && used < p.amount_paise {
            return Err(Error::Required("customer"));
        }
        let credit = Item::Payment(p.id.clone());
        for (bill, amount) in bills {
            self.join(&credit, &Item::Document(bill.clone()), *amount, party)?;
        }
        // One entry for both parts, so an ordinary paid bill does not need two.
        let source = Source {
            kind: "payment",
            id: &p.id,
            party,
            reverses: None,
        };
        self.post(&payment_in(into, p.amount_paise, used)?, source)?;
        self.record_payment_event("payment.received", &p.id, "payment", "")
    }

    /// Money back to a customer, taken from the given credits.
    pub(crate) fn pay_out(
        &self,
        p: &PaymentInput,
        party: Option<&str>,
        notes: &str,
        from: &[(Item, Paise)],
    ) -> Result<()> {
        let out_of = account(&p.method)?;
        if self.payment_exists(&p.id)? {
            return Ok(());
        }
        self.insert_payment(p, party, notes, DocType::RefundVoucher)?;
        if from.iter().map(|f| f.1).sum::<Paise>() != p.amount_paise {
            return Err(Error::PaymentTooLarge);
        }
        for (credit, amount) in from {
            self.join(credit, &Item::Payment(p.id.clone()), *amount, party)?;
        }
        let source = Source {
            kind: "payment",
            id: &p.id,
            party,
            reverses: None,
        };
        self.post(
            &transfer(Account::CustomerAdvances, out_of, p.amount_paise)?,
            source,
        )?;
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

    /// Adds `amount` (may be negative) to the used part of one side and checks its limits.
    fn use_part(
        &self,
        item: &Item,
        amount: Paise,
        credit: bool,
        party: Option<&str>,
    ) -> Result<()> {
        let (sql, id) = match item {
            Item::Payment(id) => (
                "SELECT p.amount_paise,s.used_paise,s.cancelled_ms IS NOT NULL,p.party_id,p.direction='in'
                 FROM payments p JOIN payment_status s ON s.payment_id=p.id WHERE p.id=?1",
                id,
            ),
            Item::Document(id) => (
                "SELECT d.payable_paise,s.paid_paise,s.cancelled_ms IS NOT NULL,d.party_id,
                        d.doc_type IN ('credit_note','opening_advance','write_off')
                 FROM documents d JOIN document_status s ON s.document_id=d.id WHERE d.id=?1",
                id,
            ),
        };
        let (total, used, cancelled, of, is_credit): (i64, i64, bool, Option<String>, bool) = self
            .tx
            .prepare_cached(sql)?
            .query_row([id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .optional()?
            .ok_or(Error::NotFound("bill"))?;
        if cancelled {
            return Err(Error::BillCancelled);
        }
        if of.as_deref() != party || is_credit != credit {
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
    fn join(&self, credit: &Item, debit: &Item, amount: Paise, party: Option<&str>) -> Result<()> {
        if amount <= 0 {
            return Err(Error::Invalid("amount"));
        }
        if let Item::Document(id) = debit
            && !self.head(id)?.doc_type.is_debit()
        {
            return Err(Error::Invalid("payment"));
        }
        self.use_part(credit, amount, true, party)?;
        self.use_part(debit, amount, false, party)?;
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

    fn post_settlement(&self, document: &str, amount: Paise, party: Option<&str>) -> Result<()> {
        let source = Source {
            kind: "settlement",
            id: document,
            party,
            reverses: None,
        };
        self.post(
            &transfer(Account::CustomerAdvances, Account::Receivable, amount)?,
            source,
        )
    }

    /// Uses a waiting credit for a bill.
    pub(crate) fn settle(
        &self,
        credit: &Item,
        debit: &Item,
        amount: Paise,
        party: Option<&str>,
    ) -> Result<()> {
        self.join(credit, debit, amount, party)?;
        match debit {
            Item::Document(id) => self.post_settlement(id, amount, party),
            Item::Payment(_) => Ok(()),
        }
    }

    pub(crate) fn use_credit(&self, document: &str, amount: Paise) -> Result<()> {
        let party = self
            .head(document)?
            .party
            .ok_or(Error::Required("customer"))?;
        if amount <= 0 {
            return Err(Error::Invalid("amount"));
        }
        let mut left = amount;
        for (credit, open) in self.open_credits(&party)? {
            let part = open.min(left);
            if part > 0 {
                self.settle(
                    &credit,
                    &Item::Document(document.into()),
                    part,
                    Some(&party),
                )?;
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

    /// Undoes every settlement of an item. Returns the other sides with their amounts.
    pub(crate) fn unsettle(&self, item: &Item, party: Option<&str>) -> Result<Vec<(Item, Paise)>> {
        let mut out = vec![];
        for s in self.live(item)? {
            self.use_part(&s.credit, -s.amount, true, party)?;
            self.use_part(&s.debit, -s.amount, false, party)?;
            self.insert_settlement(&s.credit, &s.debit, -s.amount, Some(&s.id))?;
            if let Item::Document(id) = &s.debit {
                self.post_settlement(id, -s.amount, party)?;
            }
            out.push((if s.credit == *item { s.debit } else { s.credit }, s.amount));
        }
        Ok(out)
    }

    /// `with_document` is true when the bill or credit note of the payment is cancelled too.
    pub(crate) fn cancel_payment(&self, id: &str, reason: &str, with_document: bool) -> Result<()> {
        let (party, method, amount, incoming, cancelled): (Option<String>, String, i64, bool, bool) = self
            .tx
            .query_row(
                "SELECT p.party_id,p.method,p.amount_paise,p.direction='in',s.cancelled_ms IS NOT NULL
                 FROM payments p JOIN payment_status s ON s.payment_id=p.id WHERE p.id=?1 AND p.org_id=?2",
                [id, &self.ctx.org],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?
            .ok_or(Error::NotFound("payment"))?;
        if cancelled {
            return Err(Error::PaymentCancelled);
        }
        // Without a customer there is nobody to keep the credit for.
        if party.is_none() && !incoming && !with_document {
            return Err(Error::Required("customer"));
        }
        let item = Item::Payment(id.into());
        if incoming
            && self
                .live(&item)?
                .iter()
                .any(|s| matches!(s.debit, Item::Payment(_)))
        {
            return Err(Error::PaymentRefunded);
        }
        self.unsettle(&item, party.as_deref())?;
        let cash = account(&method)?;
        let journal = if incoming {
            transfer(Account::CustomerAdvances, cash, amount)?
        } else {
            transfer(cash, Account::CustomerAdvances, amount)?
        };
        let source = Source {
            kind: "payment_cancel",
            id,
            party: party.as_deref(),
            reverses: None,
        };
        self.post(&journal, source)?;
        self.tx.execute(
            "UPDATE payment_status SET cancelled_ms=?2,cancel_reason=?3 WHERE payment_id=?1",
            params![id, self.now, reason],
        )?;
        self.record_payment_event("payment.cancelled", id, "payment_cancel", reason)
    }
}
