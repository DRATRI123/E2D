//! Bank statements: import, matching with the books, and cheques.
use crate::db::{Action, Change, rows_json};
use crate::journal::Source;
use crate::settings::read;
use crate::setup::clean;
use crate::{Error, Result, Store};
use bos_domain::{Date, MAX_PAISE, Paise, parse_scaled};
use bos_ledger::{Account, transfer_codes};
use bos_reports::read::Table;
use rusqlite::{OptionalExtension, params};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

/// Columns of a bank statement. A bank uses "withdrawal and deposit", or one amount.
pub const STATEMENT_FIELDS: [(&str, &[&str]); 6] = [
    (
        "date",
        &[
            "date",
            "txndate",
            "transactiondate",
            "trandate",
            "valuedate",
            "valuedt",
            "postingdate",
        ],
    ),
    (
        "notes",
        &[
            "description",
            "narration",
            "particulars",
            "details",
            "transactiondetails",
            "remarks",
            "transactionremarks",
        ],
    ),
    (
        "reference",
        &[
            "refno",
            "chqno",
            "chqrefno",
            "refnochequeno",
            "chequeno",
            "reference",
            "utr",
            "transactionid",
        ],
    ),
    (
        "money-out",
        &[
            "withdrawal",
            "withdrawals",
            "withdrawalamt",
            "withdrawalamount",
            "debit",
            "debitamount",
            "dr",
            "paidout",
        ],
    ),
    (
        "money-in",
        &[
            "deposit",
            "deposits",
            "depositamt",
            "depositamount",
            "credit",
            "creditamount",
            "cr",
            "paidin",
        ],
    ),
    ("amount", &["amount", "transactionamount", "amt"]),
];

#[derive(Debug, Clone, Default)]
pub struct StatementResult {
    pub added: u32,
    /// Rows that were imported before.
    pub known: u32,
    /// Row numbers, from 0, that could not be read.
    pub bad_rows: Vec<u32>,
}

#[derive(Debug, Clone)]
pub struct StatementLine {
    pub id: String,
    pub date: Date,
    pub details: String,
    /// Above zero: money came in.
    pub amount_paise: Paise,
    /// Entries of the books that the user confirmed.
    pub matched: Vec<BookEntry>,
    /// The entry that fits best, for the user to confirm.
    pub suggestion: Option<BookEntry>,
}

/// One entry of the books, as it touches a bank account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookEntry {
    pub id: String,
    pub date: Date,
    /// payment, expense, journal, cheque, ...
    pub kind: String,
    pub number: String,
    pub party_name: String,
    pub reference: String,
    pub amount_paise: Paise,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BankState {
    pub book_balance: Paise,
    /// Lines of the statement without an entry in the books.
    pub open_lines: i64,
    pub open_lines_paise: Paise,
    /// Entries of the books that are not on the statement yet.
    pub open_entries: i64,
    pub open_entries_paise: Paise,
}

#[derive(Debug, Clone)]
pub struct ChequeRow {
    pub payment_id: String,
    pub number: String,
    pub party_name: String,
    pub incoming: bool,
    pub amount_paise: Paise,
    pub reference: String,
    pub cheque_date: Date,
    /// waiting, cleared or bounced
    pub state: String,
}

fn plain(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect()
}

/// Finds the title row of a bank file: banks write the name and address above it.
fn find_header(t: &Table) -> (Vec<Option<usize>>, usize) {
    let guess = |titles: &[String]| -> Vec<Option<usize>> {
        let titles: Vec<String> = titles.iter().map(|t| plain(t)).collect();
        STATEMENT_FIELDS
            .iter()
            .map(|(_, names)| {
                titles
                    .iter()
                    .position(|t| names.contains(&t.as_str()))
                    .or_else(|| {
                        // "Withdrawal Amt (INR)" and similar.
                        titles
                            .iter()
                            .position(|t| names.iter().any(|n| n.len() > 4 && t.starts_with(n)))
                    })
            })
            .collect()
    };
    let good = |c: &[Option<usize>]| {
        c[0].is_some() && (c[3].is_some() && c[4].is_some() || c[5].is_some())
    };
    let first = guess(&t.headers);
    if good(&first) {
        return (first, 0);
    }
    for (i, r) in t.rows.iter().take(40).enumerate() {
        let c = guess(r);
        if good(&c) {
            return (c, i + 1);
        }
    }
    (first, 0)
}

