use crate::capture::is_linked;
use crate::db::{Action, Change, Context, rows_json};
use crate::{Error, Result, Store};
use bos_compliance_in::{Registration, TAX_DATA, check_gstin, state};
use bos_ledger::{BOOK_HEADS, CHART, EXPENSE_HEADS};
use bos_sync::access::Access;
use bos_sync::fixed_id;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::json;

#[derive(Debug, Clone, Default)]
pub struct BusinessInput {
    pub name: String,
    pub name_alt: String,
    pub business_type: String,
    pub address: String,
    /// Town and PIN code, for e-invoice and e-way bill.
    pub city: String,
    pub pin: String,
    pub phone: String,
    /// regular, composition or unregistered
    pub registration: String,
    pub gstin: String,
    pub state_code: Option<String>,
    /// Number of the letter of undertaking, for export and SEZ bills without tax.
    pub lut: String,
}

/// A place of business with its own GST registration, numbers and stock.
#[derive(Debug, Clone)]
pub struct BranchRow {
    pub id: String,
    pub name: String,
    pub registration: String,
    pub gstin: String,
    pub current: bool,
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

/// Six digits without spaces, or empty.
pub(crate) fn clean_pin(s: &str) -> Result<String> {
    let pin: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if pin.is_empty() || bos_compliance_in::papers::is_pin(&pin) {
        Ok(pin)
    } else {
        Err(Error::Invalid("pin"))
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

/// Who works on this phone, and where. Without a server that is the first owner; the clock may have
/// been wrong, so the order of the ids says nothing.
pub(crate) fn load_context(conn: &Connection) -> Result<Option<Context>> {
    let linked = is_linked(conn)?;
    // A half-loaded copy is not a business to work with.
    if linked && crate::link::text(conn, "load")?.as_deref() == Some("loading") {
        return Ok(None);
    }
    let row = |t: Option<String>| t.and_then(|t| serde_json::from_str::<bos_sync::Row>(&t).ok());
    Ok(conn
        .query_row(
            "SELECT o.id, b.id, b.gst_registration_id, w.id, d.id, d.series, u.id, o.tz_offset_min,
                    json_object('id',u.id,'role',u.role,'scope',u.scope,'branch_id',u.branch_id),
                    (SELECT json_object('rights_json',c.rights_json,'limits_json',c.limits_json)
                     FROM custom_roles c WHERE c.id=u.custom_role_id AND u.role='custom')
             FROM organizations o
             JOIN local_settings s ON s.key = 'device_id'
             JOIN devices d ON d.id = s.value AND d.org_id = o.id
             JOIN branches b ON b.id = d.branch_id
             JOIN warehouses w ON w.branch_id = b.id
             JOIN users u ON u.org_id = o.id
             ORDER BY u.id IS NOT (SELECT value FROM sync_state WHERE key='user'),
                      w.id IS NOT (SELECT value FROM local_settings WHERE key='warehouse_id'), w.id,
                      u.role <> 'owner', u.rowid LIMIT 1",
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
                    access: match (linked, row(r.get(8)?)) {
                        (true, Some(user)) => Access::from_rows(&user, row(r.get(9)?).as_ref()),
                        _ => Access::everything(),
                    },
                    linked,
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
    pin: String,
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
        pin: clean_pin(&b.pin)?,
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
            access: Access::everything(),
            linked: false,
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
                "INSERT INTO gst_registrations VALUES (?1,?2,?3,?4,?5,?6,?7)",
                params![ctx.registration, ctx.org, c.registration.as_str(), c.gstin, c.state, a.now, clean(&b.lut)],
            )?;
            t.execute(
                "INSERT INTO branches (id,org_id,gst_registration_id,name,city,pin) VALUES (?1,?2,?3,'Main',?4,?5)",
                params![ctx.branch, ctx.org, ctx.registration, clean(&b.city), c.pin],
            )?;
            t.execute(
                "INSERT INTO warehouses VALUES (?1,?2,?3,'Main')",
                params![ctx.warehouse, ctx.org, ctx.branch],
            )?;
            t.execute(
                "INSERT INTO devices (id,org_id,branch_id,name,series) VALUES (?1,?2,?3,'Phone 1',?4)",
                params![ctx.device, ctx.org, ctx.branch, ctx.series],
            )?;
            t.execute(
                "INSERT INTO users (id,org_id,name,role) VALUES (?1,?2,'Owner','owner')",
                params![ctx.user, ctx.org],
            )?;
            a.add_missing_accounts()?;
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
                "UPDATE organizations SET name=?2,name_alt=?3,business_type=?4,phone=?5,updated_ms=?6 WHERE id=?1",
                params![a.ctx.org, clean(&b.name), clean(&b.name_alt), b.business_type, c.phone, a.now],
            )?;
            // The first place keeps the address of the business; others have their own.
            let main: String = a.tx.query_row("SELECT min(id) FROM branches", [], |r| r.get(0))?;
            let (sql, id) = if main == a.ctx.branch {
                ("UPDATE organizations SET address=?2 WHERE id=?1", &a.ctx.org)
            } else {
                ("UPDATE branches SET address=?2 WHERE id=?1", &a.ctx.branch)
            };
            a.tx.execute(sql, [id, &clean_lines(&b.address)])?;
            a.tx.execute(
                "UPDATE branches SET city=?2,pin=?3 WHERE id=?1",
                [&a.ctx.branch, &clean(&b.city), &c.pin],
            )?;
            a.tx.execute(
                "UPDATE gst_registrations SET registration_type=?2,gstin=?3,state_code=?4,updated_ms=?5,lut=?6 WHERE id=?1",
                params![a.ctx.registration, c.registration.as_str(), c.gstin, c.state, a.now, clean(&b.lut)],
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

    pub(crate) fn registration_type(&self) -> Result<String> {
        Ok(business(&self.conn, &self.context()?)?.registration)
    }

    pub fn branches(&self) -> Result<Vec<BranchRow>> {
        let c = self.context()?;
        let mut st = self.conn.prepare_cached(
            "SELECT b.id,b.name,g.registration_type,g.gstin FROM branches b
             JOIN gst_registrations g ON g.id=b.gst_registration_id WHERE b.org_id=?1 ORDER BY b.id",
        )?;
        let rows = st.query_map([&c.org], |r| {
            let id: String = r.get(0)?;
            Ok(BranchRow {
                current: id == c.branch,
                id,
                name: r.get(1)?,
                registration: r.get(2)?,
                gstin: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Adds a place of business with another GSTIN. `b.name` is the name of the place.
    pub fn add_branch(&mut self, b: &BusinessInput) -> Result<String> {
        let c = check(b)?;
        if c.gstin.is_empty() {
            return Err(Error::Required("gstin"));
        }
        if self.branches()?.iter().any(|x| x.gstin == c.gstin) {
            return Err(Error::GstinExists(c.gstin));
        }
        self.action(|a| {
            let (branch, registration) = (a.id(), a.id());
            a.tx.execute(
                "INSERT INTO gst_registrations VALUES (?1,?2,?3,?4,?5,?6,?7)",
                params![
                    registration,
                    a.ctx.org,
                    c.registration.as_str(),
                    c.gstin,
                    c.state,
                    a.now,
                    clean(&b.lut)
                ],
            )?;
            a.tx.execute(
                "INSERT INTO branches VALUES (?1,?2,?3,?4,?5,?6,?7)",
                params![
                    branch,
                    a.ctx.org,
                    registration,
                    clean(&b.name),
                    clean_lines(&b.address),
                    clean(&b.city),
                    c.pin
                ],
            )?;
            a.tx.execute(
                "INSERT INTO warehouses VALUES (?1,?2,?3,?4)",
                params![a.id(), a.ctx.org, branch, clean(&b.name)],
            )?;
            a.record(
                "branch.created",
                &branch,
                Change {
                    after: business_json(a)?,
                    ..Default::default()
                },
            )?;
            Ok(branch)
        })
    }

    /// From now on this phone makes bills and moves stock for that place.
    pub fn switch_branch(&mut self, id: &str) -> Result<()> {
        self.action(|a| {
            let before = json!({ "devices": rows_json(&a.tx, "devices", "id", &a.ctx.device)? });
            let n = a.tx.execute(
                "UPDATE devices SET branch_id=?2 WHERE id=?1 AND EXISTS (SELECT 1 FROM branches WHERE id=?2 AND org_id=?3)",
                params![a.ctx.device, id, a.ctx.org],
            )?;
            if n == 0 {
                return Err(Error::NotFound("branch"));
            }
            let after = json!({ "devices": rows_json(&a.tx, "devices", "id", &a.ctx.device)? });
            a.record("device.updated", &a.ctx.device, Change { before: Some(before), after, reason: "" })
        })?;
        self.ctx = load_context(&self.conn)?;
        Ok(())
    }

    /// Adds accounts that came with a newer version of the app.
    pub(crate) fn update_chart(&mut self) -> Result<()> {
        let Some(c) = &self.ctx else { return Ok(()) };
        let have: i64 = self.conn.query_row(
            "SELECT count(*) FROM accounts WHERE org_id=?1 AND is_system=1",
            [&c.org],
            |r| r.get(0),
        )?;
        if have as usize == CHART.len() + EXPENSE_HEADS.len() + BOOK_HEADS.len() {
            return Ok(());
        }
        self.action(|a| {
            a.add_missing_accounts()?;
            let after = json!({ "accounts": rows_json(&a.tx, "accounts", "org_id", &a.ctx.org)? });
            a.record(
                "account.updated",
                &a.ctx.org,
                Change {
                    after,
                    ..Default::default()
                },
            )
        })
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

impl Action<'_> {
    fn add_missing_accounts(&self) -> Result<()> {
        let chart = CHART
            .iter()
            .map(|(_, code, name, kind)| (*code, *name, kind.as_str()));
        let heads = EXPENSE_HEADS
            .iter()
            .map(|(code, name)| (*code, *name, "expense"));
        let books = BOOK_HEADS
            .iter()
            .map(|(code, name, kind)| (*code, *name, kind.as_str()));
        for (code, name, kind) in chart.chain(heads).chain(books) {
            // Cash, bank, UPI, card machine and cheques are the accounts that hold money.
            let role = if code < "1100" { "money" } else { "" };
            self.tx.execute(
                "INSERT INTO accounts (id,org_id,code,name,kind,is_system,role) VALUES (?1,?2,?3,?4,?5,1,?6)
                 ON CONFLICT (org_id,code) DO NOTHING",
                params![fixed_id(&["account", &self.ctx.org, code]), self.ctx.org, code, name, kind, role],
            )?;
        }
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
        "SELECT o.name,o.name_alt,o.business_type,coalesce(nullif(b.address,''),o.address),o.phone,
                g.registration_type,g.gstin,g.state_code,g.lut,b.city,b.pin
         FROM organizations o JOIN branches b ON b.id=?2 JOIN gst_registrations g ON g.id=b.gst_registration_id
         WHERE o.id=?1",
        [&c.org, &c.branch],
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
                lut: r.get(8)?,
                city: r.get(9)?,
                pin: r.get(10)?,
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
