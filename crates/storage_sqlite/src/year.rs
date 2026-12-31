//! Locking of finished periods, and closing of a financial year.
use crate::db::Change;
use crate::setup::clean;
use crate::{Error, Result, Store};
use bos_domain::{Date, Paise};
use bos_ledger::Account;
use rusqlite::{OptionalExtension, params};
use serde_json::json;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YearRow {
    /// 26-27
    pub fy: String,
    pub first_day: Date,
    pub last_day: Date,
    pub closed: bool,
    /// The year is over and every earlier one is closed.
    pub can_close: bool,
}

impl Store {
    pub fn locked_until(&self) -> Result<Option<Date>> {
        let c = self.context()?;
        let text: Option<String> = self
            .conn
            .query_row(
                "SELECT locked_until FROM period_locks WHERE org_id=?1",
                [&c.org],
                |r| r.get(0),
            )
            .optional()?;
        Ok(text.map(|t| t.parse()).transpose()?)
    }

    /// Nothing can be entered on or before this day. Moving the lock back needs a reason.
    pub fn set_lock(&mut self, until: Option<Date>, reason: &str) -> Result<()> {
        let reason = clean(reason);
        let old = self.locked_until()?;
        if until.is_some_and(|d| d >= self.today()) {
            return Err(Error::Invalid("date"));
        }
        if old == until {
            return Ok(());
        }
        if until < old {
            if reason.is_empty() {
                return Err(Error::Required("reason"));
            }
            if let Some(y) = self.years()?.iter().rev().find(|y| y.closed)
                && until.is_none_or(|d| d < y.last_day)
            {
                return Err(Error::HasFollower(y.fy.clone()));
            }
        }
        self.action(|a| {
            match until {
                Some(d) => a.tx.execute(
                    "INSERT INTO period_locks VALUES (?1,?2) ON CONFLICT (org_id) DO UPDATE SET locked_until=excluded.locked_until",
                    params![a.ctx.org, d.to_string()],
                )?,
                None => a.tx.execute("DELETE FROM period_locks WHERE org_id=?1", [&a.ctx.org])?,
            };
            let day = |d: Option<Date>| json!({ "locked_until": d.map(|d| d.to_string()) });
            a.record(
                "period.locked",
                &a.ctx.org,
                Change {
                    before: Some(day(old)),
                    after: day(until),
                    reason: &reason,
                },
            )
        })
    }

    /// Financial years with entries, oldest first.
    pub fn years(&self) -> Result<Vec<YearRow>> {
        let c = self.context()?;
        let first: Option<String> = self.conn.query_row(
            "SELECT min(entry_date) FROM journal_entries WHERE org_id=?1",
            [&c.org],
            |r| r.get(0),
        )?;
        let today = self.today();
        let mut day: Date = match first {
            Some(d) => d.parse::<Date>()?.fy_start(),
            None => today.fy_start(),
        };
        let mut out: Vec<YearRow> = vec![];
        while day <= today {
            let fy = day.fy_label();
            let closed: Option<i64> = self
                .conn
                .query_row(
                    "SELECT 1 FROM financial_years WHERE org_id=?1 AND fy=?2 AND closed_ms IS NOT NULL",
                    [&c.org, &fy],
                    |r| r.get(0),
                )
                .optional()?;
            out.push(YearRow {
                fy,
                first_day: day,
                last_day: day.fy_end(),
                closed: closed.is_some(),
                can_close: closed.is_none() && day.fy_end() < today && out.iter().all(|y| y.closed),
            });
            day = day.fy_end().add_days(1);
        }
        Ok(out)
    }

