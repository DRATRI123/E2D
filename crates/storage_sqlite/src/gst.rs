//! GST papers: monthly return files, e-invoice and e-way bill files, and the numbers the portals give.
//! Everything is read from final documents. The app sends nothing and never calls a return filed
//! before the user has typed in the number of the portal.
use crate::db::Change;
use crate::documents::{date_col, type_col};
use crate::settings::read;
use crate::{Error, Result, Store};
use bos_compliance_in::gstr1::{self, Series};
use bos_compliance_in::papers::{Original, Paper, PaperKind, Place, Problem, TaxLine, Untaxed};
use bos_compliance_in::{Registration, state};
use bos_documents::{Contact, DocType};
use bos_domain::{Date, Paise};
use bos_reports::{Cell, Column, Kind, Report, Row};
use bos_sync::access::Right;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GstSettings {
    /// Turnover of the last financial year above 5 crore: longer HSN codes, and e-invoices.
    pub over_5_crore: bool,
    /// 10 crore or more: an e-invoice must be reported within 30 days.
    pub over_10_crore: bool,
    /// Returns for three months at once (QRMP scheme).
    pub quarterly: bool,
}

#[derive(Debug, Clone)]
pub struct GstFile {
    pub name: String,
    pub json: String,
    pub summary: Report,
    /// First and last number of each kind of document.
    pub series: Vec<Series>,
    /// Things to put right. The file is made anyway; the portal may refuse these documents.
    pub problems: Vec<Problem>,
}

#[derive(Debug, Clone)]
pub struct ReturnRow {
    /// gstr1 or gstr3b
    pub form: String,
    pub from: Date,
    pub to: Date,
    pub file_made_ms: Option<i64>,
    /// Number from the portal. Empty: not filed as far as this app knows.
    pub ack_number: String,
    pub filed_on: Option<Date>,
}

/// Counter, whole number, cancelled.
type Number = (i64, String, bool);

const SELECT: &str = "SELECT d.id,d.doc_type,d.number,d.doc_date,d.seller_json,d.buyer_json,
    coalesce(d.place_of_supply,''),d.supply_reason,d.round_off_paise,d.payable_paise,
    o.number,o.doc_date,o.payable_paise,b.city,b.pin,p.city,p.pin
  FROM documents d JOIN document_status s ON s.document_id=d.id JOIN branches b ON b.id=d.branch_id
  LEFT JOIN parties p ON p.id=d.party_id
  LEFT JOIN documents o ON o.id=d.source_document_id AND d.doc_type IN ('credit_note','sales_debit_note')";

fn place(c: Contact, city: Option<String>, pin: Option<String>) -> Place {
    let or = |own: String, now: Option<String>| {
        if own.is_empty() {
            now.unwrap_or_default()
        } else {
            own
        }
    };
    Place {
        name: c.name,
        gstin: c.gstin,
        address: c.address,
        // Bills from before the town was asked for take it from the party as it is now.
        city: or(c.city, city),
        pin: or(c.pin, pin),
        state: c.state_code,
    }
}

impl Store {
    pub fn gst_settings(&self) -> Result<GstSettings> {
        read(&self.conn, &self.context()?.org, "gst")
    }

    pub fn set_gst_settings(&mut self, s: &GstSettings) -> Result<()> {
        let s = GstSettings {
            over_5_crore: s.over_5_crore || s.over_10_crore,
            ..s.clone()
        };
        self.action(|a| a.put_setting("gst", &serde_json::to_value(&s)?))
    }

