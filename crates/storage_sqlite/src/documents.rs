//! Reading stored documents: lists, details and the model for printing.
use crate::links::rank;
use crate::{Error, Result, Store};
use bos_compliance_in::Registration;
use bos_documents::{
    DocStatus, DocType, Extras, PrintBill, PrintCharge, PrintLine, PrintTax, Progress, Side, status,
};
use bos_domain::*;
use bos_sync::access::Right;
use rusqlite::{Connection, OptionalExtension, params};

/// Lists that the user can open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Group {
    /// Tax invoices and bills of supply.
    #[default]
    Bills,
    /// Quotations, estimates and pro forma invoices.
    Offers,
    Orders,
    Challans,
    /// Credit and debit notes.
    Notes,
    PurchaseOrders,
    GoodsReceipts,
    /// Bills of suppliers.
    Purchases,
    PurchaseReturns,
    /// Own invoices and records for GST under reverse charge.
    ReverseCharge,
}

impl Group {
    fn types(self) -> &'static [DocType] {
        match self {
            Self::Bills => &[DocType::TaxInvoice, DocType::BillOfSupply],
            Self::Offers => &[DocType::Quotation, DocType::Estimate, DocType::ProForma],
            Self::Orders => &[DocType::SalesOrder],
            Self::Challans => &[DocType::DeliveryChallan],
            Self::Notes => &[DocType::CreditNote, DocType::SalesDebitNote],
            Self::PurchaseOrders => &[DocType::PurchaseOrder],
            Self::GoodsReceipts => &[DocType::GoodsReceipt],
            Self::Purchases => &[DocType::PurchaseInvoice],
            Self::PurchaseReturns => &[DocType::PurchaseReturn],
            Self::ReverseCharge => &[DocType::SelfInvoice, DocType::ReverseCharge],
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct BillFilter {
    pub group: Group,
    pub party: Option<String>,
    /// Part of the number or the customer name.
    pub query: String,
    /// Only bills with money due.
    pub unpaid: bool,
}

#[derive(Debug, Clone)]
pub struct BillRow {
    pub id: String,
    pub doc_type: DocType,
    pub number: String,
    pub date: Date,
    pub due_date: Option<Date>,
    /// The customer, or the supplier of a purchase.
    pub party_name: String,
    /// Number on the supplier's own paper.
    pub ref_number: String,
    pub payable_paise: Paise,
    /// Paid part of a bill, or used part of a credit note.
    pub paid_paise: Paise,
    pub status: DocStatus,
}

#[derive(Debug, Clone)]
pub struct PaymentRow {
    /// Payment, or the credit note or write-off that lowered the bill.
    pub id: String,
    pub kind: DocType,
    pub number: String,
    pub date: Date,
    pub method: String,
    pub amount_paise: Paise,
    pub reference: String,
}

/// An earlier or later document of the same sale.
#[derive(Debug, Clone)]
pub struct LinkedRow {
    pub id: String,
    pub doc_type: DocType,
    pub number: String,
    pub cancelled: bool,
    pub earlier: bool,
}

#[derive(Debug, Clone)]
pub struct BillDetail {
    pub row: BillRow,
    pub party_id: Option<String>,
    pub print: PrintBill,
    pub payments: Vec<PaymentRow>,
    pub linked: Vec<LinkedRow>,
    pub cancel_reason: String,
    /// Sale value without tax minus cost of the goods. None when it has no meaning.
    pub profit_paise: Option<Paise>,
    /// Kinds this document can be turned into now.
    pub next: Vec<DocType>,
}

const BILL_ROW: &str = "SELECT d.id,d.doc_type,d.number,d.doc_date,d.due_date,d.buyer_name,d.payable_paise,
    s.paid_paise,s.cancelled_ms IS NOT NULL,s.closed_ms IS NOT NULL,
    CASE WHEN d.doc_type IN ('quotation','estimate','pro_forma','sales_order','delivery_challan','purchase_order','goods_receipt') THEN
      (SELECT sum(qty_e3+free_qty_e3) FROM document_items i WHERE i.document_id=d.id) ELSE 0 END,
    CASE WHEN d.doc_type IN ('quotation','estimate','pro_forma','sales_order','delivery_challan','purchase_order','goods_receipt') THEN
      (SELECT coalesce(sum(l.qty_e3),0) FROM document_items i JOIN document_links l ON l.from_item_id=i.id
         JOIN document_items t ON t.id=l.to_item_id JOIN document_status ts ON ts.document_id=t.document_id
       WHERE i.document_id=d.id AND l.relation='converted' AND ts.cancelled_ms IS NULL) ELSE 0 END,
    (SELECT coalesce(sum(x.amount_paise),0) FROM settlements x
      WHERE x.debit_document_id=d.id AND x.credit_document_id IS NOT NULL),d.ref_number
    FROM documents d CROSS JOIN document_status s ON s.document_id=d.id";

pub(crate) fn date_col(r: &rusqlite::Row, i: usize) -> rusqlite::Result<Date> {
    let s: String = r.get(i)?;
    parse_date(&s, i)
}

fn parse_date(s: &str, i: usize) -> rusqlite::Result<Date> {
    s.parse().map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(i, rusqlite::types::Type::Text, Box::new(e))
    })
}