    /// Moves the profit of the year to "Profit of earlier years" and locks the year.
    pub fn close_year(&mut self, fy: &str) -> Result<()> {
        let year = self
            .years()?
            .into_iter()
            .find(|y| y.fy == fy && y.can_close)
            .ok_or_else(|| Error::YearNotReady(fy.into()))?;
        if let Some(p) = self.check_data()?.first() {
            return Err(Error::YearNotReady(p.check.into()));
        }
        let id = self.new_id();
        let locked = self.locked_until()?;
        self.action(|a| {
            let mut st = a.tx.prepare(
                "SELECT a.code,sum(l.credit_paise-l.debit_paise) FROM journal_entries e
                 JOIN journal_lines l ON l.entry_id=e.id JOIN accounts a ON a.id=l.account_id
                 WHERE e.org_id=?1 AND e.entry_date<=?2 AND a.kind IN ('income','expense')
                 GROUP BY a.id HAVING sum(l.credit_paise-l.debit_paise)<>0 ORDER BY a.code",
            )?;
            let mut lines: Vec<(String, Paise)> = st
                .query_map(params![a.ctx.org, year.last_day.to_string()], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })?
                .collect::<rusqlite::Result<_>>()?;
            // A closing entry is dated in the year, so that year must be open for a moment.
            a.tx.execute("DELETE FROM period_locks WHERE org_id=?1", [&a.ctx.org])?;
            if !lines.is_empty() {
                let profit: Paise = lines.iter().map(|l| l.1).sum();
                lines.push((Account::EarlierProfit.code().into(), -profit));
                a.voucher(&id, "year_close", year.last_day, &lines, &year.fy)?;
            }
            a.tx.execute(
                "INSERT INTO financial_years VALUES (?1,?2,?3)
                 ON CONFLICT (org_id,fy) DO UPDATE SET closed_ms=excluded.closed_ms",
                params![a.ctx.org, year.fy, a.now],
            )?;
            let until = locked.map_or(year.last_day, |l| l.max(year.last_day));
            a.tx.execute(
                "INSERT INTO period_locks VALUES (?1,?2)",
                params![a.ctx.org, until.to_string()],
            )?;
            a.record(
                "year.closed",
                &year.fy,
                Change {
                    after: json!({ "fy": year.fy, "locked_until": until.to_string() }),
                    ..Default::default()
                },
            )
        })
    }

    /// Opens the last closed year again, for a correction that the accountant asks for.
    pub fn reopen_year(&mut self, fy: &str, reason: &str) -> Result<()> {
        let reason = clean(reason);
        if reason.is_empty() {
            return Err(Error::Required("reason"));
        }
        let year = self
            .years()?
            .into_iter()
            .rev()
            .find(|y| y.closed)
            .filter(|y| y.fy == fy)
            .ok_or_else(|| Error::YearNotReady(fy.into()))?;
        self.action(|a| {
            a.tx.execute("DELETE FROM period_locks WHERE org_id=?1", [&a.ctx.org])?;
            let entry: Option<(String, String)> = a
                .tx
                .query_row(
                    "SELECT e.id,e.source_id FROM journal_entries e
                     WHERE e.org_id=?1 AND e.source_type='year_close' AND e.entry_date=?2 AND e.reverses_id IS NULL
                       AND NOT EXISTS (SELECT 1 FROM journal_entries r WHERE r.reverses_id=e.id)",
                    params![a.ctx.org, year.last_day.to_string()],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            if let Some((entry, voucher)) = entry {
                a.reverse_on(&entry, "year_close", &voucher, year.last_day)?;
                a.tx.execute(
                    "UPDATE journal_voucher_status SET cancelled_ms=?2,cancel_reason=?3 WHERE voucher_id=?1",
                    params![voucher, a.now, reason],
                )?;
                a.record_voucher("voucher.cancelled", &voucher, "year_close", &reason)?;
            }
            a.tx.execute(
                "UPDATE financial_years SET closed_ms=NULL WHERE org_id=?1 AND fy=?2",
                [&a.ctx.org, &year.fy],
            )?;
            let until = year.first_day.add_days(-1);
            a.tx.execute(
                "INSERT INTO period_locks VALUES (?1,?2)",
                params![a.ctx.org, until.to_string()],
            )?;
            a.record(
                "year.reopened",
                &year.fy,
                Change {
                    after: json!({ "fy": year.fy, "locked_until": until.to_string() }),
                    reason: &reason,
                    ..Default::default()
                },
            )
        })
    }
}
