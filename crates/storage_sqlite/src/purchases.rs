//! Buying: order, goods receipt and the supplier's bill. A small shop enters only the bill.
//!
//! Goods that arrive go from `GoodsReceived` into stock. The supplier's bill fills
//! `GoodsReceived` again, so that account always shows goods that are here but not billed yet.
use crate::billing::{ChargeLine, party_contact, seller_contact, tag};
use crate::catalog::{ProductRow, tax_rate};
use crate::db::{Action, Change};
use crate::journal::Source;
use crate::money::PaymentInput;
use crate::rows::{BoughtHead, Header, Item};
use crate::setup::{Business, business, clean, clean_lines};
use crate::stock::{BatchInput, Movement, in_base};
use crate::{BillDetail, Error, Result, Store};
use bos_compliance_in::Registration;
use bos_documents::{Contact, DocType, Extras};
use bos_domain::*;
use bos_ledger::{Account, Bought, purchase, reverse_charge, stock_change, transfer};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

/// A supplier's printed total may be rounded in its own way, up to ten rupees.
const MAX_ROUND: Paise = 1_000;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PurchaseLine {
    pub product_id: String,
    /// Goods receipt: the pieces that arrived and are good.
    pub qty_e3: i64,
    pub free_qty_e3: i64,
    /// Another unit of the product, such as a box. Empty is the product's own unit.
    pub unit: String,
    pub unit_price_e4: i64,
    pub price_includes_tax: bool,
    pub discount: Discount,
    pub source_item_id: Option<String>,
    pub batch: BatchInput,
    pub serials: Vec<String>,
    /// Goods receipt: pieces that did not come, and pieces that were sent back at the door.
    pub short_e3: i64,
    pub damaged_e3: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PurchaseInput {
    pub id: String,
    /// Order, goods receipt or bill.
    pub doc_type: DocType,
    pub party_id: String,
    pub lines: Vec<PurchaseLine>,
    /// Freight, packing and similar: they become part of the cost of the goods.
    pub charges: Vec<ChargeLine>,
    pub discount: Discount,
    pub notes: String,
    pub terms: String,
    /// Number and date on the supplier's paper.
    pub ref_number: String,
    pub ref_date: Option<Date>,
    /// Day in the books. None is today.
    pub date: Option<Date>,
    /// Last day to pay, or the day on which ordered goods should come.
    pub due_date: Option<Date>,
    /// This business pays the GST to the government instead of the supplier.
    pub reverse_charge: bool,
    /// The supplier charged no GST, for example under the composition scheme.
    pub without_tax: bool,
    /// False when the GST of this bill may not be claimed.
    pub claim_credit: bool,
    /// Total printed on the supplier's bill. The difference to the lines is round-off.
    pub supplier_total: Option<Paise>,
    pub source_id: Option<String>,
    pub payments: Vec<PaymentInput>,
    /// Part of the money paid ahead to use for this bill.
    pub use_credit_paise: Paise,
}

impl Default for PurchaseInput {
    fn default() -> Self {
        Self {
            id: String::new(),
            doc_type: DocType::PurchaseInvoice,
            party_id: String::new(),
            lines: vec![],
            charges: vec![],
            discount: Discount::None,
            notes: String::new(),
            terms: String::new(),
            ref_number: String::new(),
            ref_date: None,
            date: None,
            due_date: None,
            reverse_charge: false,
            without_tax: false,
            claim_credit: true,
            supplier_total: None,
            source_id: None,
            payments: vec![],
            use_credit_paise: 0,
        }
    }
}

/// What does not match the order, the receipt or the last bill.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mismatch {
    /// More pieces than are open on the order or receipt.
    Quantity,
    /// Another price than on the order or receipt.
    Price,
    /// Dearer than the last time this product was bought.
    Dearer,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference {
    pub name: String,
    pub kind: Mismatch,
    /// Quantity in thousandths, or price in 1/10000 rupee.
    pub before: i64,
    pub now: i64,
}

#[derive(Debug, Clone)]
pub struct PurchasePreview {
    pub calc: InvoiceCalc,
    /// GST that this business pays itself.
    pub reverse_tax: Tax,
    /// GST that can be claimed back.
    pub claimable: Paise,
    pub differences: Vec<Difference>,
}

struct Prepared {
    products: Vec<ProductRow>,
    units: Vec<(String, i64)>,
    rates: Vec<i64>,
    charges: Vec<(ChargeLine, i64)>,
    calc: InvoiceCalc,
    /// The same lines with tax, when this business pays it.
    own: Option<InvoiceCalc>,
    supply: Supply,
    /// Cost of each line with its part of freight and of tax that cannot be claimed.
    costs: Vec<Paise>,
    claimed: bool,
    us: Business,
    supplier: Contact,
    date: Date,
    due_date: Option<Date>,
}

/// Shares `total` between the lines by value. All shares together equal the total.
fn spread(total: Paise, weights: &[Paise]) -> Vec<Paise> {
    let mut left = total;
    let mut weight: Paise = weights.iter().sum();
    weights
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let last = i + 1 == weights.len() || weight == *w;
            let part = if last {
                left
            } else {
                proportion(left, *w, weight.max(1))
            };
            left -= part;
            weight -= w;
            part
        })
        .collect()
}

