use crate::catalog::search_sql;
use crate::db::{Change, rows_json};
use crate::setup::{clean, clean_lines, clean_phone, gstin_and_state};
use crate::{Error, Result, Store};
use bos_domain::{Paise, search::search_key};
use bos_ledger::Account;
use rusqlite::{OptionalExtension, Row, params, types::Value};
use serde_json::json;

#[derive(Debug, Clone, Default)]
pub struct PartyInput {
    pub id: String,
    pub name: String,
    pub name_alt: String,
    pub phone: String,
    pub gstin: String,
    pub state_code: Option<String>,
    pub address: String,
}

#[derive(Debug, Clone)]
pub struct PartyRow {
    pub party: PartyInput,
    /// Money this customer still has to pay, from the ledger.
    pub due_paise: Paise,
}

const PARTY_COLUMNS: &str = "p.id,p.name,p.name_alt,p.phone,p.gstin,p.state_code,p.address,
    (SELECT coalesce(sum(l.debit_paise-l.credit_paise),0) FROM journal_lines l
     WHERE l.party_id=p.id AND l.account_id=(SELECT id FROM accounts WHERE org_id=?1 AND code=?2))
    FROM parties p";

fn party_row(r: &Row) -> rusqlite::Result<PartyRow> {
    Ok(PartyRow {
        party: PartyInput {
            id: r.get(0)?,
            name: r.get(1)?,
            name_alt: r.get(2)?,
            phone: r.get(3)?,
            gstin: r.get(4)?,
            state_code: r.get(5)?,
            address: r.get(6)?,
        },
        due_paise: r.get(7)?,
    })
}

impl Store {
    pub fn save_party(&mut self, p: &PartyInput) -> Result<()> {
        let name = clean(&p.name);
        if name.is_empty() {
            return Err(Error::Required("name"));
        }
        let alt = clean(&p.name_alt);
        let phone = clean_phone(&p.phone)?;
        let (gstin, state) = gstin_and_state(&p.gstin, p.state_code.as_deref())?;
        self.action(|a| {
            if !phone.is_empty()
                && let Some(other) = a.tx.query_row(
                    "SELECT name FROM parties WHERE org_id=?1 AND phone=?2 AND archived=0 AND id<>?3",
                    [&a.ctx.org, &phone, &p.id], |r| r.get(0)).optional()?
            {
                return Err(Error::PhoneExists(other));
            }
            let before = rows_json(&a.tx, "parties", "id", &p.id)?;
            let is_new = before.as_array().is_none_or(|r| r.is_empty());
            a.tx.execute(
                "INSERT INTO parties (id,org_id,name,name_alt,phone,gstin,state_code,address,search_text,
                   search_key,created_ms,updated_ms) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?11)
                 ON CONFLICT (id) DO UPDATE SET name=excluded.name,name_alt=excluded.name_alt,
                   phone=excluded.phone,gstin=excluded.gstin,state_code=excluded.state_code,
                   address=excluded.address,search_text=excluded.search_text,
                   search_key=excluded.search_key,updated_ms=excluded.updated_ms",
                params![p.id, a.ctx.org, name, alt, phone, gstin, state, clean_lines(&p.address),
                        format!("{name} {alt} {phone} {gstin}").to_lowercase(),
                        search_key(&format!("{name} {alt}")), a.now],
            )?;
            let after = json!({ "parties": rows_json(&a.tx, "parties", "id", &p.id)? });
            let kind = if is_new { "party.created" } else { "party.updated" };
            a.record(kind, &p.id, Change { before: (!is_new).then_some(before), after, reason: "" })
        })
    }

    pub fn party(&self, id: &str) -> Result<PartyRow> {
        let c = self.context()?;
        self.conn
            .prepare_cached(&format!(
                "SELECT {PARTY_COLUMNS} WHERE p.org_id=?1 AND p.id=?3"
            ))?
            .query_row([&c.org, Account::Receivable.code(), id], party_row)
            .optional()?
            .ok_or(Error::NotFound("party"))
    }

    pub fn parties(
        &self,
        query: &str,
        after: Option<(&str, &str)>,
        limit: u32,
    ) -> Result<Vec<PartyRow>> {
        let c = self.context()?;
        let (name, id) = after.unwrap_or_default();
        let (cond, extra) = search_sql(query, 6);
        let sql = format!(
            "SELECT {PARTY_COLUMNS} WHERE p.org_id=?1 AND p.archived=0
             AND (p.name COLLATE NOCASE, p.id) > (?3, ?4){cond}
             ORDER BY p.name COLLATE NOCASE, p.id LIMIT ?5"
        );
        let mut values: Vec<Value> = vec![
            c.org.into(),
            Account::Receivable.code().to_string().into(),
            name.to_string().into(),
            id.to_string().into(),
            (limit as i64).into(),
        ];
        values.extend(extra);
        let mut st = self.conn.prepare_cached(&sql)?;
        let rows = st.query_map(rusqlite::params_from_iter(values), party_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}
