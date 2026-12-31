use crate::{Error, Result, db::Action};
use bos_domain::Date;
use bos_ledger::{Account, Journal};
use rusqlite::{OptionalExtension, params};

/// What a journal entry came from.
#[derive(Clone, Copy)]
pub(crate) struct Source<'a> {
    pub kind: &'a str,
    pub id: &'a str,
    pub party: Option<&'a str>,
    pub reverses: Option<&'a str>,
}

impl Action<'_> {
    /// Writes and posts a balanced journal. Does nothing for an empty one.
    pub fn post(&self, journal: &Journal, source: Source) -> Result<()> {
        self.post_on(journal, source, self.today)
    }

    pub fn post_on(&self, journal: &Journal, source: Source, date: Date) -> Result<()> {
        if journal.is_empty() {
            return Ok(());
        }
        self.check_open(date)?;
        let id = self.id();
        self.tx.prepare_cached(
            "INSERT INTO journal_entries (id,org_id,entry_date,source_type,source_id,reverses_id,created_ms)
             VALUES (?1,?2,?3,?4,?5,?6,?7)",
        )?
        .execute(params![id, self.ctx.org, date.to_string(), source.kind, source.id,
                         source.reverses, self.now])?;
        let mut st = self.tx.prepare_cached(
            "INSERT INTO journal_lines VALUES (?1,?2,(SELECT id FROM accounts WHERE org_id=?3 AND code=?4),?5,?6,?7)",
        )?;
        for (i, l) in journal.lines().iter().enumerate() {
            let of_party = [
                Account::Receivable,
                Account::CustomerAdvances,
                Account::Payable,
                Account::SupplierAdvances,
            ]
            .iter()
            .any(|a| a.code() == l.code);
            st.execute(params![
                id,
                i as i64 + 1,
                self.ctx.org,
                l.code,
                source.party.filter(|_| of_party),
                l.debit,
                l.credit
            ])?;
        }
        self.finish(&id)
    }

    /// The owner can lock the books up to a day. The database refuses entries there as well.
    pub(crate) fn check_open(&self, date: Date) -> Result<()> {
        let locked: Option<String> = self
            .tx
            .prepare_cached("SELECT locked_until FROM period_locks WHERE org_id=?1")?
            .query_row([&self.ctx.org], |r| r.get(0))
            .optional()?;
        match locked.map(|d| d.parse::<Date>()).transpose()? {
            Some(d) if date <= d => Err(Error::PeriodLocked(d)),
            _ => Ok(()),
        }
    }

    /// Posts the mirror image of an earlier entry.
    pub fn reverse(&self, entry: &str, kind: &str, source_id: &str) -> Result<()> {
        self.reverse_on(entry, kind, source_id, self.today)
    }

    pub fn reverse_on(&self, entry: &str, kind: &str, source_id: &str, date: Date) -> Result<()> {
        self.check_open(date)?;
        let id = self.id();
        self.tx.execute(
            "INSERT INTO journal_entries (id,org_id,entry_date,source_type,source_id,reverses_id,created_ms)
             VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![id, self.ctx.org, date.to_string(), kind, source_id, entry, self.now],
        )?;
        self.tx.execute(
            "INSERT INTO journal_lines SELECT ?1,line_no,account_id,party_id,credit_paise,debit_paise
             FROM journal_lines WHERE entry_id=?2",
            [&id, entry],
        )?;
        self.finish(&id)
    }

    fn finish(&self, id: &str) -> Result<()> {
        self.tx
            .prepare_cached("UPDATE journal_entries SET posted=1 WHERE id=?1")?
            .execute([id])?;
        self.tx
            .prepare_cached(
                "INSERT INTO account_balances
                 SELECT account_id,sum(debit_paise-credit_paise) FROM journal_lines WHERE entry_id=?1 GROUP BY account_id
                 ON CONFLICT (account_id) DO UPDATE SET balance_paise=balance_paise+excluded.balance_paise",
            )?
            .execute([id])?;
        Ok(())
    }
}