fn tax_of(t: &Tax) -> Paise {
    t.cgst + t.sgst + t.igst
}

fn prepare(s: &Store, p: &PurchaseInput) -> Result<Prepared> {
    use DocType::*;
    if !matches!(p.doc_type, PurchaseOrder | GoodsReceipt | PurchaseInvoice) {
        return Err(Error::Invalid("document_type"));
    }
    let today = s.today();
    let date = p.date.unwrap_or(today);
    if date > today || p.ref_date.is_some_and(|d| d > date) {
        return Err(Error::Invalid("date"));
    }
    if p.doc_type == PurchaseOrder && date != today {
        return Err(Error::Invalid("date"));
    }
    if p.due_date.is_some_and(|d| d < p.ref_date.unwrap_or(date)) {
        return Err(Error::Invalid("due_date"));
    }
    let us = business(&s.conn, &s.context()?)?;
    let registration =
        Registration::parse(&us.registration).ok_or(Error::Invalid("registration"))?;
    if p.party_id.is_empty() {
        return Err(Error::Required("supplier"));
    }
    let party = s.party(&p.party_id)?.party;
    let credit_days = party.credit_days;
    let supplier = party_contact(party);
    if p.reverse_charge && registration == Registration::Unregistered {
        return Err(Error::Invalid("reverse_charge"));
    }
    let other_state = match &us.state_code {
        Some(own) => !supplier.state_code.is_empty() && *own != supplier.state_code,
        None => false,
    };
    let taxed = if other_state {
        Supply::InterState
    } else {
        Supply::IntraState
    };
    let supply = if p.reverse_charge || p.without_tax || supplier.gstin.is_empty() {
        Supply::Untaxed
    } else {
        taxed
    };
    // The rate that was valid on the day of the supplier's bill.
    let rate_day = p.ref_date.unwrap_or(date);
    let (mut products, mut units, mut rates, mut lines) = (vec![], vec![], vec![], vec![]);
    for l in &p.lines {
        let prod = s.product(&l.product_id)?;
        if prod.is_combo {
            return Err(Error::Invalid("parts"));
        }
        if l.short_e3 < 0 || l.damaged_e3 < 0 {
            return Err(Error::Invalid("quantity"));
        }
        let (rate, _) = tax_rate(&s.conn, &prod.tax_category, rate_day)?;
        units.push(s.unit(&prod, &l.unit)?);
        rates.push(rate);
        lines.push(LineInput {
            qty: Qty(l.qty_e3),
            free_qty: Qty(l.free_qty_e3),
            unit_price: Price(l.unit_price_e4),
            // Without tax on the bill there is nothing inside the price.
            price_includes_tax: l.price_includes_tax && supply != Supply::Untaxed,
            discount: l.discount,
            rate: RateBp(rate),
        });
        products.push(prod);
    }
    let main = (0..rates.len()).max_by_key(|&i| rates[i]);
    let mut charges = vec![];
    for c in &p.charges {
        let name = clean(&c.name);
        if name.is_empty() {
            return Err(Error::Required("charge_name"));
        }
        let category = match (c.tax_category.is_empty(), main) {
            (true, Some(i)) => products[i].tax_category.clone(),
            _ => c.tax_category.clone(),
        };
        let (rate, _) = tax_rate(&s.conn, &category, rate_day)?;
        let includes_tax = c.includes_tax && supply != Supply::Untaxed;
        charges.push((
            ChargeLine {
                name,
                tax_category: category,
                includes_tax,
                ..c.clone()
            },
            rate,
        ));
    }
    let input = InvoiceInput {
        lines,
        charges: charges
            .iter()
            .map(|(c, rate)| ChargeInput {
                amount: c.amount_paise,
                includes_tax: c.includes_tax,
                rate: RateBp(*rate),
            })
            .collect(),
        discount: p.discount,
        supply,
        round_to_rupee: p.supplier_total.is_none(),
    };
    let mut calc = calculate(&input)?;
    if let Some(printed) = p.supplier_total {
        let round = printed - calc.total;
        if round.abs() > MAX_ROUND || printed < 0 {
            return Err(Error::TotalDiffers(calc.total));
        }
        calc.round_off = round;
        calc.payable = printed;
    }
    let own = if p.reverse_charge {
        Some(calculate(&InvoiceInput {
            supply: taxed,
            round_to_rupee: false,
            ..input
        })?)
    } else {
        None
    };
    let claimed = p.claim_credit && registration == Registration::Regular;
    let kept = |t: &Tax| t.taxable + if claimed { 0 } else { tax_of(t) };
    let base: Vec<Paise> = calc.lines.iter().map(|l| kept(&l.tax)).collect();
    let extra = spread(calc.charges.iter().map(&kept).sum(), &base);
    let days = credit_days.filter(|_| p.doc_type == PurchaseInvoice);
    Ok(Prepared {
        products,
        units,
        rates,
        charges,
        costs: base.iter().zip(extra).map(|(b, e)| b + e).collect(),
        calc,
        own,
        supply,
        claimed,
        us,
        supplier,
        date,
        due_date: p.due_date.or(days.map(|n| rate_day.add_days(n))),
    })
}