pub(crate) fn type_col(r: &rusqlite::Row, i: usize) -> rusqlite::Result<DocType> {
    DocType::parse(&r.get::<_, String>(i)?).ok_or(rusqlite::Error::InvalidQuery)
}

fn bill_row(r: &rusqlite::Row, today: Date) -> rusqlite::Result<BillRow> {
    let doc_type = type_col(r, 1)?;
    let due: Option<String> = r.get(4)?;
    let due_date = due.map(|d| parse_date(&d, 4)).transpose()?;
    let progress = Progress {
        cancelled: r.get(8)?,
        closed: r.get(9)?,
        payable: r.get(6)?,
        settled: r.get(7)?,
        due_date,
        quantity: r.get(10)?,
        converted: r.get(11)?,
        without_money: r.get(12)?,
    };
    Ok(BillRow {
        id: r.get(0)?,
        doc_type,
        number: r.get(2)?,
        date: date_col(r, 3)?,
        due_date,
        party_name: r.get(5)?,
        ref_number: r.get(13)?,
        payable_paise: progress.payable,
        paid_paise: progress.settled,
        status: status(doc_type, progress, today),
    })
}

impl Store {
    /// Newest first. `after` is the id of the last row of the previous page.
    pub fn bills(&self, f: &BillFilter, after: Option<&str>, limit: u32) -> Result<Vec<BillRow>> {
        let (c, today) = (self.context()?, self.today());
        let types: Vec<String> = f
            .group
            .types()
            .iter()
            .map(|t| format!("'{}'", t.as_str()))
            .collect();
        // Nearly all documents are bills, so reading them newest first beats any index.
        let plus = if f.group == Group::Bills { "+" } else { "" };
        let mut sql = format!(
            "{BILL_ROW} WHERE {plus}d.org_id=?1 AND {plus}d.doc_type IN ({}) AND d.id<coalesce(?2,'~') AND d.branch_id=?3",
            types.join(",")
        );
        // Every parameter is always used, so the count stays the same.
        sql += if f.party.is_some() {
            " AND d.party_id=?4"
        } else {
            " AND ?4 IS NULL"
        };
        let text = f.query.trim();
        sql += if text.is_empty() {
            " AND ?5=''"
        } else {
            " AND (instr(lower(d.number),lower(?5))>0 OR instr(lower(d.buyer_name),lower(?5))>0
               OR instr(lower(d.ref_number),lower(?5))>0)"
        };
        if f.unpaid {
            sql += " AND s.cancelled_ms IS NULL AND s.paid_paise<d.payable_paise";
        }
        sql += " ORDER BY d.id DESC LIMIT ?6";
        let mut st = self.conn.prepare_cached(&sql)?;
        let rows = st.query_map(params![c.org, after, c.branch, f.party, text, limit], |r| {
            bill_row(r, today)
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Unpaid bills of a customer or supplier, oldest first, for choosing what a payment is for.
    pub fn unpaid_bills(&self, side: Side, party: &str) -> Result<Vec<BillRow>> {
        let today = self.today();
        let types = match side {
            Side::Customer => "'tax_invoice','bill_of_supply','sales_debit_note','opening_due'",
            Side::Supplier => "'purchase_invoice','opening_payable'",
        };
        let mut st = self.conn.prepare_cached(&format!(
            "{BILL_ROW} WHERE d.party_id=?1 AND s.cancelled_ms IS NULL AND s.paid_paise<d.payable_paise
             AND d.doc_type IN ({types})
             ORDER BY d.doc_type NOT IN ('opening_due','opening_payable'),coalesce(d.ref_date,d.doc_date),d.id"
        ))?;
        let rows = st.query_map([party], |r| bill_row(r, today))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn bill(&self, id: &str) -> Result<BillDetail> {
        let (c, today) = (self.context()?, self.today());
        let row = self
            .conn
            .query_row(
                &format!("{BILL_ROW} WHERE d.id=?1 AND d.org_id=?2"),
                [id, &c.org],
                |r| bill_row(r, today),
            )
            .optional()?
            .ok_or(Error::NotFound("bill"))?;
        let (party_id, cancel_reason, closed): (Option<String>, String, bool) =
            self.conn.query_row(
                "SELECT d.party_id,s.cancel_reason,s.closed_ms IS NOT NULL FROM documents d
             JOIN document_status s ON s.document_id=d.id WHERE d.id=?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
        let t = row.doc_type;
        let cancelled = row.status == DocStatus::Cancelled;
        let mut print = print_bill(&self.conn, id, cancelled)?;
        if t.is_bill() && !cancelled {
            print.left = row.payable_paise - row.paid_paise;
        }
        let profit_paise = if t.is_bill() && self.context()?.access.has(Right::SeeCost) {
            let cost: i64 = self.conn.query_row(
                "SELECT coalesce(sum(cost_paise),0) FROM document_items WHERE document_id=?1",
                [id],
                |r| r.get(0),
            )?;
            Some(print.taxable - cost)
        } else {
            None
        };
        let open = matches!(
            row.status,
            DocStatus::Open | DocStatus::PartlyDone | DocStatus::Expired
        );
        let next = if t.converts() && open && !closed {
            let steps = match t.side() {
                Side::Customer => [
                    DocType::SalesOrder,
                    DocType::DeliveryChallan,
                    DocType::TaxInvoice,
                ],
                Side::Supplier => [
                    DocType::PurchaseOrder,
                    DocType::GoodsReceipt,
                    DocType::PurchaseInvoice,
                ],
            };
            steps.into_iter().filter(|n| rank(*n) > rank(t)).collect()
        } else {
            vec![]
        };
        Ok(BillDetail {
            payments: self.payments_of(id)?,
            linked: self.linked(id)?,
            row,
            party_id,
            print,
            cancel_reason,
            profit_paise,
            next,
        })
    }

    /// Everything that lowered the dues of a bill, or what a credit note was used for.
    fn payments_of(&self, id: &str) -> Result<Vec<PaymentRow>> {
        let mut st = self.conn.prepare_cached(
            "SELECT coalesce(p.id,d.id),CASE WHEN p.id IS NULL THEN d.doc_type WHEN p.direction='in' THEN 'receipt_voucher'
                    WHEN p.side='supplier' THEN 'payment_voucher' ELSE 'refund_voucher' END,
                    coalesce(p.number,d.number),coalesce(p.pay_date,d.doc_date),coalesce(p.method,''),s.amount_paise,
                    coalesce(p.reference,'')
             FROM settlements s
             LEFT JOIN payments p ON p.id=CASE WHEN s.debit_document_id=?1 THEN s.credit_payment_id ELSE s.debit_payment_id END
             LEFT JOIN documents d ON d.id=CASE WHEN s.debit_document_id=?1 THEN s.credit_document_id ELSE s.debit_document_id END
             WHERE (s.debit_document_id=?1 OR s.credit_document_id=?1) AND s.amount_paise>0
               AND NOT EXISTS (SELECT 1 FROM settlements r WHERE r.reverses_id=s.id) ORDER BY s.id",
        )?;
        let rows = st.query_map([id], |r| {
            Ok(PaymentRow {
                id: r.get(0)?,
                kind: type_col(r, 1)?,
                number: r.get(2)?,
                date: date_col(r, 3)?,
                method: r.get(4)?,
                amount_paise: r.get(5)?,
                reference: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    fn linked(&self, id: &str) -> Result<Vec<LinkedRow>> {
        let mut st = self.conn.prepare_cached(
            "SELECT d.id,d.doc_type,d.number,s.cancelled_ms IS NOT NULL,1 FROM documents me
               JOIN documents d ON d.id=me.source_document_id JOIN document_status s ON s.document_id=d.id WHERE me.id=?1
             UNION ALL
             SELECT d.id,d.doc_type,d.number,s.cancelled_ms IS NOT NULL,0 FROM documents d
               JOIN document_status s ON s.document_id=d.id WHERE d.source_document_id=?1 AND d.doc_type<>'write_off'",
        )?;
        let rows = st.query_map([id], |r| {
            Ok(LinkedRow {
                id: r.get(0)?,
                doc_type: type_col(r, 1)?,
                number: r.get(2)?,
                cancelled: r.get(3)?,
                earlier: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

/// Reads the printed document only from what was stored, never from today's product or party.
fn print_bill(conn: &Connection, id: &str, cancelled: bool) -> Result<PrintBill> {
    let mut lines: Vec<PrintLine> = vec![];
    let mut tax_rows: Vec<PrintTax> = vec![];
    let mut add_tax = |hsn: &str, rate_bp: i64, t: &Tax| match tax_rows
        .iter_mut()
        .find(|r| r.hsn == hsn && r.rate_bp == rate_bp)
    {
        Some(r) => {
            r.taxable += t.taxable;
            r.cgst += t.cgst;
            r.sgst += t.sgst;
            r.igst += t.igst;
        }
        None => tax_rows.push(PrintTax {
            hsn: hsn.into(),
            rate_bp,
            taxable: t.taxable,
            cgst: t.cgst,
            sgst: t.sgst,
            igst: t.igst,
        }),
    };
    let mut st = conn.prepare_cached(
        "SELECT name,name_alt,hsn,qty_e3,free_qty_e3,unit,unit_price_e4,
                line_discount_paise+invoice_discount_paise,rate_bp,taxable_paise,cgst_paise,sgst_paise,igst_paise,id,mrp_paise
         FROM document_items WHERE document_id=?1 ORDER BY line_no",
    )?;
    let mut rows = st.query([id])?;
    while let Some(r) = rows.next()? {
        let tax = Tax {
            taxable: r.get(9)?,
            cgst: r.get(10)?,
            sgst: r.get(11)?,
            igst: r.get(12)?,
        };
        let l = PrintLine {
            name: r.get(0)?,
            name_alt: r.get(1)?,
            hsn: r.get(2)?,
            qty: Qty(r.get(3)?),
            free_qty: Qty(r.get(4)?),
            unit: r.get(5)?,
            unit_price: r.get(6)?,
            discount: r.get(7)?,
            rate_bp: r.get(8)?,
            taxable: tax.taxable,
            total: tax.total(),
            details: line_details(conn, &r.get::<_, String>(13)?, r.get(14)?)?,
        };
        add_tax(&l.hsn, l.rate_bp, &tax);
        lines.push(l);
    }
    let mut charges = vec![];
    let mut st = conn.prepare_cached(
        "SELECT name,rate_bp,taxable_paise,cgst_paise,sgst_paise,igst_paise FROM document_charges
         WHERE document_id=?1 ORDER BY line_no",
    )?;
    let mut rows = st.query([id])?;
    while let Some(r) = rows.next()? {
        let tax = Tax {
            taxable: r.get(2)?,
            cgst: r.get(3)?,
            sgst: r.get(4)?,
            igst: r.get(5)?,
        };
        let rate_bp = r.get(1)?;
        add_tax("", rate_bp, &tax);
        charges.push(PrintCharge {
            name: r.get(0)?,
            rate_bp,
            taxable: tax.taxable,
            total: tax.total(),
        });
    }
    let (seller, buyer, extras): (String, String, String) = conn.query_row(
        "SELECT seller_json,buyer_json,print_json FROM documents WHERE id=?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let (seller, buyer) = (
        serde_json::from_str(&seller)?,
        serde_json::from_str(&buyer)?,
    );
    let extras: Extras = serde_json::from_str(&extras)?;
    let (mut details, irn, signed_qr) = bill_details(conn, id)?;
    details.splice(0..0, extras.facts.iter().cloned());
    Ok(conn.query_row(
        "SELECT d.number,d.doc_date,d.registration_type,coalesce(d.place_of_supply,''),d.supply,d.discount_paise,
                d.taxable_paise,d.cgst_paise,d.sgst_paise,d.igst_paise,d.round_off_paise,d.payable_paise,
                d.doc_type,d.supply_reason,d.due_date,d.notes,d.terms,coalesce(nullif(o.ref_number,''),o.number),coalesce(o.ref_date,o.doc_date)
         FROM documents d LEFT JOIN documents o ON o.id=d.source_document_id AND d.doc_type IN ('credit_note','sales_debit_note','purchase_return')
         WHERE d.id=?1",
        [id],
        |r| {
            let reason: String = r.get(13)?;
            let due: Option<String> = r.get(14)?;
            let original: Option<String> = r.get(17)?;
            Ok(PrintBill {
                doc_type: type_col(r, 12)?,
                composition: r.get::<_, String>(2)? == Registration::Composition.as_str(),
                number: r.get(0)?,
                date: date_col(r, 1)?,
                seller,
                buyer,
                place_of_supply: r.get(3)?,
                inter_state: r.get::<_, String>(4)? == "inter_state",
                zero_rated: if reason.starts_with("sez_") || reason.starts_with("export_") { reason } else { String::new() },
                due_date: due.map(|d| parse_date(&d, 14)).transpose()?,
                against: match original {
                    Some(n) => Some((n, date_col(r, 18)?)),
                    None => None,
                },
                lines,
                charges,
                tax_rows,
                discount_total: r.get(5)?,
                taxable: r.get(6)?,
                cgst: r.get(7)?,
                sgst: r.get(8)?,
                igst: r.get(9)?,
                round_off: r.get(10)?,
                payable: r.get(11)?,
                notes: r.get(15)?,
                terms: r.get(16)?,
                extras,
                left: 0,
                cancelled,
                details,
                irn,
                signed_qr,
            })
        },
    )?)
}

type Details = Vec<(String, String)>;

/// Batch, expiry, price on the pack and serial numbers of one line.
fn line_details(conn: &Connection, item: &str, mrp: Option<Paise>) -> Result<Details> {
    let mut out: Details = vec![];
    let mut add = |key: &str, value: String| {
        if !value.is_empty() {
            out.push((key.into(), value));
        }
    };
    let mut st = conn.prepare_cached(
        "SELECT batch_no,expires_on,qty_e3,count(*) OVER (),maker FROM item_batches WHERE item_id=?1 ORDER BY expires_on,batch_no",
    )?;
    let mut rows = st.query([item])?;
    while let Some(r) = rows.next()? {
        let (mut batch, count): (String, i64) = (r.get(0)?, r.get(3)?);
        if count > 1 {
            batch += &format!(" ({})", bos_domain::format::quantity(Qty(r.get(2)?)));
        }
        add("batch", batch);
        // Packs show month and year.
        let expiry: Option<String> = r.get(1)?;
        let day = expiry.map(|d| parse_date(&d, 1)).transpose()?;
        add(
            "expiry",
            day.map_or(String::new(), |d| format!("{:02}/{}", d.month(), d.year())),
        );
        add("maker", r.get(4)?);
    }
    add("mrp", mrp.map_or(String::new(), bos_domain::format::money));
    let mut st = conn.prepare_cached(
        "SELECT s.serial_no FROM item_serials i JOIN serials s ON s.id=i.serial_id WHERE i.item_id=?1 ORDER BY 1",
    )?;
    let serials = st.query_map([item], |r| r.get::<_, String>(0))?;
    add(
        "serial-no",
        serials.collect::<rusqlite::Result<Vec<_>>>()?.join(", "),
    );
    out.dedup();
    Ok(out)
}

/// What belongs to the whole paper: numbers of others, transport, e-invoice.
fn bill_details(conn: &Connection, id: &str) -> Result<(Details, Details, String)> {
    let (mut out, mut irn, mut qr): (Details, Details, String) = Default::default();
    let day = |d: Option<String>| {
        d.and_then(|d| d.parse::<Date>().ok())
            .map_or(String::new(), Date::indian)
    };
    let (number, date): (String, Option<String>) = conn.query_row(
        "SELECT ref_number,ref_date FROM documents WHERE id=?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if !number.is_empty() {
        let text = [number, day(date)].join("  ");
        out.push(("supplier-bill".into(), text.trim().into()));
    }
    let mut st = conn.prepare_cached(
        "SELECT kind,number,ack_number,number_date,valid_until,signed_qr FROM government_numbers
         WHERE document_id=?1 AND cancelled_ms IS NULL ORDER BY kind",
    )?;
    let mut rows = st.query([id])?;
    while let Some(r) = rows.next()? {
        let (kind, number, ack): (String, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?);
        let (made, until) = (day(r.get(3)?), day(r.get(4)?));
        if kind == "irn" {
            irn = vec![
                ("irn".into(), number),
                ("irn-ack".into(), format!("{ack}  {made}")),
            ];
            irn.retain(|x| !x.1.trim().is_empty());
            qr = r.get(5)?;
        } else {
            out.push((
                "eway-bill".into(),
                format!("{number}  {made}").trim().into(),
            ));
            if !until.is_empty() {
                out.push(("valid-until".into(), until));
            }
        }
    }
    let transport: Option<[Option<String>; 4]> = conn
        .query_row(
            "SELECT nullif(vehicle_no,''),nullif(transporter_name,''),nullif(transport_doc_no,''),ship_json
             FROM transport_details WHERE document_id=?1",
            [id],
            |r| Ok([r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?]),
        )
        .optional()?;
    if let Some([vehicle, name, paper, ship]) = transport {
        let named = [
            ("vehicle", vehicle),
            ("transporter", name),
            ("transport-paper", paper),
        ];
        out.extend(
            named
                .into_iter()
                .filter_map(|(k, v)| Some((k.to_string(), v?))),
        );
        if let Some(s) = ship.and_then(|s| serde_json::from_str::<crate::ShipTo>(&s).ok()) {
            let parts = [s.name, s.address.replace('\n', ", "), s.city, s.pin];
            let parts: Vec<_> = parts.into_iter().filter(|p| !p.is_empty()).collect();
            out.push(("ship-to".into(), parts.join(", ")));
        }
    }
    Ok((out, irn, qr))
}