    /// Final documents that are not cancelled, with their lines, oldest first.
    pub(crate) fn papers(
        &self,
        filter: &str,
        values: &[&dyn rusqlite::ToSql],
    ) -> Result<Vec<Paper>> {
        let mut st = self.conn.prepare_cached(&format!(
            "{SELECT} WHERE s.cancelled_ms IS NULL AND {filter} ORDER BY d.doc_date,d.id"
        ))?;
        let mut rows = st.query(values)?;
        let mut out = vec![];
        while let Some(r) = rows.next()? {
            let t = type_col(r, 1)?;
            let kind = match t {
                DocType::TaxInvoice => PaperKind::Invoice {
                    bill_of_supply: false,
                },
                DocType::BillOfSupply => PaperKind::Invoice {
                    bill_of_supply: true,
                },
                DocType::CreditNote => PaperKind::CreditNote,
                DocType::SalesDebitNote => PaperKind::DebitNote,
                DocType::DeliveryChallan => PaperKind::Challan,
                DocType::SelfInvoice => PaperKind::SelfInvoice,
                _ => return Err(Error::Invalid("document_type")),
            };
            let (seller, buyer, reason): (String, String, String) =
                (r.get(4)?, r.get(5)?, r.get(7)?);
            let (seller, buyer) = (
                serde_json::from_str(&seller)?,
                serde_json::from_str(&buyer)?,
            );
            let (us, them) = ((r.get(13)?, r.get(14)?), (r.get(15)?, r.get(16)?));
            // In a purchase the supplier is the seller.
            let (s, b) = if t == DocType::SelfInvoice {
                (them, us)
            } else {
                (us, them)
            };
            let id: String = r.get(0)?;
            out.push(Paper {
                lines: self.tax_lines(&id)?,
                id,
                kind,
                number: r.get(2)?,
                date: date_col(r, 3)?,
                seller: place(seller, s.0, s.1),
                buyer: place(buyer, b.0, b.1),
                place_of_supply: r.get(6)?,
                reason: serde_json::from_value(reason.into())?,
                round_off: r.get(8)?,
                payable: r.get(9)?,
                original: match r.get::<_, Option<String>>(10)? {
                    Some(number) => Some(Original {
                        number,
                        date: date_col(r, 11)?,
                        payable: r.get(12)?,
                    }),
                    None => None,
                },
            });
        }
        Ok(out)
    }

