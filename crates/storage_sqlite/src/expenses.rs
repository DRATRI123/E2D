//! Money spent on running the business. Stock purchases are separate and come in R3.
use crate::db::{Action, Change, rows_json};
use crate::journal::Source;
use crate::money::PaymentInput;
use crate::setup::clean;
use crate::{Error, Result, Store};
use bos_domain::{Date, MAX_PAISE, Paise};
use bos_ledger::transfer_codes;
use rusqlite::{OptionalExtension, params};
use serde_json::json;

#[derive(Debug, Clone, Default)]
pub struct ExpenseInput {
    /// Id, method, amount and reference.
    pub payment: PaymentInput,
    /// Code of the expense head.
    pub head: String,
    /// None is today. A bill found later can be entered with its own date.
    pub date: Option<Date>,
    pub paid_to: String,
    pub notes: String,
}

#[derive(Debug, Clone)]
pub struct ExpenseHead {
    pub code: String,
    pub name: String,
    /// False for heads that the owner added.
    pub built_in: bool,
}

#[derive(Debug, Clone)]
pub struct ExpenseRow {
    pub id: String,
    pub date: Date,
    pub head_code: String,
    pub head_name: String,
    pub method: String,
    pub amount_paise: Paise,
    pub paid_to: String,
    pub notes: String,
    pub cancelled: bool,
    pub cancel_reason: String,
}

