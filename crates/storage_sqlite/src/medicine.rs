//! Medicine shops and Ayurveda: extra facts about a product, prescriptions, and the register for
//! Schedule H1. Health data has its own table, never reaches the event log, and every look at it
//! is written down.
use crate::billing::BillInput;
use crate::catalog::ProductRow;
use crate::db::{Action, Change, Context};
use crate::settings::read;
use crate::setup::{clean, clean_lines};
use crate::{Error, Result, Store};
use bos_compliance_in::medicine::{
    ClaimCheck, LabelFacts, SCHEDULES, check_claims, composition_key, label_points,
    needs_prescription,
};
use bos_domain::Date;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Which packs are on, and the licences that stand on bills.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PackSettings {
    /// None follows the kind of business.
    pub pharmacy: Option<bool>,
    pub ayurveda: Option<bool>,
    /// Numbers of the drug licences, as they must be printed.
    pub drug_licence: String,
    pub pharmacist: String,
    pub pharmacist_reg_no: String,
    pub ayush_licence: String,
    pub food_licence: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MedicineDetails {
    /// Composition with strength: "Paracetamol 500 mg + Caffeine 65 mg".
    pub salt: String,
    /// Empty, G, H, H1 or X.
    pub schedule: String,
    /// Tablet, syrup, churna, vati, taila, ...
    pub dose_form: String,
    pub pack_size: String,
    /// Empty, classical or proprietary.
    pub ayurveda_kind: String,
    /// Book of a classical medicine.
    pub reference_book: String,
    pub licence_no: String,
    pub ingredients: String,
    pub shelf_life_months: Option<i64>,
    /// Keys of label points that somebody has looked at on the real label.
    pub label_seen: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelPoint {
    pub key: String,
    pub done: bool,
    /// Known from the product. The others are ticked by hand.
    pub automatic: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prescription {
    pub patient: String,
    pub patient_address: String,
    pub prescriber: String,
    pub prescriber_reg_no: String,
    pub prescriber_address: String,
    pub prescribed_on: Option<Date>,
}

#[derive(Debug, Clone)]
pub struct HealthLook {
    pub user: String,
    /// bill, print or register, with the number or the period.
    pub what: String,
    pub at_ms: i64,
}

/// The settings with "follows the kind of business" worked out.
pub(crate) fn packs(conn: &Connection, c: &Context) -> Result<PackSettings> {
    let s: PackSettings = read(conn, &c.org, "packs")?;
    let kind: String = conn.query_row(
        "SELECT business_type FROM organizations WHERE id=?1",
        [&c.org],
        |r| r.get(0),
    )?;
    Ok(PackSettings {
        pharmacy: Some(s.pharmacy.unwrap_or(kind == "pharmacy")),
        ayurveda: Some(s.ayurveda.unwrap_or(kind == "ayurveda")),
        ..s
    })
}

impl PackSettings {
    pub(crate) fn is_pharmacy(&self) -> bool {
        self.pharmacy == Some(true)
    }

    /// Licences for the printed bill: word key and value.
    pub(crate) fn on_bill(&self) -> Vec<(String, String)> {
        let (medicine, ayurveda) = (self.is_pharmacy(), self.ayurveda == Some(true));
        let pharmacist = match self.pharmacist_reg_no.as_str() {
            "" => self.pharmacist.clone(),
            n => format!("{} ({n})", self.pharmacist),
        };
        [
            ("drug-licence", medicine, self.drug_licence.clone()),
            ("pharmacist", medicine, pharmacist),
            ("ayush-licence", ayurveda, self.ayush_licence.clone()),
            (
                "food-licence",
                medicine || ayurveda,
                self.food_licence.clone(),
            ),
        ]
        .into_iter()
        .filter(|x| x.1 && !x.2.trim().is_empty())
        .map(|(key, _, value)| (key.into(), value))
        .collect()
    }
}

fn read_medicine(conn: &Connection, product: &str) -> Result<MedicineDetails> {
    let found = conn
        .prepare_cached(
            "SELECT salt,schedule,dose_form,pack_size,ayurveda_kind,reference_book,licence_no,ingredients,
                    shelf_life_months,label_checks FROM medicine_details WHERE product_id=?1",
        )?
        .query_row([product], |r| {
            let seen: String = r.get(9)?;
            Ok(MedicineDetails {
                salt: r.get(0)?,
                schedule: r.get(1)?,
                dose_form: r.get(2)?,
                pack_size: r.get(3)?,
                ayurveda_kind: r.get(4)?,
                reference_book: r.get(5)?,
                licence_no: r.get(6)?,
                ingredients: r.get(7)?,
                shelf_life_months: r.get(8)?,
                label_seen: serde_json::from_str(&seen).unwrap_or_default(),
            })
        })
        .optional()?;
    Ok(found.unwrap_or_default())
}

/// Stands between the name of a medicine and its composition in the search text.
const SALT_MARK: char = '\u{1f}';

impl Store {
    pub fn packs(&self) -> Result<PackSettings> {
        packs(&self.conn, &self.context()?)
    }

    pub fn set_packs(&mut self, s: &PackSettings) -> Result<()> {
        let s = PackSettings {
            pharmacy: s.pharmacy,
            ayurveda: s.ayurveda,
            drug_licence: clean_lines(&s.drug_licence),
            pharmacist: clean(&s.pharmacist),
            pharmacist_reg_no: clean(&s.pharmacist_reg_no),
            ayush_licence: clean_lines(&s.ayush_licence),
            food_licence: clean(&s.food_licence),
        };
        self.action(|a| a.put_setting("packs", &serde_json::to_value(&s)?))
    }

    pub fn medicine(&self, product: &str) -> Result<MedicineDetails> {
        read_medicine(&self.conn, product)
    }

    pub fn save_medicine(&mut self, product: &str, m: &MedicineDetails) -> Result<()> {
        if !(m.schedule.is_empty() || SCHEDULES.contains(&m.schedule.as_str())) {
            return Err(Error::Invalid("schedule"));
        }
        if !["", "classical", "proprietary"].contains(&m.ayurveda_kind.as_str()) {
            return Err(Error::Invalid("ayurveda_kind"));
        }
        if m.shelf_life_months.is_some_and(|n| !(1..=600).contains(&n)) {
            return Err(Error::Invalid("shelf_life"));
        }
        // Registers and recalls work by batch, so such a medicine cannot be kept without them.
        if !m.schedule.is_empty() && self.product(product)?.tracking != "expiry" {
            return Err(Error::Required("batch_tracking"));
        }
        self.action(|a| {
            a.product_at(product, &a.ctx.warehouse)?;
            let before = medicine_json(&read_medicine(&a.tx, product)?);
            a.tx.execute(
                "INSERT INTO medicine_details VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)
                 ON CONFLICT (product_id) DO UPDATE SET salt=excluded.salt,salt_key=excluded.salt_key,
                   schedule=excluded.schedule,dose_form=excluded.dose_form,pack_size=excluded.pack_size,
                   ayurveda_kind=excluded.ayurveda_kind,reference_book=excluded.reference_book,
                   licence_no=excluded.licence_no,ingredients=excluded.ingredients,
                   shelf_life_months=excluded.shelf_life_months,label_checks=excluded.label_checks",
                params![
                    product,
                    clean(&m.salt),
                    composition_key(&m.salt),
                    m.schedule,
                    clean(&m.dose_form),
                    clean(&m.pack_size),
                    m.ayurveda_kind,
                    clean(&m.reference_book),
                    clean(&m.licence_no),
                    clean_lines(&m.ingredients),
                    m.shelf_life_months,
                    serde_json::to_string(&m.label_seen)?
                ],
            )?;
            a.search_by_salt(product)?;
            let after = medicine_json(&read_medicine(&a.tx, product)?);
            let change = Change { before: Some(before), after, reason: "" };
            a.record("medicine.updated", product, change)
        })
    }

    /// Other products with the same composition and strength, those in stock first.
    /// The pharmacist decides whether one of them may be given.
    pub fn substitutes(&self, product: &str) -> Result<Vec<ProductRow>> {
        let c = self.context()?;
        let mut st = self.conn.prepare_cached(
            "SELECT o.product_id FROM medicine_details m JOIN medicine_details o ON o.salt_key=m.salt_key AND o.product_id<>m.product_id
             JOIN products p ON p.id=o.product_id AND p.archived=0 AND p.org_id=?2
             WHERE m.product_id=?1 AND m.salt_key<>'' AND (m.dose_form='' OR o.dose_form='' OR lower(o.dose_form)=lower(m.dose_form))
             ORDER BY p.name COLLATE NOCASE LIMIT 50",
        )?;
        let ids = st.query_map([product, &c.org], |r| r.get::<_, String>(0))?;
        let mut rows = vec![];
        for id in ids {
            rows.push(self.product(&id?)?);
        }
        rows.sort_by_key(|p| p.stock_e3 <= 0);
        Ok(rows)
    }

    /// What the label of an Ayurvedic medicine should say, and what is still open.
    pub fn label_check(&self, product: &str) -> Result<Vec<LabelPoint>> {
        let (p, m) = (self.product(product)?, self.medicine(product)?);
        let packs = self.packs()?;
        let licence = if m.licence_no.is_empty() {
            &packs.ayush_licence
        } else {
            &m.licence_no
        };
        let points = label_points(&LabelFacts {
            name: &p.name,
            kind: &m.ayurveda_kind,
            reference_book: &m.reference_book,
            ingredients: &m.ingredients,
            pack_size: &m.pack_size,
            maker: &p.manufacturer,
            licence_no: licence,
            shelf_life: m.shelf_life_months.is_some() || p.tracking == "expiry",
            mrp: p.mrp_paise.is_some(),
            batches: ["batch", "expiry"].contains(&p.tracking.as_str()),
        });
        let point = |(key, known): (&str, Option<bool>)| LabelPoint {
            key: key.into(),
            done: known.unwrap_or_else(|| m.label_seen.iter().any(|s| s == key)),
            automatic: known.is_some(),
        };
        Ok(points.into_iter().map(point).collect())
    }

    /// Risky words in the name, description and any other text about a product.
    pub fn claims(&self, text: &str) -> ClaimCheck {
        check_claims(text)
    }

    /// Medicines on this bill that need a prescription. Empty when none is needed.
    pub fn prescription_needed(&self, bill: &BillInput) -> Result<Vec<String>> {
        needs(&self.conn, &self.context()?, bill)
    }

    /// Reads a prescription and writes down who looked.
    pub fn prescription(&self, document: &str) -> Result<Option<Prescription>> {
        let p = read_prescription(&self.conn, document)?;
        if p.is_some() {
            self.log_health("bill", document)?;
        }
        Ok(p)
    }

    /// The bill as it is printed: with patient and doctor, when it has them.
    pub fn bill_to_print(&self, id: &str) -> Result<bos_documents::PrintBill> {
        let mut print = self.bill(id)?.print;
        if let Some(p) = read_prescription(&self.conn, id)? {
            self.log_health("print", &print.number)?;
            let doctor = [
                p.prescriber,
                p.prescriber_reg_no,
                p.prescriber_address.replace('\n', ", "),
            ];
            let doctor: Vec<_> = doctor.into_iter().filter(|x| !x.is_empty()).collect();
            print.details.push(("patient".into(), p.patient));
            print.details.push(("doctor".into(), doctor.join(", ")));
        }
        Ok(print)
    }

    pub(crate) fn log_health(&self, what: &str, detail: &str) -> Result<()> {
        self.act(|a| {
            a.tx.execute(
                "INSERT INTO health_access_log VALUES (?1,?2,?3,?4,?5)",
                params![
                    a.id(),
                    a.ctx.org,
                    a.ctx.user,
                    format!("{what} {detail}"),
                    a.now
                ],
            )?;
            Ok(())
        })
    }

    /// Who looked at health data, newest first.
    pub fn health_looks(&self, limit: u32) -> Result<Vec<HealthLook>> {
        let c = self.context()?;
        let mut st = self.conn.prepare_cached(
            "SELECT u.name,l.what,l.created_ms FROM health_access_log l JOIN users u ON u.id=l.user_id
             WHERE l.org_id=?1 ORDER BY l.id DESC LIMIT ?2",
        )?;
        let rows = st.query_map(params![c.org, limit], |r| {
            Ok(HealthLook {
                user: r.get(0)?,
                what: r.get(1)?,
                at_ms: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

fn medicine_json(m: &MedicineDetails) -> serde_json::Value {
    json!({ "medicine_details": [{ "salt": m.salt, "schedule": m.schedule, "dose_form": m.dose_form, "pack_size": m.pack_size,
        "ayurveda_kind": m.ayurveda_kind, "reference_book": m.reference_book, "licence_no": m.licence_no,
        "ingredients": m.ingredients, "shelf_life_months": m.shelf_life_months, "label_seen": m.label_seen }] })
}

fn read_prescription(conn: &Connection, document: &str) -> Result<Option<Prescription>> {
    Ok(conn
        .prepare_cached(
            "SELECT patient,patient_address,prescriber,prescriber_reg_no,prescriber_address,prescribed_on
             FROM prescriptions WHERE document_id=?1",
        )?
        .query_row([document], |r| {
            let day: Option<String> = r.get(5)?;
            Ok(Prescription {
                patient: r.get(0)?,
                patient_address: r.get(1)?,
                prescriber: r.get(2)?,
                prescriber_reg_no: r.get(3)?,
                prescriber_address: r.get(4)?,
                prescribed_on: day.and_then(|d| d.parse().ok()),
            })
        })
        .optional()?)
}

/// Names of the medicines that need a prescription. A buyer with a drug licence needs none.
fn needs(conn: &Connection, c: &Context, bill: &BillInput) -> Result<Vec<String>> {
    if !bill.doc_type.is_bill() || !packs(conn, c)?.is_pharmacy() {
        return Ok(vec![]);
    }
    if let Some(party) = &bill.party_id {
        let licence: String = conn
            .query_row("SELECT licence_no FROM parties WHERE id=?1", [party], |r| {
                r.get(0)
            })
            .optional()?
            .unwrap_or_default();
        if !licence.is_empty() {
            return Ok(vec![]);
        }
    }
    let mut st = conn.prepare_cached(
        "SELECT p.name,m.schedule FROM medicine_details m JOIN products p ON p.id=m.product_id
         WHERE p.id=?1 OR p.id IN (SELECT product_id FROM combo_items WHERE combo_id=?1)",
    )?;
    let mut out: Vec<String> = vec![];
    for l in &bill.lines {
        let found = st.query_map([&l.product_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        for row in found {
            let (name, schedule): (String, String) = row?;
            if needs_prescription(&schedule) && !out.contains(&name) {
                out.push(name);
            }
        }
    }
    Ok(out)
}

impl Action<'_> {
    /// Keeps the prescription of a bill, and refuses the bill when a needed one is missing.
    pub(crate) fn save_prescription(&self, bill: &BillInput) -> Result<()> {
        let needed = needs(&self.tx, &self.ctx, bill)?;
        let none = Prescription::default();
        let p = bill.prescription.as_ref().unwrap_or(&none);
        let given = [&p.patient, &p.prescriber]
            .iter()
            .any(|s| !s.trim().is_empty());
        if needed.is_empty() && !given {
            return Ok(());
        }
        // Name and address of the prescriber and name of the patient: Drugs Rules, rule 65.
        for (value, name) in [
            (&p.patient, "patient"),
            (&p.prescriber, "prescriber"),
            (&p.prescriber_address, "prescriber_address"),
        ] {
            if value.trim().is_empty() {
                return Err(Error::Required(name));
            }
        }
        if p.prescribed_on.is_some_and(|d| d > self.today) {
            return Err(Error::Invalid("prescribed_on"));
        }
        if !bill.doc_type.is_bill() {
            return Ok(());
        }
        self.tx.execute(
            "INSERT INTO prescriptions VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![
                bill.id,
                self.ctx.org,
                clean(&p.patient),
                clean_lines(&p.patient_address),
                clean(&p.prescriber),
                clean(&p.prescriber_reg_no),
                clean_lines(&p.prescriber_address),
                p.prescribed_on.map(|d| d.to_string()),
                self.now
            ],
        )?;
        // The event says that there is one, never whose.
        let after = json!({ "document_id": bill.id });
        self.record(
            "prescription.saved",
            &bill.id,
            Change {
                after,
                ..Default::default()
            },
        )
    }

    /// A medicine is also found by its composition. The text stands behind a mark, so it can be replaced.
    pub(crate) fn search_by_salt(&self, product: &str) -> Result<()> {
        let (text, salt): (String, Option<String>) = self.tx.query_row(
            "SELECT p.search_text,m.salt FROM products p LEFT JOIN medicine_details m ON m.product_id=p.id WHERE p.id=?1",
            [product],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let own = text.split(SALT_MARK).next().unwrap_or_default();
        let new = match salt.filter(|s| !s.is_empty()) {
            Some(s) => format!("{own}{SALT_MARK}{}", s.to_lowercase()),
            None => own.to_string(),
        };
        if new != text {
            self.tx.execute(
                "UPDATE products SET search_text=?2 WHERE id=?1",
                [product, &new],
            )?;
        }
        Ok(())
    }
}