    fn tax_lines(&self, document: &str) -> Result<Vec<TaxLine>> {
        let mut st = self.conn.prepare_cached(
            "SELECT i.name,i.hsn,i.unit,i.qty_e3,i.free_qty_e3,i.rate_bp,i.taxable_paise,i.cgst_paise,i.sgst_paise,
                    i.igst_paise,t.exempt,i.tax_category_code,
                    CASE count(b.batch_id) WHEN 1 THEN max(b.batch_no) END,CASE count(b.batch_id) WHEN 1 THEN max(b.expires_on) END,
                    0 AS charge,i.line_no
             FROM document_items i LEFT JOIN tax_categories t ON t.code=i.tax_category_code
             LEFT JOIN item_batches b ON b.item_id=i.id WHERE i.document_id=?1 GROUP BY i.id
             UNION ALL
             SELECT c.name,'','',1000,0,c.rate_bp,c.taxable_paise,c.cgst_paise,c.sgst_paise,c.igst_paise,
                    t.exempt,c.tax_category_code,NULL,NULL,1,c.line_no
             FROM document_charges c LEFT JOIN tax_categories t ON t.code=c.tax_category_code WHERE c.document_id=?1
             ORDER BY charge,line_no",
        )?;
        let rows = st.query_map([document], |r| {
            let exempt = r.get::<_, Option<bool>>(10)?.unwrap_or(false);
            let category: String = r.get(11)?;
            let batch: Option<String> = r.get(12)?;
            let expiry: Option<String> = r.get(13)?;
            Ok(TaxLine {
                name: r.get(0)?,
                hsn: r.get(1)?,
                unit: r.get(2)?,
                qty_e3: r.get(3)?,
                free_e3: r.get(4)?,
                rate_bp: r.get(5)?,
                taxable: r.get(6)?,
                cgst: r.get(7)?,
                sgst: r.get(8)?,
                igst: r.get(9)?,
                untaxed: match (exempt, category.as_str()) {
                    (false, _) => None,
                    (true, "NIL") => Some(Untaxed::Nil),
                    (true, _) => Some(Untaxed::Exempt),
                },
                batch: batch.map(|b| (b, expiry.and_then(|e| e.parse().ok()))),
                is_charge: r.get(14)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// One whole month, or a whole quarter. Only a regular GST business files these.
    fn return_period(&self, from: Date, to: Date) -> Result<String> {
        let c = self.context()?;
        let us = crate::setup::business(&self.conn, &c)?;
        if us.registration != Registration::Regular.as_str() || us.gstin.is_empty() {
            return Err(Error::Required("gstin"));
        }
        let next = |d: Date| d.month_end().add_days(1);
        let month = from == from.month_start() && to == from.month_end();
        let quarter = from == from.month_start()
            && from.month() % 3 == 1
            && to == next(next(from)).month_end();
        if !(month || quarter) {
            return Err(Error::Invalid("period"));
        }
        Ok(us.gstin)
    }

    /// File for the "Upload JSON" page of GSTR-1, its totals and what is still missing.
    pub fn gstr1(&self, from: Date, to: Date) -> Result<GstFile> {
        self.may_look(Right::Gst)?;
        let gstin = self.return_period(from, to)?;
        let c = self.context()?;
        let (a, b) = (from.to_string(), to.to_string());
        let papers = self.papers(
            "d.org_id=?4 AND d.gst_registration_id=?1 AND d.doc_date BETWEEN ?2 AND ?3
             AND +d.doc_type IN ('tax_invoice','bill_of_supply','credit_note','sales_debit_note')",
            &[&c.registration, &a, &b, &c.org],
        )?;
        let series = self.number_ranges(from, to)?;
        let made = gstr1::build(&gstr1::Input {
            gstin: &gstin,
            period_end: to,
            large: self.gst_settings()?.over_5_crore,
            papers: &papers,
            series: &series,
        });
        let money = |v: Paise| Cell::Money(v);
        let rows = made.sections.iter().map(|s| Row {
            cells: vec![
                Cell::Label(format!("gstr1-{}", s.key)),
                Cell::Count(s.count),
                money(s.taxable),
                money(s.igst),
                money(s.cgst),
                money(s.sgst),
            ],
            id: None,
        });
        let summary = table(
            "gstr1",
            &gstin,
            (from, to),
            &[
                ("section", Kind::Label),
                ("rows", Kind::Count),
                ("taxable", Kind::Money),
                ("igst", Kind::Money),
                ("cgst", Kind::Money),
                ("sgst", Kind::Money),
            ],
            rows.collect(),
        );
        Ok(GstFile {
            name: format!("GSTR1_{gstin}_{:02}{}.json", to.month(), to.year()),
            json: made.json,
            series,
            summary,
            problems: made.problems,
        })
    }

    /// First and last number of every series in the period, and how many were cancelled.
    pub fn number_ranges(&self, from: Date, to: Date) -> Result<Vec<Series>> {
        let c = self.context()?;
        // Numbers have no gaps, so the first and last date of a series give its range.
        let mut st = self.conn.prepare_cached(
            "SELECT kind,number,cancelled FROM (
               SELECT CASE d.doc_type WHEN 'self_invoice' THEN 2 WHEN 'sales_debit_note' THEN 4 WHEN 'credit_note' THEN 5
                   WHEN 'delivery_challan' THEN 12 ELSE 1 END AS kind,
                 d.number AS number,s.cancelled_ms IS NOT NULL AS cancelled
               FROM documents d JOIN document_status s ON s.document_id=d.id
               WHERE d.org_id=?4 AND d.gst_registration_id=?1 AND d.doc_date BETWEEN ?2 AND ?3 AND +d.doc_type IN
                 ('tax_invoice','bill_of_supply','self_invoice','sales_debit_note','credit_note','delivery_challan')
               UNION ALL
               SELECT CASE WHEN p.side='supplier' THEN 7 WHEN p.direction='in' THEN 6 ELSE 8 END,p.number,s.cancelled_ms IS NOT NULL
               FROM payments p JOIN payment_status s ON s.payment_id=p.id
               WHERE p.org_id=?4 AND p.pay_date BETWEEN ?2 AND ?3 AND p.number<>'')",
        )?;
        let mut all = BTreeMap::<(i64, String), Vec<Number>>::new();
        let mut rows = st.query([&c.registration, &from.to_string(), &to.to_string(), &c.org])?;
        while let Some(r) = rows.next()? {
            let number: String = r.get(1)?;
            let (prefix, n) = number.rsplit_once('/').unwrap_or(("", &number));
            let n = n.parse().unwrap_or(0);
            all.entry((r.get(0)?, prefix.into()))
                .or_default()
                .push((n, number, r.get(2)?));
        }
        let range = |((kind, _), mut list): ((i64, String), Vec<Number>)| {
            list.sort();
            Series {
                kind,
                from: list.first().map(|l| l.1.clone()).unwrap_or_default(),
                to: list.last().map(|l| l.1.clone()).unwrap_or_default(),
                total: list.len() as i64,
                cancelled: list.iter().filter(|l| l.2).count() as i64,
            }
        };
        Ok(all.into_iter().map(range).collect())
    }

    /// Working for GSTR-3B. It is typed into the portal by hand, after comparing it with GSTR-2B.
    pub fn gstr3b(&self, from: Date, to: Date) -> Result<Report> {
        self.may_look(Right::Gst)?;
        let gstin = self.return_period(from, to)?;
        let c = self.context()?;
        let mut st = self.conn.prepare_cached(
            "WITH l AS MATERIALIZED (
               SELECT d.doc_type AS t,d.supply_reason AS why,coalesce(d.place_of_supply,'') AS place,d.buyer_gstin AS gstin,
                 d.credit_claimed AS claimed,x.exempt AS exempt,
                 CASE WHEN d.doc_type IN ('credit_note','purchase_return') THEN -1 ELSE 1 END AS sign,
                 i.taxable AS v,i.igst AS i,i.cgst AS c,i.sgst AS s,i.rate AS rate
               FROM documents d JOIN document_status st ON st.document_id=d.id
               JOIN (SELECT document_id,tax_category_code AS cat,rate_bp AS rate,taxable_paise AS taxable,igst_paise AS igst,cgst_paise AS cgst,sgst_paise AS sgst FROM document_items
                     UNION ALL SELECT document_id,tax_category_code,rate_bp,taxable_paise,igst_paise,cgst_paise,sgst_paise FROM document_charges) i ON i.document_id=d.id
               LEFT JOIN tax_categories x ON x.code=i.cat
               WHERE d.org_id=(SELECT org_id FROM gst_registrations WHERE id=?1) AND d.gst_registration_id=?1 AND d.doc_date BETWEEN ?2 AND ?3 AND st.cancelled_ms IS NULL
                 AND +d.doc_type IN ('tax_invoice','bill_of_supply','credit_note','sales_debit_note','purchase_invoice','purchase_return','self_invoice','reverse_charge'))
             SELECT part,place,sum(sign*v),sum(sign*i),sum(sign*c),sum(sign*s) FROM (
               SELECT CASE WHEN exempt=1 THEN '3b-3-exempt' WHEN why LIKE 'sez_%' OR why LIKE 'export_%' THEN '3b-2-zero-rated' ELSE '3b-1-taxable' END AS part,
                 '' AS place,* FROM l WHERE t IN ('tax_invoice','bill_of_supply','credit_note','sales_debit_note')
               UNION ALL SELECT '3b-4-reverse-charge','',* FROM l WHERE t IN ('self_invoice','reverse_charge')
               UNION ALL SELECT '3b-5-to-unregistered',place,* FROM l WHERE why='other_state' AND gstin='' AND exempt=0
                 AND t IN ('tax_invoice','credit_note','sales_debit_note')
               UNION ALL SELECT '3b-6-credit-reverse','',* FROM l WHERE t IN ('self_invoice','reverse_charge') AND claimed=1
               UNION ALL SELECT '3b-7-credit-other','',* FROM l WHERE t='purchase_invoice' AND claimed=1 AND i+c+s<>0
               UNION ALL SELECT '3b-8-credit-back','',* FROM l WHERE t='purchase_return' AND claimed=1 AND i+c+s<>0
               UNION ALL SELECT '3b-9-exempt-in','',* FROM l WHERE t IN ('purchase_invoice','purchase_return') AND exempt=1)
             GROUP BY 1,2 ORDER BY 1,2",
        )?;
        let mut rows = st.query([&c.registration, &from.to_string(), &to.to_string()])?;
        let mut out = vec![];
        let (mut payable, mut credit) = ([0; 3], [0; 3]);
        while let Some(r) = rows.next()? {
            let part: String = r.get(0)?;
            let code: String = r.get(1)?;
            let taxes: [Paise; 3] = [r.get(3)?, r.get(4)?, r.get(5)?];
            let add_to = match part.as_str() {
                "3b-1-taxable" | "3b-2-zero-rated" | "3b-4-reverse-charge" => Some(&mut payable),
                "3b-6-credit-reverse" | "3b-7-credit-other" | "3b-8-credit-back" => {
                    Some(&mut credit)
                }
                _ => None,
            };
            if let Some(sum) = add_to {
                sum.iter_mut().zip(taxes).for_each(|(s, t)| *s += t);
            }
            out.push(tax_row(
                &part,
                state(&code).map_or("", |s| s.1.as_str()),
                Cell::Money(r.get(2)?),
                taxes,
            ));
        }
        out.push(tax_row("3b-tax", "", Cell::Empty, payable));
        out.push(tax_row("3b-credit", "", Cell::Empty, credit));
        let columns = [
            ("section", Kind::Label),
            ("place", Kind::Text),
            ("taxable", Kind::Money),
            ("igst", Kind::Money),
            ("cgst", Kind::Money),
            ("sgst", Kind::Money),
        ];
        Ok(table("gstr3b", &gstin, (from, to), &columns, out))
    }

    pub fn gst_returns(&self, limit: u32) -> Result<Vec<ReturnRow>> {
        let c = self.context()?;
        let mut st = self.conn.prepare_cached(
            "SELECT form,period_from,period_to,file_made_ms,ack_number,filed_on FROM gst_returns
             WHERE gst_registration_id=?1 ORDER BY period_to DESC,form LIMIT ?2",
        )?;
        let rows = st.query_map(params![c.registration, limit], |r| {
            let filed: Option<String> = r.get(5)?;
            Ok(ReturnRow {
                form: r.get(0)?,
                from: date_col(r, 1)?,
                to: date_col(r, 2)?,
                file_made_ms: r.get(3)?,
                ack_number: r.get(4)?,
                filed_on: filed.and_then(|d| d.parse().ok()),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Remembers that the file was made. This does not mean that it was filed.
    pub fn return_file_made(&mut self, form: &str, from: Date, to: Date) -> Result<()> {
        self.put_return(form, from, to, None)
    }

    /// The user has filed on the portal and types in the acknowledgement number (ARN).
    pub fn return_filed(
        &mut self,
        form: &str,
        from: Date,
        to: Date,
        ack: &str,
        on: Date,
    ) -> Result<()> {
        let ack: String = ack.chars().filter(|c| !c.is_whitespace()).collect();
        let ok = (10..=20).contains(&ack.len()) && ack.bytes().all(|b| b.is_ascii_alphanumeric());
        if !ok {
            return Err(Error::Invalid("ack_number"));
        }
        if on < to || on > self.today() {
            return Err(Error::Invalid("date"));
        }
        self.put_return(form, from, to, Some((ack.to_uppercase(), on)))
    }

    fn put_return(
        &mut self,
        form: &str,
        from: Date,
        to: Date,
        filed: Option<(String, Date)>,
    ) -> Result<()> {
        self.return_period(from, to)?;
        if !["gstr1", "gstr3b"].contains(&form) {
            return Err(Error::Invalid("form"));
        }
        self.action(|a| {
            let made = filed.is_none().then_some(a.now);
            let (ack, on) = filed.clone().map_or((String::new(), None), |(k, d)| (k, Some(d.to_string())));
            a.tx.execute(
                "INSERT INTO gst_returns VALUES (?1,?2,?3,?4,?5,?6,?7,?8)
                 ON CONFLICT (gst_registration_id,form,period_from,period_to) DO UPDATE SET
                   file_made_ms=coalesce(excluded.file_made_ms,file_made_ms),
                   ack_number=CASE excluded.ack_number WHEN '' THEN ack_number ELSE excluded.ack_number END,
                   filed_on=coalesce(excluded.filed_on,filed_on),updated_ms=excluded.updated_ms",
                params![a.ctx.registration, form, from.to_string(), to.to_string(), made, ack, on, a.now],
            )?;
            let after = serde_json::json!({ "form": form, "from": from.to_string(), "to": to.to_string(), "ack_number": ack, "filed_on": on });
            let kind = if filed.is_some() { "return.filed" } else { "return.file_made" };
            a.record(kind, &format!("{form} {to}"), Change { after, ..Default::default() })
        })
    }
}

fn tax_row(part: &str, place: &str, taxable: Cell, [igst, cgst, sgst]: [Paise; 3]) -> Row {
    Row {
        cells: vec![
            Cell::Label(part.into()),
            Cell::Text(place.into()),
            taxable,
            Cell::Money(igst),
            Cell::Money(cgst),
            Cell::Money(sgst),
        ],
        id: None,
    }
}

fn table(
    key: &'static str,
    gstin: &str,
    period: (Date, Date),
    columns: &[(&'static str, Kind)],
    rows: Vec<Row>,
) -> Report {
    Report {
        key,
        heading: vec![gstin.into()],
        period: Some(period),
        columns: columns
            .iter()
            .map(|&(key, kind)| Column { key, kind })
            .collect(),
        rows,
        totals: vec![],
        previous: vec![],
        link: "",
    }
}
