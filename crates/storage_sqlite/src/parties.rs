use crate::catalog::search_sql;
use crate::db::{Action, Change, rows_json};
use crate::setup::{clean, clean_lines, clean_phone, clean_pin, gstin_and_state};
use crate::{Error, Result, Store};
use bos_compliance_in::Treatment;
use bos_documents::Side;
use bos_domain::{MAX_PAISE, Paise, search::search_key};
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
    /// normal, sez or export. Empty means normal.
    pub gst_treatment: String,
    /// Days this customer has to pay. None uses the setting of the business.
    pub credit_days: Option<i64>,
    /// One party can be both. When neither is set it is a customer.
    pub is_customer: bool,
    pub is_supplier: bool,
    pub pan: String,
    /// Most this customer may owe. None: no limit.
    pub credit_limit_paise: Option<Paise>,
    pub price_list_id: Option<String>,
    /// Drug licence or another licence number, printed on bills.
    pub licence_no: String,
    /// Town and PIN code, for e-invoice and e-way bill.
    pub city: String,
    pub pin: String,
}

#[derive(Debug, Clone)]
pub struct PartyRow {
    pub party: PartyInput,
    /// Money this customer still has to pay, from the ledger.
    pub due_paise: Paise,
    /// Advances and open credit notes.
    pub advance_paise: Paise,
    /// Money this business owes the party as a supplier.
    pub payable_paise: Paise,
    /// Paid ahead to the supplier, and open returns.
    pub paid_ahead_paise: Paise,
}

const PARTY_COLUMNS: &str = "p.id,p.name,p.name_alt,p.phone,p.gstin,p.state_code,p.address,p.gst_treatment,
    p.credit_days,p.is_customer,p.is_supplier,p.pan,p.credit_limit_paise,p.price_list_id,p.licence_no,p.city,p.pin,
    (SELECT coalesce(sum(l.debit_paise-l.credit_paise),0) FROM journal_lines l
     WHERE l.party_id=p.id AND l.account_id=(SELECT id FROM accounts WHERE org_id=?1 AND code='1100')),
    (SELECT coalesce(sum(l.credit_paise-l.debit_paise),0) FROM journal_lines l
     WHERE l.party_id=p.id AND l.account_id=(SELECT id FROM accounts WHERE org_id=?1 AND code='2000')),
    (SELECT coalesce(sum(l.credit_paise-l.debit_paise),0) FROM journal_lines l
     WHERE l.party_id=p.id AND l.account_id=(SELECT id FROM accounts WHERE org_id=?1 AND code='2010')),
    (SELECT coalesce(sum(l.debit_paise-l.credit_paise),0) FROM journal_lines l
     WHERE l.party_id=p.id AND l.account_id=(SELECT id FROM accounts WHERE org_id=?1 AND code='1300'))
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
            gst_treatment: r.get(7)?,
            credit_days: r.get(8)?,
            is_customer: r.get(9)?,
            is_supplier: r.get(10)?,
            pan: r.get(11)?,
            credit_limit_paise: r.get(12)?,
            price_list_id: r.get(13)?,
            licence_no: r.get(14)?,
            city: r.get(15)?,
            pin: r.get(16)?,
        },
        due_paise: r.get(17)?,
        advance_paise: r.get(18)?,
        payable_paise: r.get(19)?,
        paid_ahead_paise: r.get(20)?,
    })
}

impl Store {
    pub fn save_party(&mut self, p: &PartyInput) -> Result<()> {
        self.action(|a| a.put_party(p))
    }

    pub fn party(&self, id: &str) -> Result<PartyRow> {
        let c = self.context()?;
        self.conn
            .prepare_cached(&format!(
                "SELECT {PARTY_COLUMNS} WHERE p.org_id=?1 AND p.id=?2"
            ))?
            .query_row([&c.org, id], party_row)
            .optional()?
            .ok_or(Error::NotFound("party"))
    }

