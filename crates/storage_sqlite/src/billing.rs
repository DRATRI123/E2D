//! Making a document: prices, tax, number, stock, ledger and links in one transaction.
use crate::catalog::{ProductRow, above_mrp, tax_rate};
use crate::db::{Action, Change, rows_json};
use crate::journal::Source;
use crate::links::rank;
use crate::money::PaymentInput;
use crate::settings::DocSettings;
use crate::setup::{Business, business, clean, clean_lines};
use crate::stock::Movement;
use crate::{BillDetail, Error, Result, Store};
use bos_compliance_in::{Decision, Registration, Sale, SupplyReason, Treatment, decide, state};
use bos_documents::{Contact, DocType, Extras, number};
use bos_domain::*;
use bos_ledger::{Account, Amounts, cost_of_sale, sale, transfer};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BillLineInput {
    pub product_id: String,
    pub qty_e3: i64,
    pub free_qty_e3: i64,
    pub unit_price_e4: i64,
    pub price_includes_tax: bool,
    pub discount: Discount,
    /// Line of the quotation, order or challan that this line comes from.
    pub source_item_id: Option<String>,
}

/// Shipping, packing and similar.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ChargeLine {
    pub name: String,
    pub amount_paise: Paise,
    pub includes_tax: bool,
    /// Empty uses the highest rate on the bill, as for the main goods.
    pub tax_category: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BillInput {
    /// From `new_id`. Sending the same id twice makes one bill.
    pub id: String,
    /// `TaxInvoice` means "a bill": it becomes a bill of supply by itself when no tax applies.
    pub doc_type: DocType,
    /// None is a walk-in customer.
    pub party_id: Option<String>,
    pub lines: Vec<BillLineInput>,
    pub charges: Vec<ChargeLine>,
    pub discount: Discount,
    pub notes: String,
    /// None uses the terms from the settings.
    pub terms: Option<String>,
    /// Last day to pay, or the day until which an offer is valid.
    pub due_date: Option<Date>,
    /// Another place of supply than the customer's state.
    pub place_of_supply: Option<String>,
    /// SEZ and export only: charge IGST.
    pub zero_rated_with_tax: bool,
    /// Document this one is made from.
    pub source_id: Option<String>,
    /// Reason for selling more than the recorded stock, when the user allowed it.
    pub oversell_reason: Option<String>,
    /// Money taken together with the bill. Several rows for split payment.
    pub payments: Vec<PaymentInput>,
    /// Part of the customer's advance to use for this bill.
    pub use_credit_paise: Paise,
}