/// 31/12/2026, 31-12-26, 31 Dec 2026 or 2026-12-31, also with a time behind it.
fn date_of(s: &str) -> Option<Date> {
    const MONTHS: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let s = s.trim();
    let s = s
        .split_once('T')
        .map_or(s, |p| if p.0.len() == 10 { p.0 } else { s });
    let parts: Vec<&str> = s
        .split(['/', '-', '.', ' ', ','])
        .filter(|p| !p.is_empty())
        .take(3)
        .collect();
    let [a, b, c] = parts[..] else { return None };
    let month = |m: &str| -> Option<u32> {
        let word = m.to_lowercase();
        match m.parse() {
            Ok(n) => Some(n),
            Err(_) => MONTHS
                .iter()
                .position(|x| word.starts_with(x))
                .map(|i| i as u32 + 1),
        }
    };
    let (y, m, d): (u32, u32, u32) = if a.len() == 4 {
        (a.parse().ok()?, month(b)?, c.parse().ok()?)
    } else {
        (c.parse().ok()?, month(b)?, a.parse().ok()?)
    };
    let y = if y < 100 { y + 2000 } else { y };
    format!("{y:04}-{m:02}-{d:02}").parse().ok()
}

/// "1,234.50 Cr", "(500.00)" or "-500".
fn money_of(s: &str) -> Option<Paise> {
    let t = s
        .trim()
        .trim_start_matches('₹')
        .trim_start_matches("INR")
        .trim();
    if t.is_empty() || t == "-" {
        return Some(0);
    }
    let low = t.to_lowercase();
    let out =
        low.ends_with("dr") || low.ends_with("dr.") || t.starts_with('(') || t.starts_with('-');
    let digits: String = t
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let v = parse_scaled(digits.trim_end_matches('.'), 2).ok()?;
    Some(if out { -v } else { v })
}

/// An entry with its effect on one account (?1).
const ENTRY: &str = "SELECT e.id,e.entry_date,e.source_type,coalesce(p.number,''),coalesce(c.name,x.paid_to,v.notes,''),
      coalesce(p.reference,x.notes,''),sum(l.debit_paise-l.credit_paise)
    FROM journal_lines l JOIN journal_entries e ON e.id=l.entry_id
    LEFT JOIN payments p ON p.id=e.source_id LEFT JOIN parties c ON c.id=p.party_id
    LEFT JOIN expenses x ON x.id=e.source_id LEFT JOIN journal_vouchers v ON v.id=e.source_id
    WHERE l.account_id=?1 AND e.source_type<>'year_close'";

/// Entries that are cancelled by another one on the same account never reach the bank.
const NOT_MATCHED: &str = "AND NOT EXISTS (SELECT 1 FROM reconciliations r WHERE r.journal_entry_id=e.id)
    AND e.reverses_id IS NULL AND NOT EXISTS (SELECT 1 FROM journal_entries r WHERE r.reverses_id=e.id)
    AND NOT EXISTS (SELECT 1 FROM payment_status s WHERE s.payment_id=e.source_id AND s.cancelled_ms IS NOT NULL)";

fn entry_row(r: &rusqlite::Row) -> rusqlite::Result<BookEntry> {
    Ok(BookEntry {
        id: r.get(0)?,
        date: crate::documents::date_col(r, 1)?,
        kind: r.get(2)?,
        number: r.get(3)?,
        party_name: r.get(4)?,
        reference: r.get(5)?,
        amount_paise: r.get(6)?,
    })
}

impl Store {
    fn money_account_code(&self, id: &str) -> Result<String> {
        self.accounts()?
            .into_iter()
            .find(|a| a.id == id && a.money)
            .map(|a| a.code)
            .ok_or(Error::NotFound("bank_account"))
    }

