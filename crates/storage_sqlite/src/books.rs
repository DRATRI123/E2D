//! The chart of accounts, and entries made by hand.
use crate::db::{Action, Change, rows_json};
use crate::journal::Source;
use crate::setup::{clean, clean_lines};
use crate::{Error, Result, Store};
use bos_domain::{Date, MAX_PAISE, Paise};
use bos_ledger::{Account, by_hand};
use rusqlite::{OptionalExtension, params};
use serde_json::json;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountRow {
    pub id: String,
    pub code: String,
    pub name: String,
    /// asset, liability, equity, income or expense
    pub kind: String,
    /// The name of a built-in account is translated.
    pub built_in: bool,
    /// Cash, bank and similar.
    pub money: bool,
    /// Documents write into it, so it takes no entries by hand.
    pub protected: bool,
    pub last4: String,
    /// Debit less credit.
    pub balance_paise: Paise,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum VoucherKind {
    #[default]
    Journal,
    /// Between cash, bank and similar.
    Contra,
    /// Balances from before the app. The other side is "Opening balance".
    Opening,
}

impl VoucherKind {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Journal => "journal",
            Self::Contra => "contra",
            Self::Opening => "opening",
        }
    }
}

#[derive(Debug, Clone)]
pub struct VoucherLine {
    pub account_id: String,
    /// Above zero is debit, below zero is credit.
    pub amount_paise: Paise,
}

#[derive(Debug, Clone, Default)]
pub struct VoucherInput {
    pub id: String,
    pub kind: VoucherKind,
    /// None is today.
    pub date: Option<Date>,
    pub lines: Vec<VoucherLine>,
    pub notes: String,
}

#[derive(Debug, Clone)]
pub struct VoucherRow {
    pub id: String,
    /// journal, contra, opening, shift or year_close
    pub kind: String,
    /// With the letters of the device when several devices write vouchers: B2-7.
    pub number: String,
    pub date: Date,
    pub notes: String,
    pub cancelled: bool,
    pub cancel_reason: String,
    pub lines: Vec<VoucherEntry>,
}

#[derive(Debug, Clone)]
pub struct VoucherEntry {
    pub code: String,
    pub name: String,
    pub built_in: bool,
    pub amount_paise: Paise,
}

/// These always equal the documents or the stock behind them.
const PROTECTED: [Account; 11] = [
    Account::Receivable,
    Account::CustomerAdvances,
    Account::Payable,
    Account::SupplierAdvances,
    Account::Inventory,
    Account::GoodsOnChallan,
    Account::GoodsMoving,
    Account::GoodsReceived,
    Account::Cheques,
    Account::OpeningEquity,
    Account::EarlierProfit,
];

fn protected(code: &str) -> bool {
    PROTECTED.iter().any(|a| a.code() == code)
}

/// First and last code for accounts made by the owner.
fn own_codes(kind: &str, money: bool) -> Result<(i64, i64)> {
    Ok(match kind {
        "asset" if money => (1050, 1099),
        "asset" => (1800, 1999),
        "liability" => (2600, 2999),
        "equity" => (3200, 3999),
        "income" => (4200, 4999),
        "expense" => (7000, 9999),
        _ => return Err(Error::Invalid("account_kind")),
    })
}