impl Store {
    /// Totals while the user is typing, with what does not match. Saves nothing.
    pub fn preview_purchase(&self, p: &PurchaseInput) -> Result<PurchasePreview> {
        let r = prepare(self, p)?;
        let mut differences = vec![];
        for (i, l) in p.lines.iter().enumerate() {
            let mut add = |kind, before, now| {
                differences.push(Difference {
                    name: r.products[i].name.clone(),
                    kind,
                    before,
                    now,
                });
            };
            if let Some(from) = &l.source_item_id {
                let (left, price): (i64, i64) = self
                    .conn
                    .query_row(
                        "SELECT i.qty_e3+i.free_qty_e3-(SELECT coalesce(sum(k.qty_e3),0) FROM document_links k
                            JOIN document_items t ON t.id=k.to_item_id JOIN document_status s ON s.document_id=t.document_id
                            WHERE k.from_item_id=i.id AND k.relation='converted' AND s.cancelled_ms IS NULL),i.unit_price_e4
                         FROM document_items i WHERE i.id=?1",
                        [from],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()?
                    .ok_or(Error::NotFound("item"))?;
                let now = r.calc.lines[i].stock_qty.0;
                if now > left {
                    add(Mismatch::Quantity, left, now);
                }
                if l.unit_price_e4 != price {
                    add(Mismatch::Price, price, l.unit_price_e4);
                }
            }
            let last = r.products[i].purchase_price_e4;
            let base = in_base(r.calc.lines[i].stock_qty.0, r.units[i].1);
            let now = unit_cost(r.costs[i], base);
            if last > 0 && now > last {
                add(Mismatch::Dearer, last, now);
            }
        }
        let reverse_tax = r.own.as_ref().map(|c| c.sum).unwrap_or_default();
        let paid = if p.reverse_charge {
            &reverse_tax
        } else {
            &r.calc.sum
        };
        Ok(PurchasePreview {
            claimable: if r.claimed { tax_of(paid) } else { 0 },
            reverse_tax,
            calc: r.calc,
            differences,
        })
    }

    /// Makes an order, a goods receipt or a supplier's bill final.
    pub fn save_purchase(&mut self, p: &PurchaseInput) -> Result<BillDetail> {
        if self.document_exists(&p.id)? {
            return self.bill(&p.id);
        }
        let r = prepare(self, p)?;
        self.action(|a| a.save_purchase(p, &r))?;
        self.bill(&p.id)
    }

    /// Keeps the purchase that is being typed, so a closed app does not lose it. None: nothing in work.
    pub fn keep_purchase(&self, p: Option<&PurchaseInput>) -> Result<()> {
        let kept = p.map(|p| PurchaseInput {
            payments: vec![],
            use_credit_paise: 0,
            ..p.clone()
        });
        self.set_setting("purchase", &serde_json::to_string(&kept)?)
    }

    pub fn kept_purchase(&self) -> Result<Option<PurchaseInput>> {
        match self.setting("purchase")? {
            Some(text) => Ok(serde_json::from_str(&text)?),
            None => Ok(None),
        }
    }

