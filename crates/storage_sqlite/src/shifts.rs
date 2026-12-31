//! The till: opened with counted cash, closed with counted cash.
use crate::db::{Change, rows_json};
use crate::setup::clean_lines;
use crate::{Error, Result, Store};
use bos_domain::{MAX_PAISE, Paise};
use bos_ledger::Account;
use rusqlite::params;
use serde_json::json;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShiftRow {
    pub id: String,
    pub opened_ms: i64,
    pub opening_paise: Paise,
    /// Opening cash, plus cash in, less cash out. For an open shift: until now.
    pub expected_paise: Paise,
    pub closed_ms: Option<i64>,
    pub counted_paise: Option<Paise>,
    pub notes: String,
}

impl Store {
    /// The open shift of this phone.
    pub fn open_shift(&self) -> Result<Option<ShiftRow>> {
        Ok(self.shifts(1)?.into_iter().find(|s| s.closed_ms.is_none()))
    }

    /// Newest first.
    pub fn shifts(&self, limit: u32) -> Result<Vec<ShiftRow>> {
        let c = self.context()?;
        let mut st = self.conn.prepare_cached(
            "SELECT s.id,s.opened_ms,s.opening_paise,coalesce(s.expected_paise,s.opening_paise+(
                SELECT coalesce(sum(l.debit_paise-l.credit_paise),0) FROM journal_entries e
                JOIN journal_lines l ON l.entry_id=e.id JOIN accounts a ON a.id=l.account_id
                WHERE a.org_id=s.org_id AND a.code='1000' AND e.created_ms>=s.opened_ms)),
                s.closed_ms,s.counted_paise,s.notes
             FROM cash_shifts s WHERE s.device_id=?1 ORDER BY s.id DESC LIMIT ?2",
        )?;
        let rows = st.query_map(params![c.device, limit], |r| {
            Ok(ShiftRow {
                id: r.get(0)?,
                opened_ms: r.get(1)?,
                opening_paise: r.get(2)?,
                expected_paise: r.get(3)?,
                closed_ms: r.get(4)?,
                counted_paise: r.get(5)?,
                notes: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn start_shift(&mut self, id: &str, cash_paise: Paise) -> Result<()> {
        if !(0..=MAX_PAISE).contains(&cash_paise) {
            return Err(Error::Invalid("amount"));
        }
        match self.open_shift()? {
            Some(s) if s.id == id => return Ok(()),
            Some(_) => return Err(Error::ShiftOpen),
            None => {}
        }
        self.action(|a| {
            a.tx.execute(
                "INSERT INTO cash_shifts (id,org_id,device_id,user_id,opened_ms,opening_paise) VALUES (?1,?2,?3,?4,?5,?6)",
                params![id, a.ctx.org, a.ctx.device, a.ctx.user, a.now, cash_paise],
            )?;
            let after = rows_json(&a.tx, "cash_shifts", "id", id)?;
            a.record("shift.opened", id, Change { after, ..Default::default() })
        })
    }

    /// Closes the open shift. Missing or extra cash goes to its own account.
    pub fn close_shift(&mut self, counted_paise: Paise, notes: &str) -> Result<ShiftRow> {
        if !(0..=MAX_PAISE).contains(&counted_paise) {
            return Err(Error::Invalid("amount"));
        }
        let s = self.open_shift()?.ok_or(Error::NotFound("shift"))?;
        let notes = clean_lines(notes);
        let voucher = self.new_id();
        self.action(|a| {
            a.tx.execute(
                "UPDATE cash_shifts SET closed_ms=?2,expected_paise=?3,counted_paise=?4,notes=?5 WHERE id=?1",
                params![s.id, a.now, s.expected_paise, counted_paise, notes],
            )?;
            let missing = s.expected_paise - counted_paise;
            if missing != 0 {
                let lines = [
                    (Account::CashDifference.code().to_string(), missing),
                    (Account::Cash.code().to_string(), -missing),
                ];
                a.voucher(&voucher, "shift", a.today, &lines, &notes)?;
            }
            let after = json!({ "cash_shifts": rows_json(&a.tx, "cash_shifts", "id", &s.id)? });
            a.record("shift.closed", &s.id, Change { after, ..Default::default() })
        })?;
        let closed: Option<ShiftRow> = self.shifts(1)?.into_iter().next();
        closed.ok_or(Error::NotFound("shift"))
    }
}