    /// Customers, or suppliers, by name.
    pub fn parties(
        &self,
        side: Side,
        query: &str,
        after: Option<(&str, &str)>,
        limit: u32,
    ) -> Result<Vec<PartyRow>> {
        let c = self.context()?;
        let (name, id) = after.unwrap_or_default();
        let (cond, extra) = search_sql(query, 5);
        let sql = format!(
            "SELECT {PARTY_COLUMNS} WHERE p.org_id=?1 AND p.archived=0
             AND p.{}=1 AND (p.name COLLATE NOCASE, p.id) > (?2, ?3){cond}
             ORDER BY p.name COLLATE NOCASE, p.id LIMIT ?4",
            match side {
                Side::Customer => "is_customer",
                Side::Supplier => "is_supplier",
            }
        );
        let mut values: Vec<Value> = vec![
            c.org.into(),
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

impl Action<'_> {
    pub(crate) fn put_party(&self, p: &PartyInput) -> Result<()> {
        let name = clean(&p.name);
        if name.is_empty() {
            return Err(Error::Required("name"));
        }
        let alt = clean(&p.name_alt);
        let phone = clean_phone(&p.phone)?;
        let (gstin, state) = gstin_and_state(&p.gstin, p.state_code.as_deref())?;
        let treatment = if p.gst_treatment.is_empty() {
            "normal"
        } else {
            &p.gst_treatment
        };
        if Treatment::parse(treatment).is_none() {
            return Err(Error::Invalid("customer_type"));
        }
        if p.credit_days.is_some_and(|d| !(0..=3650).contains(&d)) {
            return Err(Error::Invalid("due_days"));
        }
        let pan = clean(&p.pan).to_uppercase();
        if !pan.is_empty() && !is_pan(&pan) {
            return Err(Error::Invalid("pan"));
        }
        // The middle of a GSTIN is the PAN of the holder.
        let pan = if pan.is_empty() && gstin.len() == 15 {
            gstin[2..12].to_string()
        } else {
            pan
        };
        if p.credit_limit_paise
            .is_some_and(|l| !(0..=MAX_PAISE).contains(&l))
        {
            return Err(Error::Invalid("credit_limit"));
        }
        let customer = p.is_customer || !p.is_supplier;
        let taken = |column: &str, value: &str| -> Result<Option<String>> {
            let sql = format!(
                "SELECT name FROM parties WHERE org_id=?1 AND {column}=?2 AND archived=0 AND id<>?3"
            );
            Ok(self
                .tx
                .query_row(&sql, [&self.ctx.org, value, &p.id], |r| r.get(0))
                .optional()?)
        };
        if !phone.is_empty()
            && let Some(other) = taken("phone", &phone)?
        {
            return Err(Error::PhoneExists(other));
        }
        let before = rows_json(&self.tx, "parties", "id", &p.id)?;
        let is_new = before.as_array().is_none_or(|r| r.is_empty());
        // R1 allowed two customers with one GSTIN. Those can still be edited.
        if !gstin.is_empty()
            && before[0]["gstin"] != gstin.as_str()
            && let Some(other) = taken("gstin", &gstin)?
        {
            return Err(Error::GstinExists(other));
        }
        self.tx.execute(
            "INSERT INTO parties (id,org_id,name,name_alt,phone,gstin,state_code,address,search_text,
               search_key,created_ms,updated_ms,gst_treatment,credit_days,is_customer,is_supplier,pan,
               credit_limit_paise,price_list_id,licence_no,city,pin)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21)
             ON CONFLICT (id) DO UPDATE SET name=excluded.name,name_alt=excluded.name_alt,
               phone=excluded.phone,gstin=excluded.gstin,state_code=excluded.state_code,
               address=excluded.address,search_text=excluded.search_text,search_key=excluded.search_key,
               updated_ms=excluded.updated_ms,gst_treatment=excluded.gst_treatment,credit_days=excluded.credit_days,
               is_customer=excluded.is_customer,is_supplier=excluded.is_supplier,pan=excluded.pan,
               credit_limit_paise=excluded.credit_limit_paise,price_list_id=excluded.price_list_id,
               licence_no=excluded.licence_no,city=excluded.city,pin=excluded.pin",
            params![p.id, self.ctx.org, name, alt, phone, gstin, state, clean_lines(&p.address),
                    format!("{name} {alt} {phone} {gstin}").to_lowercase(),
                    search_key(&format!("{name} {alt}")), self.now, treatment, p.credit_days, customer, p.is_supplier, pan,
                    p.credit_limit_paise, p.price_list_id, clean(&p.licence_no),
                    clean(&p.city), clean_pin(&p.pin)?],
        )?;
        let after = json!({ "parties": rows_json(&self.tx, "parties", "id", &p.id)? });
        let kind = if is_new {
            "party.created"
        } else {
            "party.updated"
        };
        self.record(
            kind,
            &p.id,
            Change {
                before: (!is_new).then_some(before),
                after,
                reason: "",
            },
        )
    }
}

/// Five letters, four digits, one letter.
fn is_pan(s: &str) -> bool {
    s.len() == 10
        && s.bytes().enumerate().all(|(i, b)| match i {
            5..=8 => b.is_ascii_digit(),
            _ => b.is_ascii_uppercase(),
        })
}