    /// The next step with everything that is still open: order to receipt or bill, receipt to bill.
    /// With `to` None the same lines again, for a new order.
    pub fn convert_purchase(&self, id: &str, to: Option<DocType>) -> Result<PurchaseInput> {
        let c = self.context()?;
        let (t, party, notes, terms): (String, Option<String>, String, String) = self
            .conn
            .query_row(
                "SELECT doc_type,party_id,notes,terms FROM documents WHERE id=?1 AND org_id=?2",
                [id, &c.org],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?
            .ok_or(Error::NotFound("bill"))?;
        let from = DocType::parse(&t).ok_or(Error::Invalid("document_type"))?;
        let fits = match to {
            Some(to) => crate::links::rank(to) > crate::links::rank(from) && from.converts(),
            None => from == DocType::PurchaseOrder || from == DocType::PurchaseInvoice,
        };
        if !fits || from.side() != bos_documents::Side::Supplier {
            return Err(Error::Invalid("document_type"));
        }
        let mut st = self.conn.prepare_cached(
            "SELECT i.id,i.product_id,i.qty_e3,i.free_qty_e3,i.unit_price_e4,i.price_includes_tax,
                    i.line_discount_paise+i.invoice_discount_paise,p.archived,i.unit,
                    (SELECT coalesce(sum(l.qty_e3),0) FROM document_links l JOIN document_items t ON t.id=l.to_item_id
                     JOIN document_status s ON s.document_id=t.document_id
                     WHERE l.from_item_id=i.id AND l.relation='converted' AND s.cancelled_ms IS NULL)
             FROM document_items i JOIN products p ON p.id=i.product_id WHERE i.document_id=?1 ORDER BY i.line_no",
        )?;
        let mut lines = vec![];
        let mut rows = st.query([id])?;
        while let Some(r) = rows.next()? {
            let (qty, free, taken): (i64, i64, i64) = (r.get(2)?, r.get(3)?, r.get(9)?);
            let taken = if to.is_some() { taken } else { 0 };
            let left = (qty - taken).max(0);
            if left == 0 || r.get(7)? {
                continue;
            }
            let discount = proportion(r.get(6)?, left, qty);
            lines.push(PurchaseLine {
                product_id: r.get(1)?,
                qty_e3: left,
                free_qty_e3: free - (taken - qty).max(0),
                unit_price_e4: r.get(4)?,
                price_includes_tax: r.get(5)?,
                discount: match discount {
                    0 => Discount::None,
                    d => Discount::Amount(d),
                },
                source_item_id: to.is_some().then(|| r.get(0)).transpose()?,
                unit: r.get(8)?,
                ..Default::default()
            });
        }
        if lines.is_empty() {
            return Err(Error::Calc(CalcError::Empty));
        }
        Ok(PurchaseInput {
            id: self.new_id(),
            doc_type: to.unwrap_or(DocType::PurchaseOrder),
            party_id: party.unwrap_or_default(),
            lines,
            notes,
            terms,
            source_id: to.is_some().then(|| id.to_string()),
            ..Default::default()
        })
    }
}

/// Cost of one unit in 1/10000 rupee.
fn unit_cost(cost: Paise, qty: i64) -> i64 {
    if qty > 0 {
        proportion(cost, 100_000, qty)
    } else {
        0
    }
}

impl Action<'_> {
    fn save_purchase(&self, p: &PurchaseInput, r: &Prepared) -> Result<()> {
        let (t, c) = (p.doc_type, &r.calc);
        let is_bill = t == DocType::PurchaseInvoice;
        let is_order = t == DocType::PurchaseOrder;
        if !is_bill && !(p.payments.is_empty() && p.use_credit_paise == 0) {
            return Err(Error::Invalid("payment"));
        }
        let ref_number = clean(&p.ref_number);
        if is_bill {
            if ref_number.is_empty() {
                return Err(Error::Required("bill_number"));
            }
            self.refuse_same_bill(&p.party_id, &ref_number, p.ref_date.unwrap_or(r.date))?;
        }
        let items = p.lines.iter().map(|l| l.source_item_id.as_deref());
        self.check_source(p.source_id.as_deref(), items, t)?;
        if let Some(from) = &p.source_id
            && self.head(from)?.party.as_deref() != Some(p.party_id.as_str())
        {
            return Err(Error::Invalid("supplier"));
        }
        self.tx.execute(
            "UPDATE parties SET is_supplier=1 WHERE id=?1",
            [&p.party_id],
        )?;
        self.purchase_head(p, r, &p.id, t, c, r.supply)?;
        let source = Source {
            kind: "document",
            id: &p.id,
            party: Some(&p.party_id),
            reverses: None,
        };
        let mut bought = Bought {
            round_off: c.round_off,
            payable: c.payable,
            ..Default::default()
        };
        if r.claimed {
            (bought.cgst, bought.sgst, bought.igst) = (c.sum.cgst, c.sum.sgst, c.sum.igst);
        }
        // What the receipt said the goods cost, and what the bill says now.
        let mut dearer = 0;
        for (i, ((l, k), prod)) in p.lines.iter().zip(&c.lines).zip(&r.products).enumerate() {
            let (unit, unit_base) = &r.units[i];
            let from = match &l.source_item_id {
                Some(id) => Some(self.source_line(id, prod, *unit_base, k.stock_qty.0, t)?),
                None => None,
            };
            let here_already = from.as_ref().is_some_and(|f| f.moved);
            let base = in_base(k.stock_qty.0, *unit_base);
            let cost = match (&from, prod.track_stock && !is_order) {
                (_, false) => 0,
                (Some(f), _) if f.moved => f.cost,
                _ => r.costs[i],
            };
            let comes_in = prod.track_stock && !is_order && !here_already;
            let picks = if comes_in {
                self.pick_new(prod, &l.batch, base)?
            } else if here_already {
                self.batches_left(l.source_item_id.as_deref().unwrap_or(""), "converted", base)?
            } else {
                vec![]
            };
            let item = self.insert_item(&Item {
                document: &p.id,
                line_no: i + 1,
                product: &prod.id,
                name: &prod.name,
                name_alt: &prod.name_alt,
                hsn: &prod.hsn,
                unit,
                tax_category: &prod.tax_category,
                qty: l.qty_e3,
                free_qty: l.free_qty_e3,
                unit_price: l.unit_price_e4,
                includes_tax: l.price_includes_tax && r.supply != Supply::Untaxed,
                rate: if r.supply == Supply::Untaxed {
                    0
                } else {
                    r.rates[i]
                },
                gross: k.gross,
                line_discount: k.line_discount,
                invoice_discount: k.invoice_discount,
                tax: k.tax,
                cost,
                restocked: true,
                unit_base: *unit_base,
                mrp: l.batch.mrp_paise.or(prod.mrp_paise),
                parts: &[],
            })?;
            self.save_picks(&item, &picks)?;
            if comes_in {
                self.serials_in(prod, &self.ctx.warehouse, Some(&item), &l.serials, base)?;
                let m = Movement {
                    kind: "purchase",
                    product: &prod.id,
                    document: Some(&p.id),
                    ..Default::default()
                };
                let got = self.receive(m, Qty(base), cost, &picks)?;
                let j = stock_change(Account::GoodsReceived, got.stock_value, got.cost_correction)?;
                self.post_on(&j, source, r.date)?;
            }
            if l.short_e3 + l.damaged_e3 > 0 && t == DocType::GoodsReceipt {
                self.tx.execute(
                    "INSERT INTO receipt_faults VALUES (?1,?2,?3)",
                    params![item, l.short_e3, l.damaged_e3],
                )?;
            }
            if is_bill && prod.track_stock {
                bought.goods += r.costs[i];
                dearer += r.costs[i] - cost;
                self.tx.execute(
                    "UPDATE products SET purchase_price_e4=?2,updated_ms=?3 WHERE id=?1",
                    params![prod.id, unit_cost(r.costs[i], base), self.now],
                )?;
            } else {
                bought.other += r.costs[i];
            }
            if let (Some(f), Some(id)) = (&from, &l.source_item_id)
                && f.qty > 0
            {
                self.link(id, &item, "converted", f.qty)?;
            }
        }
        for (i, ((line, rate), tax)) in r.charges.iter().zip(&c.charges).enumerate() {
            let rate = if r.supply == Supply::Untaxed {
                0
            } else {
                *rate
            };
            self.insert_charge(&p.id, i + 1, line, rate, tax)?;
        }
        if is_bill {
            self.post_on(&purchase(&bought)?, source, r.date)?;
            let j = transfer(Account::PriceDifference, Account::GoodsReceived, dearer)?;
            self.post_on(&j, source, r.date)?;
            if let Some(own) = &r.own {
                self.save_reverse_charge(p, r, own)?;
            }
        }
        let after = self.document_json(&p.id, "document")?;
        self.record(
            "document.finalized",
            &p.id,
            Change {
                after,
                ..Default::default()
            },
        )?;
        if p.use_credit_paise != 0 {
            self.use_credit(&p.id, p.use_credit_paise)?;
        }
        for pay in &p.payments {
            self.pay(&p.id, pay)?;
        }
        Ok(())
    }

