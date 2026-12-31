//! Money in and out for customers and suppliers. The rules behind it are in `settle`.
use crate::db::Change;
use crate::settle::Item;
use crate::setup::clean;
use crate::{Error, Result, Store};
use bos_documents::{DocType, Side};
use bos_domain::{Date, MAX_PAISE, Paise};
use bos_ledger::Account;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PaymentInput {
    /// From `new_id`. Sending the same id twice records one payment.
    pub id: String,
    /// cash, upi, bank, card or cheque
    pub method: String,
    pub amount_paise: Paise,
    pub reference: String,
    /// One of the owner's bank accounts. None uses the usual account of the method.
    pub bank_account: Option<String>,
    /// Date written on a cheque. None is today.
    pub cheque_date: Option<Date>,
}

/// Money from a customer, or to a supplier, that is not tied to one bill.
#[derive(Debug, Clone, Default)]
pub struct ReceiptInput {
    pub side: Side,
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
    /// Unpaid bills of this party as a supplier.
    pub payable_paise: Paise,
    /// Paid ahead to the supplier, and open returns.
    pub paid_ahead_paise: Paise,
}

#[derive(Debug, Clone)]
pub struct PaymentListRow {
    pub side: Side,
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
           (SELECT id FROM accounts WHERE org_id=?1 AND code IN ('1100','2000','2010','1300')) GROUP BY a.code",
    )?;
    let mut rows = st.query([org, party])?;
    while let Some(r) = rows.next()? {
        match r.get::<_, String>(0)?.as_str() {
            "1100" => m.due_paise = r.get(1)?,
            "2010" => m.payable_paise = -r.get::<_, i64>(1)?,
            "1300" => m.paid_ahead_paise = r.get(1)?,
            _ => m.advance_paise = -r.get::<_, i64>(1)?,
        }
    }
    Ok(m)
}

const PAYMENT_ROW: &str = "SELECT p.id,p.number,p.pay_date,p.direction='in',coalesce(c.name,''),p.method,
    p.amount_paise,s.used_paise,p.reference,p.notes,s.cancelled_ms IS NOT NULL,s.cancel_reason,p.side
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
        side: Side::parse(&r.get::<_, String>(12)?),
    })
}

impl Store {
    /// Records money received for one bill.
    pub fn record_payment(&mut self, document: &str, p: &PaymentInput) -> Result<()> {
        self.action(|a| a.pay(document, p))
    }

    /// Records money from a customer or to a supplier: for chosen bills, for the oldest bills, or as an advance.
    pub fn receive_payment(&mut self, r: &ReceiptInput) -> Result<()> {
        self.party(&r.party_id)?;
        self.action(|a| {
            let mut left = r.payment.amount_paise;
            let mut bills = r.bills.clone();
            if r.oldest_first {
                bills.clear();
                for (id, due) in a.open_bills(r.side, &r.party_id)? {
                    let part = due.min(left);
                    if part > 0 {
                        bills.push((id, part));
                        left -= part;
                    }
                }
            }
            a.take(r.side, &r.payment, Some(&r.party_id), &r.notes, &bills)
        })
    }

    /// Uses waiting advances and open notes for a bill of the same party, oldest first.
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

    /// Gives a customer's advance or credit back, or takes money back from a supplier.
    pub fn refund(&mut self, side: Side, party: &str, p: &PaymentInput, notes: &str) -> Result<()> {
        self.party(party)?;
        self.action(|a| {
            let mut left = p.amount_paise;
            let mut from = vec![];
            for (item, open) in a.open_ahead(side, party)? {
                let part = open.min(left);
                if part > 0 {
                    from.push((item, part));
                    left -= part;
                }
            }
            if left > 0 {
                return Err(Error::PaymentTooLarge);
            }
            a.pay_back(side, p, Some(party), notes, &from)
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
                Side::Customer,
                &Item::Document(id.clone()),
                &Item::Document(document.into()),
                amount,
                d.party.as_deref(),
            )
        })
    }

    /// Sets what the customer owed (positive) or had paid ahead (negative) before the app was used.
    /// For a supplier: what is owed (positive) or was paid ahead (negative).
    pub fn set_opening_balance(&mut self, side: Side, party: &str, amount: Paise) -> Result<()> {
        self.party(party)?;
        if amount.abs() > MAX_PAISE {
            return Err(Error::Invalid("amount"));
        }
        let (id, registration) = (self.new_id(), self.registration_type()?);
        self.action(|a| a.set_opening(side, &id, party, &registration, amount))
    }

    /// Opening balance as it was entered.
    pub fn opening_balance(&self, side: Side, party: &str) -> Result<Paise> {
        let (due, ahead) = crate::settle::opening_types(side);
        Ok(self.conn.query_row(
            "SELECT coalesce(sum(CASE d.doc_type WHEN ?2 THEN d.payable_paise ELSE -d.payable_paise END),0)
             FROM documents d JOIN document_status s ON s.document_id=d.id
             WHERE d.party_id=?1 AND d.doc_type IN (?2,?3) AND s.cancelled_ms IS NULL",
            [party, due.as_str(), ahead.as_str()],
            |r| r.get(0),
        )?)
    }
}