impl Store {
    pub fn expense_heads(&self) -> Result<Vec<ExpenseHead>> {
        let c = self.context()?;
        let mut st = self.conn.prepare_cached(
            "SELECT code,name,is_system FROM accounts WHERE org_id=?1 AND kind='expense' AND code>='6000' AND archived=0 ORDER BY code",
        )?;
        let rows = st.query_map([&c.org], |r| {
            Ok(ExpenseHead {
                code: r.get(0)?,
                name: r.get(1)?,
                built_in: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Adds an expense head and returns its code. An existing name is reused.
    pub fn add_expense_head(&mut self, name: &str) -> Result<String> {
        let name = clean(name);
        if name.is_empty() {
            return Err(Error::Required("name"));
        }
        if let Some(h) = self
            .expense_heads()?
            .into_iter()
            .find(|h| h.name.eq_ignore_ascii_case(&name))
        {
            return Ok(h.code);
        }
        self.action(|a| {
            let last: i64 = a.tx.query_row(
                "SELECT max(cast(code AS INTEGER)) FROM accounts WHERE org_id=?1 AND code BETWEEN '6000' AND '9999'",
                [&a.ctx.org],
                |r| r.get(0),
            )?;
            // Heads of the owner start at 7000, away from later built-in ones.
            let code = last.max(6999) + 1;
            if code > 9999 {
                return Err(Error::Invalid("name"));
            }
            // Another device may take the same number at the same time, so the letters of this one follow.
            let code = if a.ctx.linked { format!("{code}{}", a.ctx.series) } else { code.to_string() };
            let id = a.id();
            a.tx.execute(
                "INSERT INTO accounts (id,org_id,code,name,kind) VALUES (?1,?2,?3,?4,'expense')",
                params![id, a.ctx.org, code, name],
            )?;
            let after = rows_json(&a.tx, "accounts", "id", &id)?;
            a.record("account.created", &id, Change { after, ..Default::default() })?;
            Ok(code)
        })
    }

    pub fn save_expense(&mut self, e: &ExpenseInput) -> Result<()> {
        let today = self.today();
        let date = e.date.unwrap_or(today);
        if date > today {
            return Err(Error::Invalid("date"));
        }
        self.action(|a| a.save_expense(e, date))
    }

    pub fn cancel_expense(&mut self, id: &str, reason: &str) -> Result<()> {
        let reason = clean(reason);
        if reason.is_empty() {
            return Err(Error::Required("reason"));
        }
        self.action(|a| {
            a.check_not_matched(id)?;
            let n = a.tx.execute(
                "UPDATE expense_status SET cancelled_ms=?2,cancel_reason=?3 WHERE expense_id=?1 AND cancelled_ms IS NULL",
                params![id, a.now, reason],
            )?;
            if n == 0 {
                return Err(Error::NotFound("expense"));
            }
            let entry: String = a.tx.query_row(
                "SELECT id FROM journal_entries WHERE source_type='expense' AND source_id=?1",
                [id],
                |r| r.get(0),
            )?;
            a.reverse(&entry, "expense_cancel", id)?;
            a.record_expense("expense.cancelled", id, "expense_cancel", &reason)
        })
    }

    /// Newest first. `after` is the id of the last row of the previous page.
    pub fn expenses(&self, after: Option<&str>, limit: u32) -> Result<Vec<ExpenseRow>> {
        let c = self.context()?;
        let mut st = self.conn.prepare_cached(
            "SELECT e.id,e.expense_date,a.code,a.name,e.method,e.amount_paise,e.paid_to,e.notes,
                    s.cancelled_ms IS NOT NULL,s.cancel_reason
             FROM expenses e CROSS JOIN expense_status s ON s.expense_id=e.id JOIN accounts a ON a.id=e.account_id
             WHERE +e.org_id=?1 AND e.id<coalesce(?2,'~') ORDER BY e.id DESC LIMIT ?3",
        )?;
        let rows = st.query_map(params![c.org, after, limit], |r| {
            Ok(ExpenseRow {
                id: r.get(0)?,
                date: crate::documents::date_col(r, 1)?,
                head_code: r.get(2)?,
                head_name: r.get(3)?,
                method: r.get(4)?,
                amount_paise: r.get(5)?,
                paid_to: r.get(6)?,
                notes: r.get(7)?,
                cancelled: r.get(8)?,
                cancel_reason: r.get(9)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

impl Action<'_> {
    fn save_expense(&self, e: &ExpenseInput, date: Date) -> Result<()> {
        let p = &e.payment;
        // A cheque for an expense is taken from the bank at once; only the cheques of customers
        // and suppliers are followed until they clear.
        let cash = self.money_account(&PaymentInput {
            method: if p.method == "cheque" {
                "bank"
            } else {
                &p.method
            }
            .into(),
            ..p.clone()
        })?;
        if !(1..=MAX_PAISE).contains(&p.amount_paise) {
            return Err(Error::Invalid("amount"));
        }
        let known: Option<i64> = self
            .tx
            .query_row("SELECT 1 FROM expenses WHERE id=?1", [&p.id], |r| r.get(0))
            .optional()?;
        if known.is_some() {
            return Ok(());
        }
        let head: String = self
            .tx
            .query_row(
                "SELECT id FROM accounts WHERE org_id=?1 AND code=?2 AND kind='expense' AND code>='6000'",
                [&self.ctx.org, &e.head],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(Error::Required("expense_head"))?;
        let notes = [clean(&e.notes), clean(&p.reference)]
            .join(" ")
            .trim()
            .to_string();
        self.tx.execute(
            "INSERT INTO expenses (id,org_id,branch_id,account_id,expense_date,method,amount_paise,paid_to,notes,
               user_id,device_id,created_ms,bank_account_id)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,
               (SELECT id FROM accounts WHERE org_id=?2 AND code=?13 AND code<>'1000'))",
            params![
                p.id,
                self.ctx.org,
                self.ctx.branch,
                head,
                date.to_string(),
                p.method,
                p.amount_paise,
                clean(&e.paid_to),
                notes,
                self.ctx.user,
                self.ctx.device,
                self.now,
                cash
            ],
        )?;
        self.tx.execute(
            "INSERT INTO expense_status (expense_id) VALUES (?1)",
            [&p.id],
        )?;
        let source = Source {
            kind: "expense",
            id: &p.id,
            party: None,
            reverses: None,
        };
        self.post_on(
            &transfer_codes(&e.head, &cash, p.amount_paise)?,
            source,
            date,
        )?;
        self.record_expense("expense.created", &p.id, "expense", "")
    }

    fn record_expense(&self, kind: &str, id: &str, source: &str, reason: &str) -> Result<()> {
        let after = json!({
            "expenses": rows_json(&self.tx, "expenses", "id", id)?,
            "expense_status": rows_json(&self.tx, "expense_status", "expense_id", id)?,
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
}