    fn purchase_head(
        &self,
        p: &PurchaseInput,
        r: &Prepared,
        id: &str,
        doc_type: DocType,
        calc: &InvoiceCalc,
        supply: Supply,
    ) -> Result<String> {
        let own = doc_type != p.doc_type;
        let text = |t: &str| if own { String::new() } else { clean_lines(t) };
        self.insert_document(&Header {
            id,
            doc_type,
            party: Some(&p.party_id),
            registration: &r.us.registration,
            seller: &r.supplier,
            buyer: &seller_contact(&r.us),
            place_of_supply: r.us.state_code.as_deref(),
            supply: &tag(&supply)?,
            reason: "",
            discount: calc.discount_total,
            amounts: calc.into(),
            notes: text(&p.notes),
            terms: text(&p.terms),
            due_date: r.due_date.filter(|_| !own),
            source: if own {
                Some(&p.id)
            } else {
                p.source_id.as_deref()
            },
            extras: Extras::default(),
            bought: Some(BoughtHead {
                // The own invoice is made today, even when the bill is entered late.
                date: (!own).then_some(r.date),
                ref_number: &clean(&p.ref_number),
                ref_date: p.ref_date,
                reverse_charge: p.reverse_charge,
                claimed: r.claimed,
            }),
        })
    }