impl Default for BillInput {
    fn default() -> Self {
        Self {
            id: String::new(),
            doc_type: DocType::TaxInvoice,
            party_id: None,
            lines: vec![],
            charges: vec![],
            discount: Discount::None,
            notes: String::new(),
            terms: None,
            due_date: None,
            place_of_supply: None,
            zero_rated_with_tax: false,
            source_id: None,
            oversell_reason: None,
            payments: vec![],
            use_credit_paise: 0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct BillPreview {
    pub calc: InvoiceCalc,
    pub reason: SupplyReason,
    pub doc_type: DocType,
    /// Names of items that are not in stock in this quantity.
    pub short: Vec<String>,
    /// Names of items sold for less than their purchase price.
    pub below_cost: Vec<String>,
}

/// A bill with prices, tax rates and document type worked out, before anything is saved.
struct Prepared {
    products: Vec<ProductRow>,
    rates: Vec<i64>,
    charges: Vec<(ChargeLine, i64)>,
    calc: InvoiceCalc,
    decision: Decision,
    doc_type: DocType,
    seller: Business,
    buyer: Contact,
    settings: DocSettings,
    due_date: Option<Date>,
}

/// The fields of a new row in `documents`.
pub(crate) struct Header<'a> {
    pub id: &'a str,
    pub doc_type: DocType,
    pub party: Option<&'a str>,
    pub registration: &'a str,
    pub seller: &'a Contact,
    pub buyer: &'a Contact,
    pub place_of_supply: Option<&'a str>,
    pub supply: &'a str,
    pub reason: &'a str,
    pub discount: Paise,
    pub amounts: Amounts,
    pub notes: String,
    pub terms: String,
    pub due_date: Option<Date>,
    pub source: Option<&'a str>,
    pub extras: Extras,
}

/// The fields of a new row in `document_items`.
pub(crate) struct Item<'a> {
    pub document: &'a str,
    pub line_no: usize,
    pub product: &'a str,
    pub name: &'a str,
    pub name_alt: &'a str,
    pub hsn: &'a str,
    pub unit: &'a str,
    pub tax_category: &'a str,
    pub qty: i64,
    pub free_qty: i64,
    pub unit_price: i64,
    pub includes_tax: bool,
    pub rate: i64,
    pub gross: Paise,
    pub line_discount: Paise,
    pub invoice_discount: Paise,
    pub tax: Tax,
    pub cost: Paise,
    pub restocked: bool,
}

pub(crate) fn seller_contact(b: &Business) -> Contact {
    Contact {
        name: b.name.clone(),
        name_alt: b.name_alt.clone(),
        address: b.address.clone(),
        phone: b.phone.clone(),
        gstin: b.gstin.clone(),
        state_code: b.state_code.clone().unwrap_or_default(),
    }
}

fn prepare(s: &Store, bill: &BillInput) -> Result<Prepared> {
    if !(bill.doc_type.is_bill() || bill.doc_type.converts()) {
        return Err(Error::Invalid("document_type"));
    }
    let today = s.today();
    let seller = business(&s.conn, &s.context()?)?;
    let settings = s.doc_settings()?;
    let registration =
        Registration::parse(&seller.registration).ok_or(Error::Invalid("registration"))?;
    let (mut treatment, mut credit_days) = (Treatment::Normal, None);
    let buyer = match &bill.party_id {
        None => Contact::default(),
        Some(id) => {
            let p = s.party(id)?.party;
            treatment = Treatment::parse(&p.gst_treatment).unwrap_or_default();
            credit_days = p.credit_days;
            Contact {
                name: p.name,
                name_alt: p.name_alt,
                address: p.address,
                phone: p.phone,
                gstin: p.gstin,
                state_code: p.state_code.unwrap_or_default(),
            }
        }
    };
    if let Some(p) = &bill.place_of_supply
        && state(p).is_none()
    {
        return Err(Error::Invalid("state"));
    }
    if bill.due_date.is_some_and(|d| d < today) {
        return Err(Error::Invalid("due_date"));
    }
    let regular = registration == Registration::Regular;
    let charged = |rate| if regular { rate } else { 0 };
    let (mut products, mut rates, mut lines) = (vec![], vec![], vec![]);
    let mut all_exempt = !bill.lines.is_empty();
    for l in &bill.lines {
        let p = s.product(&l.product_id)?;
        let (rate, exempt) = tax_rate(&s.conn, &p.tax_category, today)?;
        all_exempt &= exempt;
        let rate = charged(rate);
        if above_mrp(l.unit_price_e4, l.price_includes_tax, rate, p.mrp_paise) {
            return Err(Error::AboveMrp(p.name));
        }
        lines.push(LineInput {
            qty: Qty(l.qty_e3),
            free_qty: Qty(l.free_qty_e3),
            unit_price: Price(l.unit_price_e4),
            price_includes_tax: l.price_includes_tax,
            discount: l.discount,
            rate: RateBp(rate),
        });
        rates.push(rate);
        products.push(p);
    }
    // Without its own category a charge follows the goods with the highest rate.
    let main = (0..rates.len()).max_by_key(|&i| rates[i]);
    let mut charges = vec![];
    for c in &bill.charges {
        let name = clean(&c.name);
        if name.is_empty() {
            return Err(Error::Required("charge_name"));
        }
        let category = match (c.tax_category.is_empty(), main) {
            (true, Some(i)) => products[i].tax_category.clone(),
            _ => c.tax_category.clone(),
        };
        let (rate, exempt) = tax_rate(&s.conn, &category, today)?;
        all_exempt &= exempt;
        let line = ChargeLine {
            name,
            tax_category: category,
            ..c.clone()
        };
        charges.push((line, charged(rate)));
    }
    let buyer_state = (!buyer.state_code.is_empty()).then_some(buyer.state_code.as_str());
    let decision = decide(Sale {
        registration,
        seller_state: seller.state_code.as_deref(),
        buyer_state: bill.place_of_supply.as_deref().or(buyer_state),
        all_exempt,
        treatment,
        with_tax: bill.zero_rated_with_tax,
    })?;
    let without_tax = matches!(
        decision.reason,
        SupplyReason::SezWithoutTax | SupplyReason::ExportWithoutTax
    );
    if without_tax && seller.lut.is_empty() && bill.doc_type.is_bill() {
        return Err(Error::Required("lut"));
    }
    let calc = calculate(&InvoiceInput {
        lines,
        charges: charges
            .iter()
            .map(|(c, rate)| ChargeInput {
                amount: c.amount_paise,
                includes_tax: c.includes_tax,
                rate: RateBp(*rate),
            })
            .collect(),
        discount: bill.discount,
        supply: decision.supply,
        round_to_rupee: true,
    })?;
    let doc_type = match bill.doc_type {
        t if !t.is_bill() => t,
        _ if decision.bill_of_supply => DocType::BillOfSupply,
        _ => DocType::TaxInvoice,
    };
    let usual = credit_days
        .or(settings.due_days)
        .filter(|_| bill.party_id.is_some() && doc_type.is_bill());
    Ok(Prepared {
        products,
        rates,
        charges,
        calc,
        decision,
        doc_type,
        seller,
        buyer,
        settings,
        due_date: bill.due_date.or(usual.map(|n| today.add_days(n))),
    })
}

/// The plain name of a unit enum value, as it is stored.
fn tag<T: Serialize>(v: &T) -> Result<String> {
    Ok(serde_json::to_value(v)?
        .as_str()
        .unwrap_or_default()
        .to_string())
}

impl Store {
    /// Totals while the user is typing. Saves nothing.
    pub fn preview_bill(&self, bill: &BillInput) -> Result<BillPreview> {
        let p = prepare(self, bill)?;
        let moves_stock = !p.doc_type.is_offer();
        let (mut short, mut below_cost): (Vec<String>, Vec<String>) = (vec![], vec![]);
        for (i, prod) in p.products.iter().enumerate() {
            // Goods on a challan have left the shelf already.
            let wanted: i64 = (0..p.products.len())
                .filter(|&j| p.products[j].id == prod.id)
                .filter(|&j| !self.is_challan_line(&bill.lines[j]))
                .map(|j| p.calc.lines[j].stock_qty.0)
                .sum();
            let first = p.products[..i].iter().all(|q| q.id != prod.id);
            if moves_stock && first && prod.track_stock && wanted > prod.stock_e3 {
                short.push(prod.name.clone());
            }
            let line = &p.calc.lines[i];
            let cost = amount(line.stock_qty, Price(prod.purchase_price_e4));
            if line.tax.taxable < cost && !below_cost.contains(&prod.name) {
                below_cost.push(prod.name.clone());
            }
        }
        Ok(BillPreview {
            calc: p.calc,
            reason: p.decision.reason,
            doc_type: p.doc_type,
            short,
            below_cost,
        })
    }