impl Store {
    pub fn accounts(&self) -> Result<Vec<AccountRow>> {
        let c = self.context()?;
        let mut st = self.conn.prepare_cached(
            "SELECT a.id,a.code,a.name,a.kind,a.is_system,a.role='money',coalesce(k.number_last4,''),
                    coalesce(b.balance_paise,0)
             FROM accounts a LEFT JOIN account_balances b ON b.account_id=a.id LEFT JOIN bank_accounts k ON k.account_id=a.id
             WHERE a.org_id=?1 AND a.archived=0 ORDER BY a.code",
        )?;
        let rows = st.query_map([&c.org], |r| {
            let code: String = r.get(1)?;
            Ok(AccountRow {
                id: r.get(0)?,
                protected: protected(&code),
                code,
                name: r.get(2)?,
                kind: r.get(3)?,
                built_in: r.get(4)?,
                money: r.get(5)?,
                last4: r.get(6)?,
                balance_paise: r.get(7)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Adds an account of the owner, or renames it. `last4` is only for bank accounts: the full
    /// number is never kept.
    pub fn save_account(
        &mut self,
        id: &str,
        name: &str,
        kind: &str,
        money: bool,
        last4: &str,
    ) -> Result<()> {
        let name = clean(name);
        if name.is_empty() {
            return Err(Error::Required("name"));
        }
        let last4 = last4.trim();
        if last4.len() > 4 || !last4.bytes().all(|b| b.is_ascii_digit()) {
            return Err(Error::Invalid("last4"));
        }
        let (first, last) = own_codes(kind, money)?;
        let all = self.accounts()?;
        if all
            .iter()
            .any(|a| a.id != id && a.name.eq_ignore_ascii_case(&name))
        {
            return Err(Error::AlreadyExists(name));
        }
        if all.iter().any(|a| a.id == id && a.built_in) {
            return Err(Error::ProtectedAccount(name));
        }
        self.action(|a| {
            let highest: Option<i64> = a.tx.query_row(
                "SELECT max(cast(code AS INTEGER)) FROM accounts WHERE org_id=?1 AND cast(code AS INTEGER) BETWEEN ?2 AND ?3",
                params![a.ctx.org, first, last],
                |r| r.get(0),
            )?;
            let number = highest.map_or(first, |h| h + 1);
            // Another device may take the same number at the same time, so the letters of this one follow.
            let code = if a.ctx.linked { format!("{number}{}", a.ctx.series) } else { number.to_string() };
            a.changed("accounts", "account.saved", id, || {
                let n = a.tx.execute(
                    "UPDATE accounts SET name=?2 WHERE id=?1 AND org_id=?3",
                    params![id, name, a.ctx.org],
                )?;
                if n == 0 {
                    if number > last {
                        return Err(Error::Invalid("account_kind"));
                    }
                    a.tx.execute(
                        "INSERT INTO accounts (id,org_id,code,name,kind,role) VALUES (?1,?2,?3,?4,?5,?6)",
                        params![id, a.ctx.org, code, name, kind, if money { "money" } else { "" }],
                    )?;
                }
                if money {
                    a.tx.execute(
                        "INSERT INTO bank_accounts VALUES (?1,?2,?3,?4) ON CONFLICT (account_id) DO UPDATE SET
                           bank_name=excluded.bank_name,number_last4=excluded.number_last4,updated_ms=excluded.updated_ms",
                        params![id, name, last4, a.now],
                    )?;
                }
                Ok(())
            })
        })
    }

    /// Hides an account of the owner that has no balance.
    pub fn hide_account(&mut self, id: &str) -> Result<()> {
        let a = self
            .accounts()?
            .into_iter()
            .find(|a| a.id == id)
            .ok_or(Error::NotFound("account"))?;
        if a.built_in {
            return Err(Error::ProtectedAccount(a.name));
        }
        if a.balance_paise != 0 {
            return Err(Error::AccountInUse(a.name));
        }
        self.action(|a| {
            a.changed("accounts", "account.hidden", id, || {
                a.tx.execute("UPDATE accounts SET archived=1 WHERE id=?1", [id])?;
                Ok(())
            })
        })
    }

    pub fn save_voucher(&mut self, v: &VoucherInput) -> Result<()> {
        let date = v.date.unwrap_or(self.today());
        if date > self.today() {
            return Err(Error::Invalid("date"));
        }
        let accounts = self.accounts()?;
        let mut lines: Vec<(String, Paise)> = vec![];
        for l in &v.lines {
            let a = accounts
                .iter()
                .find(|a| a.id == l.account_id)
                .ok_or(Error::Required("account"))?;
            if a.protected {
                return Err(Error::ProtectedAccount(a.name.clone()));
            }
            if v.kind == VoucherKind::Contra && !a.money {
                return Err(Error::Invalid("account"));
            }
            if l.amount_paise == 0 || l.amount_paise.abs() > MAX_PAISE {
                return Err(Error::Invalid("amount"));
            }
            lines.push((a.code.clone(), l.amount_paise));
        }
        if lines.is_empty() {
            return Err(Error::Required("amount"));
        }
        let sum: Paise = lines.iter().map(|l| l.1).sum();
        match v.kind {
            VoucherKind::Opening if sum != 0 => {
                lines.push((Account::OpeningEquity.code().into(), -sum));
            }
            _ if sum != 0 => return Err(Error::NotBalanced(sum.abs())),
            _ => {}
        }
        if v.kind == VoucherKind::Journal && clean(&v.notes).is_empty() {
            return Err(Error::Required("notes"));
        }
        self.action(|a| a.voucher(&v.id, v.kind.as_str(), date, &lines, &v.notes))
    }

    /// Takes a voucher back with a second, opposite entry of today.
    pub fn cancel_voucher(&mut self, id: &str, reason: &str) -> Result<()> {
        let reason = clean(reason);
        if reason.is_empty() {
            return Err(Error::Required("reason"));
        }
        self.action(|a| {
            let kind: String =
                a.tx.query_row("SELECT kind FROM journal_vouchers WHERE id=?1", [id], |r| {
                    r.get(0)
                })
                .optional()?
                .ok_or(Error::NotFound("voucher"))?;
            if !["journal", "contra", "opening"].contains(&kind.as_str()) {
                return Err(Error::Invalid("voucher"));
            }
            let entry: String = a.tx.query_row(
                "SELECT id FROM journal_entries WHERE source_type='journal' AND source_id=?1",
                [id],
                |r| r.get(0),
            )?;
            a.check_not_matched(id)?;
            let n = a.tx.execute(
                "UPDATE journal_voucher_status SET cancelled_ms=?2,cancel_reason=?3
                 WHERE voucher_id=?1 AND cancelled_ms IS NULL",
                params![id, a.now, reason],
            )?;
            if n == 0 {
                return Err(Error::NotFound("voucher"));
            }
            a.reverse(&entry, "journal_cancel", id)?;
            a.record_voucher("voucher.cancelled", id, "journal_cancel", &reason)
        })
    }

    /// Newest first. `after` is the id of the last row of the previous page.
    pub fn vouchers(&self, after: Option<&str>, limit: u32) -> Result<Vec<VoucherRow>> {
        let c = self.context()?;
        let mut st = self.conn.prepare_cached(
            "SELECT v.id,v.kind,CASE v.series WHEN '' THEN '' ELSE v.series||'-' END||v.number,v.voucher_date,v.notes,s.cancelled_ms IS NOT NULL,s.cancel_reason
             FROM journal_vouchers v JOIN journal_voucher_status s ON s.voucher_id=v.id
             WHERE v.org_id=?1 AND v.id<coalesce(?2,'~') ORDER BY v.id DESC LIMIT ?3",
        )?;
        let rows = st.query_map(params![c.org, after, limit], |r| {
            Ok(VoucherRow {
                id: r.get(0)?,
                kind: r.get(1)?,
                number: r.get(2)?,
                date: crate::documents::date_col(r, 3)?,
                notes: r.get(4)?,
                cancelled: r.get(5)?,
                cancel_reason: r.get(6)?,
                lines: vec![],
            })
        })?;
        let mut rows: Vec<VoucherRow> = rows.collect::<rusqlite::Result<_>>()?;
        let mut st = self.conn.prepare_cached(
            "SELECT a.code,a.name,a.is_system,l.debit_paise-l.credit_paise FROM journal_entries e
             JOIN journal_lines l ON l.entry_id=e.id JOIN accounts a ON a.id=l.account_id
             WHERE e.source_id=?1 AND e.source_type IN ('journal','shift','year_close') AND e.reverses_id IS NULL
             ORDER BY e.id,l.line_no",
        )?;
        for v in &mut rows {
            let lines = st.query_map([&v.id], |r| {
                Ok(VoucherEntry {
                    code: r.get(0)?,
                    name: r.get(1)?,
                    built_in: r.get(2)?,
                    amount_paise: r.get(3)?,
                })
            })?;
            v.lines = lines.collect::<rusqlite::Result<_>>()?;
        }
        Ok(rows)
    }
}

impl Action<'_> {
    /// Writes and posts a voucher. Lines are account codes with debit (+) or credit (-).
    pub(crate) fn voucher(
        &self,
        id: &str,
        kind: &str,
        date: Date,
        lines: &[(String, Paise)],
        notes: &str,
    ) -> Result<()> {
        let known: Option<i64> = self
            .tx
            .query_row("SELECT 1 FROM journal_vouchers WHERE id=?1", [id], |r| {
                r.get(0)
            })
            .optional()?;
        if known.is_some() {
            return Ok(());
        }
        let source = match kind {
            "shift" | "year_close" => kind,
            _ => "journal",
        };
        self.tx.execute(
            "INSERT INTO journal_vouchers (id,org_id,kind,number,voucher_date,notes,user_id,device_id,created_ms,series)
             VALUES (?1,?2,?3,(SELECT coalesce(max(number),0)+1 FROM journal_vouchers
                               WHERE org_id=?2 AND kind=?3 AND device_id=?7),
               ?4,?5,?6,?7,?8,?9)",
            params![
                id,
                self.ctx.org,
                kind,
                date.to_string(),
                clean_lines(notes),
                self.ctx.user,
                self.ctx.device,
                self.now,
                if self.ctx.linked { self.ctx.series.as_str() } else { "" }
            ],
        )?;
        self.tx.execute(
            "INSERT INTO journal_voucher_status (voucher_id) VALUES (?1)",
            [id],
        )?;
        let source = Source {
            kind: source,
            id,
            party: None,
            reverses: None,
        };
        self.post_on(&by_hand(lines)?, source, date)?;
        self.record_voucher("voucher.created", id, source.kind, "")
    }

    pub(crate) fn record_voucher(
        &self,
        event: &str,
        id: &str,
        source: &str,
        reason: &str,
    ) -> Result<()> {
        let after = json!({
            "journal_vouchers": rows_json(&self.tx, "journal_vouchers", "id", id)?,
            "journal_voucher_status": rows_json(&self.tx, "journal_voucher_status", "voucher_id", id)?,
            "journal": self.journal_json(source, id)?,
        });
        self.record(
            event,
            id,
            Change {
                after,
                reason,
                ..Default::default()
            },
        )
    }
}