    /// The same bill of a supplier in one financial year is a double entry.
    fn refuse_same_bill(&self, party: &str, number: &str, date: Date) -> Result<()> {
        let old: Option<String> = self
            .tx
            .query_row(
                "SELECT d.number FROM documents d JOIN document_status s ON s.document_id=d.id
                 WHERE d.party_id=?1 AND d.doc_type='purchase_invoice' AND s.cancelled_ms IS NULL
                   AND d.ref_number=?2 COLLATE NOCASE
                   AND coalesce(d.ref_date,d.doc_date) BETWEEN ?3 AND ?4",
                [
                    party,
                    number,
                    &date.fy_start().to_string(),
                    &date.fy_end().to_string(),
                ],
                |r| r.get(0),
            )
            .optional()?;
        old.map_or(Ok(()), |n| Err(Error::BillEntered(n)))
    }

    /// The paper that carries the GST this business pays itself: an own invoice when the
    /// supplier is not registered, otherwise a record of the tax.
    fn save_reverse_charge(
        &self,
        p: &PurchaseInput,
        r: &Prepared,
        own: &InvoiceCalc,
    ) -> Result<()> {
        let t = if r.supplier.gstin.is_empty() {
            DocType::SelfInvoice
        } else {
            DocType::ReverseCharge
        };
        let supply = if own.sum.igst > 0 {
            Supply::InterState
        } else {
            Supply::IntraState
        };
        let id = self.id();
        self.purchase_head(p, r, &id, t, own, supply)?;
        for (i, ((l, k), prod)) in p.lines.iter().zip(&own.lines).zip(&r.products).enumerate() {
            self.insert_item(&Item {
                document: &id,
                line_no: i + 1,
                product: &prod.id,
                name: &prod.name,
                name_alt: &prod.name_alt,
                hsn: &prod.hsn,
                unit: &r.units[i].0,
                tax_category: &prod.tax_category,
                qty: l.qty_e3,
                free_qty: l.free_qty_e3,
                unit_price: l.unit_price_e4,
                includes_tax: false,
                rate: r.rates[i],
                gross: k.gross,
                line_discount: k.line_discount,
                invoice_discount: k.invoice_discount,
                tax: k.tax,
                cost: 0,
                restocked: false,
                unit_base: r.units[i].1,
                mrp: None,
                parts: &[],
            })?;
        }
        for (i, ((line, rate), tax)) in r.charges.iter().zip(&own.charges).enumerate() {
            self.insert_charge(&id, i + 1, line, *rate, tax)?;
        }
        self.post(
            &reverse_charge(&own.sum, r.claimed)?,
            Source {
                kind: "document",
                id: &id,
                party: Some(&p.party_id),
                reverses: None,
            },
        )?;
        let after = self.document_json(&id, "document")?;
        self.record(
            "document.finalized",
            &id,
            Change {
                after,
                ..Default::default()
            },
        )
    }
}
