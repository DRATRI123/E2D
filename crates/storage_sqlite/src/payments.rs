use crate::db::{Action, Change, rows_json};
use crate::journal::Source;
use crate::setup::clean;
use crate::{Error, Result, Store};
use bos_domain::Paise;
use bos_ledger::{Account, payment_in};
use rusqlite::{OptionalExtension, params};
use serde_json::json;

#[derive(Debug, Clone, Default)]
pub struct PaymentInput {
    /// From `new_id`. Sending the same id twice records one payment.
    pub id: String,
    /// cash, upi, bank, card or cheque
    pub method: String,
    pub amount_paise: Paise,
    pub reference: String,
}

fn account(method: &str) -> Result<Account> {
    Ok(match method {
        "cash" => Account::Cash,
        "upi" => Account::Upi,
        "bank" => Account::Bank,
        "card" => Account::Card,
        "cheque" => Account::Cheques,
        _ => return Err(Error::Invalid("payment_method")),
    })
}

impl Store {
    /// Records money received for a bill.
    pub fn record_payment(&mut self, document: &str, p: &PaymentInput) -> Result<()> {
        self.action(|a| a.pay(document, p))
    }
}

impl Action<'_> {
    pub(crate) fn pay(&self, document: &str, p: &PaymentInput) -> Result<()> {
        let into = account(&p.method)?;
        if p.amount_paise <= 0 {
            return Err(Error::Invalid("amount"));
        }
        let known: Option<String> = self
            .tx
            .query_row("SELECT id FROM payments WHERE id=?1", [&p.id], |r| r.get(0))
            .optional()?;
        if known.is_some() {
            return Ok(());
        }
        let (party, payable, paid, cancelled): (Option<String>, i64, i64, bool) = self
            .tx
            .query_row(
                "SELECT d.party_id,d.payable_paise,s.paid_paise,s.cancelled_ms IS NOT NULL
                 FROM documents d JOIN document_status s ON s.document_id=d.id
                 WHERE d.id=?1 AND d.org_id=?2",
                [document, &self.ctx.org],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?
            .ok_or(Error::NotFound("bill"))?;
        if cancelled {
            return Err(Error::BillCancelled);
        }
        if p.amount_paise > payable - paid {
            return Err(Error::PaymentTooLarge);
        }
        self.tx.execute(
            "INSERT INTO payments VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![
                p.id,
                self.ctx.org,
                party,
                self.today.to_string(),
                p.method,
                p.amount_paise,
                clean(&p.reference),
                self.ctx.user,
                self.ctx.device,
                self.now
            ],
        )?;
        self.tx.execute(
            "INSERT INTO payment_allocations VALUES (?1,?2,?3)",
            params![p.id, document, p.amount_paise],
        )?;
        self.tx.execute(
            "UPDATE document_status SET paid_paise=paid_paise+?2 WHERE document_id=?1",
            params![document, p.amount_paise],
        )?;
        let source = Source {
            kind: "payment",
            id: &p.id,
            party: party.as_deref(),
            reverses: None,
        };
        self.post(&payment_in(into, p.amount_paise)?, source)?;
        let after = json!({
            "payments": rows_json(&self.tx, "payments", "id", &p.id)?,
            "payment_allocations": rows_json(&self.tx, "payment_allocations", "payment_id", &p.id)?,
            "journal": self.journal_json("payment", &p.id)?,
        });
        self.record(
            "payment.received",
            &p.id,
            Change {
                after,
                ..Default::default()
            },
        )
    }
}
