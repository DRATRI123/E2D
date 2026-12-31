//! Papers for the e-invoice and e-way bill portals: transport, files, and the numbers the portals give.
use crate::db::{Action, Change, rows_json};
use crate::setup::{clean, clean_lines, clean_pin};
use crate::{Error, Result, Store};
use bos_compliance_in::papers::{Paper, PaperKind, Place, Problem};
use bos_compliance_in::{einvoice, eway, state};
use bos_domain::Date;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default)]
pub struct GovernmentNumber {
    /// irn or eway_bill
    pub kind: String,
    pub number: String,
    pub ack_number: String,
    pub date: Option<Date>,
    pub valid_until: Option<Date>,
    pub signed_qr: String,
    pub cancelled: bool,
}

/// How goods travel. The same as in the e-way bill, with the address as the user typed it.
#[derive(Debug, Clone, Default)]
pub struct TransportInput {
    pub purpose: String,
    pub mode: String,
    pub transporter_id: String,
    pub transporter_name: String,
    pub doc_no: String,
    pub doc_date: Option<Date>,
    pub vehicle_no: String,
    pub distance_km: i64,
    pub ship_to: Option<ShipTo>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ShipTo {
    pub name: String,
    pub address: String,
    pub city: String,
    pub pin: String,
    pub state_code: String,
}

/// What a document still needs from the portals.
#[derive(Debug, Clone, Default)]
pub struct Papers {
    pub transport: TransportInput,
    pub numbers: Vec<GovernmentNumber>,
    /// The kind of document and customer gets an e-invoice when the business has to make them.
    pub einvoice_possible: bool,
    pub eway_possible: bool,
    /// Value above the limit of the e-way bill.
    pub eway_likely: bool,
}

impl Store {
    /// JSON for the bulk upload of the e-invoice portal.
    pub fn einvoice_file(
        &self,
        ids: &[String],
    ) -> Result<std::result::Result<String, Vec<Problem>>> {
        let mut papers = vec![];
        for id in ids {
            papers.push(self.one_paper(id)?);
        }
        Ok(einvoice::build(&papers))
    }

    /// JSON for the bulk upload of the e-way bill portal.
    pub fn eway_file(&self, id: &str) -> Result<std::result::Result<String, Vec<Problem>>> {
        let t = self.transport(id)?;
        let ship_to = t.ship_to.map(|s| Place {
            name: s.name,
            gstin: String::new(),
            address: s.address,
            city: s.city,
            pin: s.pin,
            state: s.state_code,
        });
        let t = eway::Transport {
            purpose: t.purpose,
            mode: t.mode,
            transporter_id: t.transporter_id,
            transporter_name: t.transporter_name,
            doc_no: t.doc_no,
            doc_date: t.doc_date,
            vehicle_no: t.vehicle_no,
            distance_km: t.distance_km,
            ship_to,
        };
        Ok(eway::build(&self.one_paper(id)?, &t))
    }

    fn one_paper(&self, id: &str) -> Result<Paper> {
        let c = self.context()?;
        let found = self
            .papers("d.id=?1 AND d.org_id=?2", &[&id, &c.org])?
            .pop();
        found.ok_or(Error::NotFound("document"))
    }

    /// Transport and portal numbers of a document.
    pub fn gst_papers(&self, id: &str) -> Result<Papers> {
        let p = self.one_paper(id)?;
        let regular = !p.seller.gstin.is_empty() || p.kind == PaperKind::SelfInvoice;
        let moves = matches!(p.kind, PaperKind::Invoice { .. } | PaperKind::Challan);
        Ok(Papers {
            transport: self.transport(id)?,
            numbers: self.government_numbers(id)?,
            einvoice_possible: regular && einvoice::needed(&p),
            eway_possible: regular && moves,
            eway_likely: regular && moves && eway::needed(&p),
        })
    }

    fn transport(&self, id: &str) -> Result<TransportInput> {
        let found = self
            .conn
            .prepare_cached(
                "SELECT purpose,mode,transporter_id,transporter_name,transport_doc_no,transport_doc_date,vehicle_no,distance_km,ship_json
                 FROM transport_details WHERE document_id=?1",
            )?
            .query_row([id], |r| {
                let (day, ship): (Option<String>, Option<String>) = (r.get(5)?, r.get(8)?);
                Ok(TransportInput {
                    purpose: r.get(0)?,
                    mode: r.get(1)?,
                    transporter_id: r.get(2)?,
                    transporter_name: r.get(3)?,
                    doc_no: r.get(4)?,
                    doc_date: day.and_then(|d| d.parse().ok()),
                    vehicle_no: r.get(6)?,
                    distance_km: r.get(7)?,
                    ship_to: ship.and_then(|s| serde_json::from_str(&s).ok()),
                })
            })
            .optional()?;
        Ok(found.unwrap_or(TransportInput {
            purpose: "supply".into(),
            mode: "road".into(),
            ..Default::default()
        }))
    }