    /// Which bank account receives UPI, card or bank payments. Empty uses the built-in one.
    pub fn method_accounts(&self) -> Result<BTreeMap<String, String>> {
        read(&self.conn, &self.context()?.org, "method_accounts")
    }

    pub fn set_method_account(&mut self, method: &str, account: &str) -> Result<()> {
        if !["upi", "bank", "card"].contains(&method) {
            return Err(Error::Invalid("payment_method"));
        }
        if !account.is_empty() {
            self.money_account_code(account)?;
        }
        let mut all = self.method_accounts()?;
        all.insert(method.into(), account.into());
        all.retain(|_, a| !a.is_empty());
        self.action(|a| a.put_setting("method_accounts", &serde_json::to_value(&all)?))
    }

    /// Adds the lines of a bank file. Lines that are there already are skipped, so the same file
    /// or an overlapping one can be imported again. `save` false only counts.
    pub fn import_statement(
        &mut self,
        account: &str,
        table: &Table,
        save: bool,
    ) -> Result<StatementResult> {
        self.money_account_code(account)?;
        let (columns, skip) = find_header(table);
        if columns[0].is_none()
            || (columns[5].is_none() && (columns[3].is_none() || columns[4].is_none()))
        {
            return Err(Error::Required("bank_columns"));
        }
        let mut out = StatementResult::default();
        let mut lines = vec![];
        let mut seen: BTreeMap<String, u32> = BTreeMap::new();
        for (n, row) in table.rows.iter().enumerate().skip(skip) {
            let get = |i: usize| columns[i].and_then(|c| row.get(c)).map_or("", |s| s.trim());
            // Lines of text below the table have no date.
            let Some(date) = date_of(get(0)) else {
                if [3, 4, 5].iter().any(|i| !get(*i).is_empty()) && !get(0).is_empty() {
                    out.bad_rows.push(n as u32);
                }
                continue;
            };
            let amount = if columns[3].is_some() && columns[4].is_some() {
                money_of(get(3))
                    .zip(money_of(get(4)))
                    .map(|(o, i)| i.abs() - o.abs())
            } else {
                money_of(get(5))
            };
            let Some(amount) = amount.filter(|a| *a != 0 && a.abs() <= MAX_PAISE) else {
                out.bad_rows.push(n as u32);
                continue;
            };
            let details = clean(&format!("{} {}", get(1), get(2)));
            let same = format!("{date}|{amount}|{details}");
            let nth = seen.entry(same.clone()).or_default();
            *nth += 1;
            let print = crate::db::hex(&Sha256::digest(format!("{same}|{nth}")));
            lines.push((date, details, amount, print));
        }
        let known: std::collections::HashSet<String> = {
            let mut st = self
                .conn
                .prepare("SELECT fingerprint FROM bank_statement_lines WHERE account_id=?1")?;
            let rows = st.query_map([account], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        lines.retain(|l| !known.contains(&l.3));
        out.added = lines.len() as u32;
        out.known = seen.values().sum::<u32>() - out.added;
        if save && !lines.is_empty() {
            self.action(|a| {
                for (date, details, amount, print) in &lines {
                    a.tx.prepare_cached(
                        "INSERT INTO bank_statement_lines VALUES (?1,?2,?3,?4,?5,?6)",
                    )?
                    .execute(params![
                        crate::db::fixed_id(&["bank_line", account, print]),
                        account,
                        date.to_string(),
                        details,
                        amount,
                        print
                    ])?;
                }
                let after = json!({ "account_id": account, "lines": lines.len() });
                a.record(
                    "bank_statement.imported",
                    account,
                    Change {
                        after,
                        ..Default::default()
                    },
                )
            })?;
        }
        Ok(out)
    }

    /// Newest first. `open` shows only lines that are not matched yet, with a suggestion.
    pub fn statement_lines(
        &self,
        account: &str,
        open: bool,
        limit: u32,
    ) -> Result<Vec<StatementLine>> {
        let mut st = self.conn.prepare_cached(
            "SELECT s.id,s.line_date,s.details,s.amount_paise FROM bank_statement_lines s WHERE s.account_id=?1
               AND (?2=0 OR NOT EXISTS (SELECT 1 FROM reconciliations r WHERE r.statement_line_id=s.id))
             ORDER BY s.line_date DESC,s.rowid DESC LIMIT ?3",
        )?;
        let rows = st.query_map(params![account, open, limit], |r| {
            Ok(StatementLine {
                id: r.get(0)?,
                date: crate::documents::date_col(r, 1)?,
                details: r.get(2)?,
                amount_paise: r.get(3)?,
                matched: vec![],
                suggestion: None,
            })
        })?;
        let mut lines: Vec<StatementLine> = rows.collect::<rusqlite::Result<_>>()?;
        let mut st = self.conn.prepare_cached(&format!(
            "{ENTRY} AND e.id IN (SELECT journal_entry_id FROM reconciliations WHERE statement_line_id=?2) GROUP BY e.id"
        ))?;
        let mut used: Vec<String> = vec![];
        for l in &mut lines {
            let rows = st.query_map([account, &l.id], entry_row)?;
            l.matched = rows.collect::<rusqlite::Result<_>>()?;
            if l.matched.is_empty() {
                let best = self
                    .fitting(account, l, 7)?
                    .into_iter()
                    .find(|e| !used.contains(&e.id));
                used.extend(best.as_ref().map(|e| e.id.clone()));
                l.suggestion = best;
            }
        }
        Ok(lines)
    }

    /// Entries with the same amount near the day of a line, the best first.
    fn fitting(&self, account: &str, l: &StatementLine, days: i64) -> Result<Vec<BookEntry>> {
        let mut st = self.conn.prepare_cached(&format!(
            "{ENTRY} AND e.entry_date BETWEEN ?2 AND ?3 {NOT_MATCHED} GROUP BY e.id
             HAVING sum(l.debit_paise-l.credit_paise)=?4"
        ))?;
        let rows = st.query_map(
            params![
                account,
                l.date.add_days(-days).to_string(),
                l.date.add_days(days).to_string(),
                l.amount_paise
            ],
            entry_row,
        )?;
        let mut all: Vec<BookEntry> = rows.collect::<rusqlite::Result<_>>()?;
        let text = plain(&l.details);
        all.sort_by_key(|e| {
            let reference = plain(&e.reference);
            let named = reference.len() >= 4 && text.contains(&reference);
            (!named, (e.date.days() - l.date.days()).abs(), e.id.clone())
        });
        Ok(all)
    }

    /// Entries of the books that are not on the statement yet, newest first, for choosing by hand.
    pub fn open_entries(&self, account: &str, limit: u32) -> Result<Vec<BookEntry>> {
        let mut st = self.conn.prepare_cached(&format!(
            "{ENTRY} {NOT_MATCHED} GROUP BY e.id HAVING sum(l.debit_paise-l.credit_paise)<>0
             ORDER BY e.entry_date DESC,e.id DESC LIMIT ?2"
        ))?;
        let rows = st.query_map(params![account, limit], entry_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn bank_state(&self, account: &str) -> Result<BankState> {
        let book_balance = self
            .conn
            .query_row(
                "SELECT balance_paise FROM account_balances WHERE account_id=?1",
                [account],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(0);
        let (open_lines, open_lines_paise) = self.conn.query_row(
            "SELECT count(*),coalesce(sum(amount_paise),0) FROM bank_statement_lines s WHERE s.account_id=?1
               AND NOT EXISTS (SELECT 1 FROM reconciliations r WHERE r.statement_line_id=s.id)",
            [account],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let open = self.open_entries(account, u32::MAX)?;
        Ok(BankState {
            book_balance,
            open_lines,
            open_lines_paise,
            open_entries: open.len() as i64,
            open_entries_paise: open.iter().map(|e| e.amount_paise).sum(),
        })
    }

    /// The user confirms that these entries are this line. Their amounts must add up to it.
    pub fn match_line(&mut self, line: &str, entries: &[String]) -> Result<()> {
        self.action(|a| a.match_line(line, entries))
    }

    pub fn unmatch_line(&mut self, line: &str) -> Result<()> {
        self.action(|a| {
            let before = rows_json(&a.tx, "reconciliations", "statement_line_id", line)?;
            let n = a.tx.execute(
                "DELETE FROM reconciliations WHERE statement_line_id=?1",
                [line],
            )?;
            if n == 0 {
                return Err(Error::NotFound("bank_line"));
            }
            a.record(
                "bank_line.released",
                line,
                Change {
                    before: Some(before),
                    ..Default::default()
                },
            )
        })
    }

    /// Books a line that is missing in the books, such as bank charges or interest, and matches it.
    pub fn book_line(&mut self, line: &str, other_account: &str, notes: &str) -> Result<()> {
        let (account, date, amount, details): (String, String, Paise, String) = self
            .conn
            .query_row(
                "SELECT account_id,line_date,amount_paise,details FROM bank_statement_lines WHERE id=?1",
                [line],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?
            .ok_or(Error::NotFound("bank_line"))?;
        let all = self.accounts()?;
        let code = |id: &str| {
            all.iter()
                .find(|a| a.id == id)
                .ok_or(Error::Required("account"))
        };
        let (bank, other) = (code(&account)?.clone(), code(other_account)?.clone());
        if other.protected || other.id == bank.id {
            return Err(Error::ProtectedAccount(other.name));
        }
        let date: Date = date.parse()?;
        if date > self.today() {
            return Err(Error::Invalid("date"));
        }
        let notes = if clean(notes).is_empty() {
            details
        } else {
            clean(notes)
        };
        let kind = if other.money { "contra" } else { "journal" };
        let id = self.new_id();
        self.action(|a| {
            a.voucher(
                &id,
                kind,
                date,
                &[(bank.code, amount), (other.code, -amount)],
                &notes,
            )?;
            let entry: String = a.tx.query_row(
                "SELECT id FROM journal_entries WHERE source_type='journal' AND source_id=?1",
                [&id],
                |r| r.get(0),
            )?;
            a.match_line(line, &[entry])
        })
    }

    /// Cheques with their state, by the date written on them. `waiting` leaves out the finished ones.
    pub fn cheques(&self, waiting: bool, limit: u32) -> Result<Vec<ChequeRow>> {
        let c = self.context()?;
        let mut st = self.conn.prepare_cached(
            "SELECT p.id,p.number,coalesce(c.name,''),p.direction='in',p.amount_paise,p.reference,q.cheque_date,q.state
             FROM cheques q JOIN payments p ON p.id=q.payment_id LEFT JOIN parties c ON c.id=p.party_id
             WHERE p.org_id=?1 AND (?2=0 OR q.state='waiting') ORDER BY q.state<>'waiting',q.cheque_date,p.id LIMIT ?3",
        )?;
        let rows = st.query_map(params![c.org, waiting, limit], |r| {
            Ok(ChequeRow {
                payment_id: r.get(0)?,
                number: r.get(1)?,
                party_name: r.get(2)?,
                incoming: r.get(3)?,
                amount_paise: r.get(4)?,
                reference: r.get(5)?,
                cheque_date: crate::documents::date_col(r, 6)?,
                state: r.get(7)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The bank paid the cheque. A cheque that bounced is taken back with `cancel_payment`.
    pub fn clear_cheque(
        &mut self,
        payment: &str,
        bank_account: Option<&str>,
        date: Option<Date>,
    ) -> Result<()> {
        let today = self.today();
        let date = date.unwrap_or(today);
        let bank = match bank_account {
            Some(id) if !id.is_empty() => self.money_account_code(id)?,
            _ => match self.method_accounts()?.get("bank") {
                Some(id) => self.money_account_code(id)?,
                None => Account::Bank.code().into(),
            },
        };
        if [Account::Cash, Account::Cheques]
            .iter()
            .any(|a| a.code() == bank)
        {
            return Err(Error::Invalid("bank_account"));
        }
        self.action(|a| {
            let (written, incoming, amount): (String, bool, Paise) = a
                .tx
                .query_row(
                    "SELECT q.cheque_date,p.direction='in',p.amount_paise FROM cheques q JOIN payments p ON p.id=q.payment_id
                     WHERE q.payment_id=?1 AND q.state='waiting'",
                    [payment],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?
                .ok_or(Error::NotFound("cheque"))?;
            // A bank does not pay before the date on the cheque.
            if date > today || date < written.parse::<Date>()? {
                return Err(Error::Invalid("date"));
            }
            let hand = Account::Cheques.code();
            let (debit, credit) = if incoming { (bank.as_str(), hand) } else { (hand, bank.as_str()) };
            let source = Source {
                kind: "cheque",
                id: payment,
                party: None,
                reverses: None,
            };
            a.post_on(&transfer_codes(debit, credit, amount)?, source, date)?;
            a.tx.execute(
                "UPDATE cheques SET state='cleared',updated_ms=?2 WHERE payment_id=?1",
                params![payment, a.now],
            )?;
            let after = json!({
                "cheques": rows_json(&a.tx, "cheques", "payment_id", payment)?,
                "journal": a.journal_json("cheque", payment)?,
            });
            a.record("cheque.cleared", payment, Change { after, ..Default::default() })
        })
    }
}

impl Action<'_> {
    /// Money that was found on a bank statement must be released there before it can be cancelled.
    pub(crate) fn check_not_matched(&self, source: &str) -> Result<()> {
        let on: Option<String> = self
            .tx
            .query_row(
                "SELECT s.line_date FROM reconciliations r JOIN journal_entries e ON e.id=r.journal_entry_id
                 JOIN bank_statement_lines s ON s.id=r.statement_line_id WHERE e.source_id=?1 LIMIT 1",
                [source],
                |r| r.get(0),
            )
            .optional()?;
        match on {
            Some(d) => Err(Error::OnStatement(d.parse()?)),
            None => Ok(()),
        }
    }

    fn match_line(&self, line: &str, entries: &[String]) -> Result<()> {
        let (account, amount): (String, Paise) = self
            .tx
            .query_row(
                "SELECT account_id,amount_paise FROM bank_statement_lines s WHERE id=?1
                 AND NOT EXISTS (SELECT 1 FROM reconciliations r WHERE r.statement_line_id=s.id)",
                [line],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or(Error::NotFound("bank_line"))?;
        let mut sum = 0;
        for e in entries {
            let part: Option<Paise> = self
                .tx
                .query_row(
                    "SELECT sum(l.debit_paise-l.credit_paise) FROM journal_lines l WHERE l.entry_id=?1 AND l.account_id=?2
                     AND NOT EXISTS (SELECT 1 FROM reconciliations r JOIN bank_statement_lines s ON s.id=r.statement_line_id
                       WHERE r.journal_entry_id=l.entry_id AND s.account_id=l.account_id)",
                    [e, &account],
                    |r| r.get(0),
                )?;
            sum += part.ok_or(Error::NotFound("entry"))?;
            self.tx.execute(
                "INSERT INTO reconciliations VALUES (?1,?2,?3,?4)",
                params![line, e, self.ctx.user, self.now],
            )?;
        }
        if sum != amount {
            return Err(Error::NotBalanced((sum - amount).abs()));
        }
        let after = rows_json(&self.tx, "reconciliations", "statement_line_id", line)?;
        self.record(
            "bank_line.matched",
            line,
            Change {
                after,
                ..Default::default()
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_amounts_as_banks_write_them() {
        for d in [
            "31/12/2026",
            "31-12-26",
            "31 Dec 2026",
            "2026-12-31",
            "31-DEC-2026 10:15:00",
            "2026-12-31T00:00:00",
        ] {
            assert_eq!(date_of(d).unwrap().to_string(), "2026-12-31", "{d}");
        }
        assert_eq!(date_of("Opening balance"), None);
        assert_eq!(money_of("1,23,456.50"), Some(12_345_650));
        assert_eq!(money_of("500.00 Dr"), Some(-50_000));
        assert_eq!(money_of("₹ 500"), Some(50_000));
        assert_eq!(money_of(""), Some(0));
    }
}