    fn is_challan_line(&self, l: &BillLineInput) -> bool {
        let Some(item) = &l.source_item_id else {
            return false;
        };
        self.conn
            .query_row(
                "SELECT d.doc_type FROM document_items i JOIN documents d ON d.id=i.document_id WHERE i.id=?1",
                [item],
                |r| r.get::<_, String>(0),
            )
            .is_ok_and(|t| t == DocType::DeliveryChallan.as_str())
    }

    /// Makes the document final: number, stock, ledger, payments, change log and outbox
    /// are written together or not at all.
    pub fn finalize_bill(&mut self, bill: &BillInput) -> Result<BillDetail> {
        if self.document_exists(&bill.id)? {
            return self.bill(&bill.id);
        }
        let p = prepare(self, bill)?;
        self.action(|a| a.save_bill(bill, &p))?;
        self.bill(&bill.id)
    }

    pub(crate) fn document_exists(&self, id: &str) -> Result<bool> {
        Ok(self
            .conn
            .query_row("SELECT count(*) FROM documents WHERE id=?1", [id], |r| {
                Ok(r.get::<_, i64>(0)? > 0)
            })?)
    }
}

impl Action<'_> {
    /// Takes the next number of this phone's series, inside the open transaction.
    pub(crate) fn next_number(&self, t: DocType) -> Result<String> {
        let key = params![
            self.ctx.registration,
            self.ctx.device,
            t.as_str(),
            self.today.fy_label()
        ];
        let last: Option<(i64, String)> = self
            .tx
            .query_row(
                "SELECT last_number,last_date FROM number_series
                 WHERE gst_registration_id=?1 AND device_id=?2 AND doc_type=?3 AND fy=?4",
                key,
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        // A clock set back into an old year would restart an old series; the newest bill tells.
        let newest: Option<String> = self.tx.query_row(
            "SELECT max(last_date) FROM number_series WHERE device_id=?1",
            [&self.ctx.device],
            |r| r.get(0),
        )?;
        if let Some(d) = newest.and_then(|d| d.parse::<Date>().ok())
            && self.today < d
        {
            return Err(Error::DateBeforeLastBill(d));
        }
        let n = last.map_or(0, |l| l.0) + 1;
        let text = number(&self.ctx.series, t, self.today, n)?;
        self.tx.execute(
            "INSERT INTO number_series VALUES (?1,?2,?3,?4,?5,?6,?7)
             ON CONFLICT (gst_registration_id,device_id,doc_type,fy)
             DO UPDATE SET last_number=excluded.last_number,last_date=excluded.last_date",
            params![
                self.ctx.org,
                self.ctx.registration,
                self.ctx.device,
                t.as_str(),
                self.today.fy_label(),
                n,
                self.today.to_string()
            ],
        )?;
        Ok(text)
    }

    /// Writes the document row with its number, and an empty status row.
    pub(crate) fn insert_document(&self, h: &Header) -> Result<String> {
        let number = self.next_number(h.doc_type)?;
        let a = &h.amounts;
        self.tx.prepare_cached(
            "INSERT INTO documents (id,org_id,branch_id,gst_registration_id,device_id,user_id,doc_type,number,
               fy,doc_date,party_id,registration_type,seller_json,buyer_json,buyer_name,buyer_gstin,
               place_of_supply,supply,supply_reason,discount_paise,taxable_paise,cgst_paise,sgst_paise,igst_paise,
               round_off_paise,payable_paise,notes,created_ms,due_date,terms,source_document_id,print_json)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,
               ?25,?26,?27,?28,?29,?30,?31,?32)",
        )?
        .execute(params![
            h.id, self.ctx.org, self.ctx.branch, self.ctx.registration, self.ctx.device, self.ctx.user,
            h.doc_type.as_str(), number, self.today.fy_label(), self.today.to_string(), h.party,
            h.registration, serde_json::to_string(h.seller)?, serde_json::to_string(h.buyer)?, h.buyer.name,
            h.buyer.gstin, h.place_of_supply, h.supply, h.reason, h.discount, a.items + a.charges, a.cgst,
            a.sgst, a.igst, a.round_off, a.payable, h.notes, self.now, h.due_date.map(|d| d.to_string()),
            h.terms, h.source, serde_json::to_string(&h.extras)?
        ])?;
        self.tx.execute(
            "INSERT INTO document_status (document_id) VALUES (?1)",
            [h.id],
        )?;
        Ok(number)
    }

    /// Writes one line and returns its id.
    pub(crate) fn insert_item(&self, i: &Item) -> Result<String> {
        let id = self.id();
        self.tx.prepare_cached(
            "INSERT INTO document_items (id,document_id,line_no,product_id,name,name_alt,hsn,unit,
               tax_category_code,qty_e3,free_qty_e3,unit_price_e4,price_includes_tax,rate_bp,gross_paise,
               line_discount_paise,invoice_discount_paise,taxable_paise,cgst_paise,sgst_paise,igst_paise,
               cost_paise,restocked)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23)",
        )?
        .execute(params![
            id, i.document, i.line_no as i64, i.product, i.name, i.name_alt, i.hsn, i.unit, i.tax_category,
            i.qty, i.free_qty, i.unit_price, i.includes_tax, i.rate, i.gross, i.line_discount,
            i.invoice_discount, i.tax.taxable, i.tax.cgst, i.tax.sgst, i.tax.igst, i.cost, i.restocked
        ])?;
        Ok(id)
    }

    fn insert_charge(
        &self,
        document: &str,
        n: usize,
        c: &ChargeLine,
        rate: i64,
        t: &Tax,
    ) -> Result<()> {
        self.tx.execute(
            "INSERT INTO document_charges VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
            params![
                document,
                n as i64,
                c.name,
                c.tax_category,
                c.amount_paise,
                c.includes_tax,
                rate,
                t.taxable,
                t.cgst,
                t.sgst,
                t.igst
            ],
        )?;
        Ok(())
    }

    fn save_bill(&self, bill: &BillInput, p: &Prepared) -> Result<()> {
        let (c, t, party) = (&p.calc, p.doc_type, bill.party_id.as_deref());
        if !t.is_bill() && !(bill.payments.is_empty() && bill.use_credit_paise == 0) {
            return Err(Error::Invalid("payment"));
        }
        self.check_source(bill)?;
        let paid =
            bill.payments.iter().map(|p| p.amount_paise).sum::<Paise>() + bill.use_credit_paise;
        let s = &p.settings;
        let extras = Extras {
            bank: s.bank.clone(),
            upi_id: s.upi_id.clone(),
            upi_name: s.upi_name.clone(),
            logo: s.logo.clone(),
            signature: s.signature.clone(),
            earlier_due: match party {
                Some(id) if s.show_earlier_due && t.is_bill() => {
                    let m = self.party_money(id)?;
                    Some(m.due_paise - m.advance_paise)
                }
                _ => None,
            },
            paid,
        };
        self.insert_document(&Header {
            id: &bill.id,
            doc_type: t,
            party,
            registration: &p.seller.registration,
            seller: &seller_contact(&p.seller),
            buyer: &p.buyer,
            place_of_supply: p.decision.place_of_supply.as_deref(),
            supply: &tag(&p.decision.supply)?,
            reason: &tag(&p.decision.reason)?,
            discount: c.discount_total,
            amounts: c.into(),
            notes: clean_lines(&bill.notes),
            terms: clean_lines(bill.terms.as_ref().unwrap_or(&s.terms)),
            due_date: p.due_date,
            source: bill.source_id.as_deref(),
            extras,
        })?;
        let oversell = bill
            .oversell_reason
            .as_deref()
            .map(clean)
            .filter(|r| !r.is_empty());
        let reason = oversell.as_deref().unwrap_or("");
        // Cost of goods that leave the shelf now, and of goods that left on a challan before.
        let (mut cost, mut challan_cost) = (0, 0);
        for (i, ((l, k), prod)) in bill.lines.iter().zip(&c.lines).zip(&p.products).enumerate() {
            let source = match &l.source_item_id {
                Some(id) => Some(self.source_line(id, prod, k.stock_qty.0, t)?),
                None => None,
            };
            let on_challan = source.as_ref().is_some_and(|s| s.challan);
            let mut line_cost = 0;
            if on_challan {
                line_cost = source.as_ref().map_or(0, |s| s.cost);
                challan_cost += line_cost;
            } else if prod.track_stock && !t.is_offer() {
                let m = Movement {
                    kind: if t.is_bill() { "sale" } else { "challan_out" },
                    product: &prod.id,
                    document: Some(&bill.id),
                    reason,
                };
                line_cost = self.issue(
                    m,
                    k.stock_qty,
                    Price(prod.purchase_price_e4),
                    oversell.is_some(),
                    &prod.name,
                )?;
                cost += line_cost;
            }
            let item = self.insert_item(&Item {
                document: &bill.id,
                line_no: i + 1,
                product: &prod.id,
                name: &prod.name,
                name_alt: &prod.name_alt,
                hsn: &prod.hsn,
                unit: &prod.unit,
                tax_category: &prod.tax_category,
                qty: l.qty_e3,
                free_qty: l.free_qty_e3,
                unit_price: l.unit_price_e4,
                includes_tax: l.price_includes_tax,
                rate: p.rates[i],
                gross: k.gross,
                line_discount: k.line_discount,
                invoice_discount: k.invoice_discount,
                tax: k.tax,
                cost: line_cost,
                restocked: true,
            })?;
            if let (Some(s), Some(from)) = (&source, &l.source_item_id)
                && s.qty > 0
            {
                self.link(from, &item, "converted", s.qty)?;
                self.sync_reservation(from)?;
            }
            if t == DocType::SalesOrder {
                self.sync_reservation(&item)?;
            }
        }
        for (i, ((line, rate), tax)) in p.charges.iter().zip(&c.charges).enumerate() {
            self.insert_charge(&bill.id, i + 1, line, *rate, tax)?;
        }
        let source = || Source {
            kind: "document",
            id: &bill.id,
            party,
            reverses: None,
        };
        if t.is_bill() {
            self.post(&sale(&c.into())?, source())?;
            self.post(&cost_of_sale(cost)?, source())?;
            self.post(
                &transfer(Account::CostOfGoods, Account::GoodsOnChallan, challan_cost)?,
                source(),
            )?;
        } else if t == DocType::DeliveryChallan {
            self.post(
                &transfer(Account::GoodsOnChallan, Account::Inventory, cost)?,
                source(),
            )?;
        }
        self.tx
            .execute("DELETE FROM drafts WHERE id=?1", [&bill.id])?;
        let after = self.document_json(&bill.id, "document")?;
        self.record(
            "document.finalized",
            &bill.id,
            Change {
                after,
                reason,
                ..Default::default()
            },
        )?;
        if bill.use_credit_paise != 0 {
            self.use_credit(&bill.id, bill.use_credit_paise)?;
        }
        for pay in &bill.payments {
            self.pay(&bill.id, pay)?;
        }
        Ok(())
    }

    /// A document can only follow an earlier kind for the same customer.
    fn check_source(&self, bill: &BillInput) -> Result<()> {
        let Some(id) = &bill.source_id else {
            return if bill.lines.iter().any(|l| l.source_item_id.is_some()) {
                Err(Error::Required("source"))
            } else {
                Ok(())
            };
        };
        let s = self.head_here(id)?;
        if s.cancelled || s.closed {
            return Err(Error::NotOpen(s.number));
        }
        if !s.doc_type.converts() || rank(s.doc_type) >= rank(bill.doc_type) {
            return Err(Error::Invalid("document_type"));
        }
        for l in &bill.lines {
            if let Some(item) = &l.source_item_id {
                let of: Option<String> = self
                    .tx
                    .query_row(
                        "SELECT document_id FROM document_items WHERE id=?1",
                        [item],
                        |r| r.get(0),
                    )
                    .optional()?;
                if of.as_ref() != Some(id) {
                    return Err(Error::NotFound("item"));
                }
            }
        }
        Ok(())
    }

    /// Everything that belongs to one document, for the change log.
    pub(crate) fn document_json(&self, id: &str, source: &str) -> Result<Value> {
        let rows = |table, column| rows_json(&self.tx, table, column, id);
        Ok(json!({
            "documents": rows("documents", "id")?,
            "document_items": rows("document_items", "document_id")?,
            "document_charges": rows("document_charges", "document_id")?,
            "document_status": rows("document_status", "document_id")?,
            "document_links": self.links_json(id)?,
            "inventory_movements": rows("inventory_movements", "document_id")?,
            "journal": self.journal_json(source, id)?,
        }))
    }

    /// Entries of one source with their lines.
    pub(crate) fn journal_json(&self, source: &str, id: &str) -> Result<Value> {
        let mut st = self.tx.prepare_cached(
            "SELECT id FROM journal_entries WHERE source_type=?1 AND source_id=?2 ORDER BY id",
        )?;
        let ids = st
            .query_map([source, id], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        ids.iter()
            .map(|e| {
                Ok(json!({
                    "entry": rows_json(&self.tx, "journal_entries", "id", e)?[0],
                    "lines": rows_json(&self.tx, "journal_lines", "entry_id", e)?,
                }))
            })
            .collect()
    }
}