    pub fn save_transport(&mut self, id: &str, t: &TransportInput) -> Result<()> {
        if !(0..=4000).contains(&t.distance_km) {
            return Err(Error::Invalid("distance"));
        }
        let vehicle = match t.vehicle_no.trim() {
            "" => String::new(),
            v => eway::clean_vehicle(v).ok_or(Error::Invalid("vehicle"))?,
        };
        let ship = match &t.ship_to {
            None => None,
            Some(s) => Some(serde_json::to_string(&ShipTo {
                name: clean(&s.name),
                address: clean_lines(&s.address),
                city: clean(&s.city),
                pin: clean_pin(&s.pin)?,
                state_code: state(&s.state_code)
                    .ok_or(Error::Invalid("state"))?
                    .0
                    .clone(),
            })?),
        };
        self.action(|a| {
            a.own_document(id)?;
            a.document_papers("transport_details", "transport.updated", id, || {
                a.tx.execute(
                    "INSERT INTO transport_details (document_id,purpose,mode,transporter_id,transporter_name,transport_doc_no,
                       transport_doc_date,vehicle_no,distance_km,ship_json,updated_ms)
                     VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)
                     ON CONFLICT (document_id) DO UPDATE SET purpose=excluded.purpose,mode=excluded.mode,
                       transporter_id=excluded.transporter_id,transporter_name=excluded.transporter_name,
                       transport_doc_no=excluded.transport_doc_no,transport_doc_date=excluded.transport_doc_date,
                       vehicle_no=excluded.vehicle_no,distance_km=excluded.distance_km,ship_json=excluded.ship_json,
                       updated_ms=excluded.updated_ms",
                    params![id, t.purpose, t.mode, t.transporter_id.trim().to_uppercase(), clean(&t.transporter_name), clean(&t.doc_no),
                            t.doc_date.map(|d| d.to_string()), vehicle, t.distance_km, ship, a.now],
                )?;
                Ok(())
            })
        })
    }

    pub fn government_numbers(&self, id: &str) -> Result<Vec<GovernmentNumber>> {
        let mut st = self.conn.prepare_cached(
            "SELECT kind,number,ack_number,number_date,valid_until,signed_qr,cancelled_ms IS NOT NULL
             FROM government_numbers WHERE document_id=?1 ORDER BY kind,updated_ms",
        )?;
        let day = |t: Option<String>| t.and_then(|d| d.parse().ok());
        let rows = st.query_map([id], |r| {
            Ok(GovernmentNumber {
                kind: r.get(0)?,
                number: r.get(1)?,
                ack_number: r.get(2)?,
                date: day(r.get(3)?),
                valid_until: day(r.get(4)?),
                signed_qr: r.get(5)?,
                cancelled: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Keeps a number that the user copied from a portal.
    pub fn save_government_number(&mut self, id: &str, n: &GovernmentNumber) -> Result<()> {
        // IRN: 64 hexadecimal characters. The length of e-way bill numbers changes, so only digits are asked.
        let number: String = n.number.chars().filter(|c| !c.is_whitespace()).collect();
        let ok = match n.kind.as_str() {
            "irn" => number.len() == 64 && number.bytes().all(|b| b.is_ascii_hexdigit()),
            "eway_bill" => {
                (8..=20).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_digit())
            }
            _ => false,
        };
        if !ok {
            return Err(Error::Invalid(if n.kind == "irn" {
                "irn"
            } else {
                "eway_number"
            }));
        }
        self.action(|a| {
            a.own_document(id)?;
            let live: Option<String> = a
                .tx
                .query_row(
                    "SELECT number FROM government_numbers WHERE document_id=?1 AND kind=?2 AND cancelled_ms IS NULL AND number<>?3",
                    [id, &n.kind, &number],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(other) = live
                && !n.cancelled
            {
                return Err(Error::AlreadyExists(other));
            }
            a.document_papers("government_numbers", "government_number.saved", id, || {
                a.tx.execute(
                    "INSERT INTO government_numbers VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)
                     ON CONFLICT (document_id,kind,number) DO UPDATE SET ack_number=excluded.ack_number,
                       number_date=excluded.number_date,valid_until=excluded.valid_until,signed_qr=excluded.signed_qr,
                       cancelled_ms=coalesce(cancelled_ms,excluded.cancelled_ms),updated_ms=excluded.updated_ms",
                    params![id, n.kind, number, n.ack_number.trim(), n.date.map(|d| d.to_string()),
                            n.valid_until.map(|d| d.to_string()), n.signed_qr.trim(), n.cancelled.then_some(a.now), a.now],
                )?;
                Ok(())
            })
        })
    }
}

impl Action<'_> {
    fn document_papers(
        &self,
        table: &str,
        event: &str,
        id: &str,
        change: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let before = rows_json(&self.tx, table, "document_id", id)?;
        change()?;
        let after = rows_json(&self.tx, table, "document_id", id)?;
        let before = before[0].is_object().then_some(before);
        self.record(
            event,
            id,
            Change {
                before,
                after,
                reason: "",
            },
        )
    }

    /// Refuses documents that do not exist, are cancelled, or belong to somebody else.
    fn own_document(&self, id: &str) -> Result<()> {
        let live: Option<bool> = self
            .tx
            .query_row(
                "SELECT s.cancelled_ms IS NULL FROM documents d JOIN document_status s ON s.document_id=d.id WHERE d.id=?1 AND d.org_id=?2",
                [id, &self.ctx.org],
                |r| r.get(0),
            )
            .optional()?;
        match live {
            Some(true) => Ok(()),
            Some(false) => Err(Error::BillCancelled),
            None => Err(Error::NotFound("document")),
        }
    }
}
