use crate::db::{Action, Change, Context, rows_json};
use crate::{Error, Result, Store};
use bos_compliance_in::{Registration, TAX_DATA, check_gstin, state};
use bos_ledger::CHART;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::json;

#[derive(Debug, Clone, Default)]
pub struct BusinessInput {
    pub name: String,
    pub name_alt: String,
    pub business_type: String,
    pub address: String,
    pub phone: String,
    /// regular, composition or unregistered
    pub registration: String,
    pub gstin: String,
    pub state_code: Option<String>,
}

pub type Business = BusinessInput;

#[derive(Debug, Clone)]
pub struct TaxCategoryRow {
    pub code: String,
    pub name_en: String,
    pub name_hi: String,
}

pub(crate) fn clean(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Address text keeps its line breaks.
pub(crate) fn clean_lines(s: &str) -> String {
    s.lines()
        .map(clean)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Checks GSTIN and state together: the GSTIN decides the state when it is given.
pub(crate) fn gstin_and_state(
    gstin: &str,
    state_code: Option<&str>,
) -> Result<(String, Option<String>)> {
    if !gstin.trim().is_empty() {
        let g = check_gstin(gstin)?;
        let s = g[..2].to_string();
        return Ok((g, Some(s)));
    }
    match state_code.filter(|s| !s.is_empty()) {
        None => Ok((String::new(), None)),
        Some(s) => state(s)
            .map(|s| (String::new(), Some(s.0.clone())))
            .ok_or(Error::Invalid("state")),
    }
}

/// Keeps + and digits, drops the Indian country code. Empty stays empty.
pub(crate) fn clean_phone(s: &str) -> Result<String> {
    let mut digits: String = s.chars().filter(|c| !" -().+".contains(*c)).collect();
    if digits.is_empty() {
        return Ok(digits);
    }
    if s.trim().starts_with('+') && !digits.starts_with("91") {
        digits.insert(0, '+');
    } else if digits.len() == 12 && digits.starts_with("91") {
        digits.drain(..2);
    } else if digits.len() == 11 && digits.starts_with('0') {
        digits.remove(0);
    }
    let n = digits.trim_start_matches('+');
    let ok = n.bytes().all(|b| b.is_ascii_digit()) && (7..=15).contains(&n.len());
    if ok {
        Ok(digits)
    } else {
        Err(Error::Invalid("phone"))
    }
}

pub(crate) fn load_context(conn: &Connection) -> Result<Option<Context>> {
    Ok(conn
        .query_row(
            "SELECT o.id, b.id, b.gst_registration_id, w.id, d.id, d.series, u.id, o.tz_offset_min
             FROM organizations o
             JOIN local_settings s ON s.key = 'device_id'
             JOIN devices d ON d.id = s.value AND d.org_id = o.id
             JOIN branches b ON b.id = d.branch_id
             JOIN warehouses w ON w.branch_id = b.id
             JOIN users u ON u.org_id = o.id
             ORDER BY u.id LIMIT 1",
            [],
            |r| {
                Ok(Context {
                    org: r.get(0)?,
                    branch: r.get(1)?,
                    registration: r.get(2)?,
                    warehouse: r.get(3)?,
                    device: r.get(4)?,
                    series: r.get(5)?,
                    user: r.get(6)?,
                    tz_offset_min: r.get(7)?,
                })
            },
        )
        .optional()?)
}

struct Checked {
    registration: Registration,
    gstin: String,
    state: Option<String>,
    phone: String,
}

fn check(b: &BusinessInput) -> Result<Checked> {
    if b.name.trim().is_empty() {
        return Err(Error::Required("business_name"));
    }
    let registration =
        Registration::parse(&b.registration).ok_or(Error::Invalid("registration"))?;
    let (gstin, state) = gstin_and_state(&b.gstin, b.state_code.as_deref())?;
    if registration == Registration::Regular && state.is_none() {
        return Err(Error::Required("state"));
    }
    if registration == Registration::Unregistered && !gstin.is_empty() {
        return Err(Error::Invalid("registration"));
    }
    Ok(Checked {
        registration,
        gstin,
        state,
        phone: clean_phone(&b.phone)?,
    })
}

impl Store {
    pub fn setup_business(&mut self, b: &BusinessInput) -> Result<()> {
        if self.ctx.is_some() {
            return Err(Error::AlreadySetUp);
        }
        let c = check(b)?;
        // The records refer to each other, so their ids are made first.
        let ctx = Context {
            org: self.new_id(),
            branch: self.new_id(),
            registration: self.new_id(),
            warehouse: self.new_id(),
            device: self.new_id(),
            series: "A1".into(),
            user: self.new_id(),
            tz_offset_min: 330,
        };
        self.ctx = Some(ctx.clone());
        let done = self.action(|a| {
            let t = &a.tx;
            t.execute(
                "INSERT INTO organizations (id,name,name_alt,business_type,address,phone,created_ms,updated_ms)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?7)",
                params![ctx.org, clean(&b.name), clean(&b.name_alt), b.business_type,
                        clean_lines(&b.address), c.phone, a.now],
            )?;
            t.execute(
                "INSERT INTO gst_registrations VALUES (?1,?2,?3,?4,?5,?6)",
                params![ctx.registration, ctx.org, c.registration.as_str(), c.gstin, c.state, a.now],
            )?;
            t.execute(
                "INSERT INTO branches VALUES (?1,?2,?3,'Main')",
                params![ctx.branch, ctx.org, ctx.registration],
            )?;
            t.execute(
                "INSERT INTO warehouses VALUES (?1,?2,?3,'Main')",
                params![ctx.warehouse, ctx.org, ctx.branch],
            )?;
            t.execute(
                "INSERT INTO devices VALUES (?1,?2,?3,'Phone 1',?4)",
                params![ctx.device, ctx.org, ctx.branch, ctx.series],
            )?;
            t.execute(
                "INSERT INTO users VALUES (?1,?2,'Owner','owner')",
                params![ctx.user, ctx.org],
            )?;
            for (_, code, name, kind) in CHART {
                t.execute(
                    "INSERT INTO accounts VALUES (?1,?2,?3,?4,?5,1)",
                    params![a.id(), ctx.org, code, name, kind.as_str()],
                )?;
            }
            t.execute("INSERT INTO local_settings VALUES ('device_id', ?1)", [&ctx.device])?;
            a.record("business.created", &ctx.org, Change { after: business_json(a)?, ..Default::default() })
        });
        if done.is_err() {
            self.ctx = None;
        }
        done
    }

    /// Changes apply to new bills only. Old bills keep the details they were made with.
    pub fn update_business(&mut self, b: &BusinessInput) -> Result<()> {
        let c = check(b)?;
        self.action(|a| {
            let before = business_json(a)?;
            a.tx.execute(
                "UPDATE organizations SET name=?2,name_alt=?3,business_type=?4,address=?5,phone=?6,updated_ms=?7
                 WHERE id=?1",
                params![a.ctx.org, clean(&b.name), clean(&b.name_alt), b.business_type,
                        clean_lines(&b.address), c.phone, a.now],
            )?;
            a.tx.execute(
                "UPDATE gst_registrations SET registration_type=?2,gstin=?3,state_code=?4,updated_ms=?5 WHERE id=?1",
                params![a.ctx.registration, c.registration.as_str(), c.gstin, c.state, a.now],
            )?;
            a.record("business.updated", &a.ctx.org,
                Change { before: Some(before), after: business_json(a)?, reason: "" })
        })
    }

    pub fn business(&self) -> Result<Option<Business>> {
        match &self.ctx {
            Some(c) => business(&self.conn, c).map(Some),
            None => Ok(None),
        }
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT value FROM local_settings WHERE key = ?1",
                [ui_key(key)],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        put_setting(&self.conn, &ui_key(key), value)
    }

    pub fn tax_categories(&self) -> Result<Vec<TaxCategoryRow>> {
        let mut st = self.conn.prepare_cached(
            "SELECT DISTINCT c.code, c.name_en, c.name_hi FROM tax_categories c
             JOIN tax_rules r ON r.category_code = c.code
             WHERE r.effective_from <= ?1 AND (r.effective_to IS NULL OR r.effective_to >= ?1)
             ORDER BY c.sort",
        )?;
        let rows = st.query_map([self.today().to_string()], |r| {
            Ok(TaxCategoryRow {
                code: r.get(0)?,
                name_en: r.get(1)?,
                name_hi: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Copies the bundled tax table into the database when it is newer.
    pub(crate) fn load_tax_data(&mut self) -> Result<()> {
        let version = TAX_DATA.version.to_string();
        let current: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM local_settings WHERE key='tax_data_version'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if current.and_then(|v| v.parse::<i64>().ok()) >= Some(TAX_DATA.version) {
            return Ok(());
        }
        let tx = self.conn.transaction()?;
        for (i, c) in TAX_DATA.categories.iter().enumerate() {
            tx.execute(
                "INSERT INTO tax_categories VALUES (?1,?2,?3,?4,?5) ON CONFLICT (code) DO UPDATE SET
                 name_en=excluded.name_en, name_hi=excluded.name_hi, exempt=excluded.exempt, sort=excluded.sort",
                params![c.code, c.name_en, c.name_hi, c.exempt, i as i64],
            )?;
            for r in &c.rules {
                tx.execute(
                    "INSERT INTO tax_rules VALUES (?1,?2,?3,?4,?5,?6)
                     ON CONFLICT (category_code, effective_from) DO UPDATE SET
                     effective_to=excluded.effective_to, rate_bp=excluded.rate_bp,
                     source=excluded.source, checked_on=excluded.checked_on",
                    params![
                        c.code,
                        r.from.to_string(),
                        r.to.map(|d| d.to_string()),
                        r.rate_bp,
                        r.source,
                        TAX_DATA.checked_on.to_string()
                    ],
                )?;
            }
        }
        put_setting(&tx, "tax_data_version", &version)?;
        tx.commit()?;
        Ok(())
    }
}

/// Settings of the UI live apart from internal keys such as the PIN hash.
fn ui_key(key: &str) -> String {
    format!("ui.{key}")
}

pub(crate) fn put_setting(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO local_settings VALUES (?1,?2) ON CONFLICT (key) DO UPDATE SET value=excluded.value",
        [key, value],
    )?;
    Ok(())
}

pub(crate) fn business(conn: &Connection, c: &Context) -> Result<Business> {
    Ok(conn.query_row(
        "SELECT o.name,o.name_alt,o.business_type,o.address,o.phone,g.registration_type,g.gstin,g.state_code
         FROM organizations o JOIN gst_registrations g ON g.id=?2 WHERE o.id=?1",
        [&c.org, &c.registration],
        |r| {
            Ok(Business {
                name: r.get(0)?,
                name_alt: r.get(1)?,
                business_type: r.get(2)?,
                address: r.get(3)?,
                phone: r.get(4)?,
                registration: r.get(5)?,
                gstin: r.get(6)?,
                state_code: r.get(7)?,
            })
        },
    )?)
}

fn business_json(a: &Action) -> Result<serde_json::Value> {
    let org = &a.ctx.org;
    Ok(json!({
        "organizations": rows_json(&a.tx, "organizations", "id", org)?,
        "gst_registrations": rows_json(&a.tx, "gst_registrations", "org_id", org)?,
        "branches": rows_json(&a.tx, "branches", "org_id", org)?,
        "warehouses": rows_json(&a.tx, "warehouses", "org_id", org)?,
        "devices": rows_json(&a.tx, "devices", "org_id", org)?,
        "users": rows_json(&a.tx, "users", "org_id", org)?,
        "accounts": rows_json(&a.tx, "accounts", "org_id", org)?,
    }))
}
