//! Credit notes for returns and price cuts, and debit notes for a higher price.
//! Prices, discounts and tax rates always come from the original bill.
use crate::billing::{Header, Item as Line};
use crate::db::{Action, Change};
use crate::journal::Source;
use crate::money::{Item, PaymentInput};
use crate::setup::{clean, clean_lines};
use crate::stock::Movement;
use crate::{BillDetail, Error, Result, Store};
use bos_documents::{DocType, Extras};
use bos_domain::returns::{Returned, return_part};
use bos_domain::*;
use bos_ledger::{Account, Amounts, credit_note, sale, stock_change};
use rusqlite::params;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NoteKind {
    /// Goods came back: credit note, and stock when they are still good.
    #[default]
    Return,
    /// The customer was charged too much: credit note without goods.
    PriceCut,
    /// The customer was charged too little: debit note.
    PriceRise,
}

#[derive(Debug, Clone, Default)]
pub struct NoteLine {
    /// Line of the original bill.
    pub item_id: String,
    pub qty_e3: i64,
    pub free_qty_e3: i64,
    /// For price notes: difference for each unit, always positive.
    pub change_e4: i64,
    /// False when the goods are damaged and do not go back on the shelf.
    pub restock: bool,
}

#[derive(Debug, Clone, Default)]
pub struct NoteInput {
    pub id: String,
    pub kind: NoteKind,
    pub bill_id: String,
    pub lines: Vec<NoteLine>,
    /// Also give shipping and other charges back.
    pub with_charges: bool,
    pub reason: String,
    /// Money given back now. What the customer still owes on the bill is lowered first.
    pub refund: Option<PaymentInput>,
}

/// A bill line with what was already returned or corrected.
#[derive(Debug, Clone)]
pub struct ReturnableLine {
    pub item_id: String,
    pub name: String,
    pub unit: String,
    pub qty_left_e3: i64,
    pub free_left_e3: i64,
    pub unit_price_e4: i64,
    /// Value with tax of what can still be returned.
    pub value_left: Paise,
}

/// Amounts of a note before it is saved.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NoteTotals {
    pub tax: Tax,
    pub round_off: Paise,
    pub payable: Paise,
    /// Part that lowers the dues of the bill. The rest is the customer's credit.
    pub against_bill: Paise,
}

/// The original line as it was billed.
struct Original {
    id: String,
    product: String,
    text: [String; 5],
    qty: i64,
    free: i64,
    unit_price: i64,
    includes_tax: bool,
    rate: i64,
    money: [i64; 3],
    tax: Tax,
    cost: Paise,
    tracked: bool,
    /// Earlier returns, and earlier price cuts.
    back: Returned,
    back_free: i64,
    back_money: [i64; 3],
    back_cost: Paise,
    cut: Tax,
}

struct NewLine {
    from: usize,
    qty: i64,
    free: i64,
    unit_price: i64,
    money: [i64; 3],
    tax: Tax,
    cost: Paise,
    restock: bool,
}

struct Plan {
    originals: Vec<Original>,
    lines: Vec<NewLine>,
    charges: bool,
    totals: NoteTotals,
    party: Option<String>,
    supply: Supply,
}

fn minus(a: Tax, b: Tax) -> Tax {
    Tax {
        taxable: a.taxable - b.taxable,
        cgst: a.cgst - b.cgst,
        sgst: a.sgst - b.sgst,
        igst: a.igst - b.igst,
    }
}

/// Part of an amount that belongs to `qty` of `left` pieces; the last pieces take the rest.
fn share(amount: i64, qty: i64, left: i64) -> i64 {
    if qty == left {
        amount
    } else {
        proportion(amount, qty, left.max(1))
    }
}

impl Store {
    /// Lines of a bill that can still be returned.
    pub fn returnable(&self, bill: &str) -> Result<Vec<ReturnableLine>> {
        let rows = originals(&self.conn, bill)?;
        Ok(rows
            .into_iter()
            .map(|o| ReturnableLine {
                value_left: minus(minus(o.tax, o.cut), o.back.tax).total(),
                item_id: o.id,
                name: o.text[0].clone(),
                unit: o.text[3].clone(),
                qty_left_e3: o.qty - o.back.qty.0,
                free_left_e3: o.free - o.back_free,
                unit_price_e4: o.unit_price,
            })
            .collect())
    }

    /// Totals while the user is choosing. Saves nothing.
    pub fn preview_note(&self, n: &NoteInput) -> Result<NoteTotals> {
        Ok(plan(&self.conn, n)?.totals)
    }

    pub fn save_note(&mut self, n: &NoteInput) -> Result<BillDetail> {
        if self.document_exists(&n.id)? {
            return self.bill(&n.id);
        }
        if clean(&n.reason).is_empty() {
            return Err(Error::Required("reason"));
        }
        self.action(|a| a.save_note(n))?;
        self.bill(&n.id)
    }
}

fn originals(conn: &rusqlite::Connection, bill: &str) -> Result<Vec<Original>> {
    let mut st = conn.prepare_cached(
        "SELECT i.id,i.product_id,i.name,i.name_alt,i.hsn,i.unit,i.tax_category_code,i.qty_e3,i.free_qty_e3,
                i.unit_price_e4,i.price_includes_tax,i.rate_bp,i.gross_paise,i.line_discount_paise,
                i.invoice_discount_paise,i.taxable_paise,i.cgst_paise,i.sgst_paise,i.igst_paise,i.cost_paise,p.track_stock
         FROM document_items i JOIN products p ON p.id=i.product_id WHERE i.document_id=?1 ORDER BY i.line_no",
    )?;
    let mut rows = st
        .query_map([bill], |r| {
            Ok(Original {
                id: r.get(0)?,
                product: r.get(1)?,
                text: [r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?],
                qty: r.get(7)?,
                free: r.get(8)?,
                unit_price: r.get(9)?,
                includes_tax: r.get(10)?,
                rate: r.get(11)?,
                money: [r.get(12)?, r.get(13)?, r.get(14)?],
                tax: Tax {
                    taxable: r.get(15)?,
                    cgst: r.get(16)?,
                    sgst: r.get(17)?,
                    igst: r.get(18)?,
                },
                cost: r.get(19)?,
                tracked: r.get(20)?,
                back: Returned::default(),
                back_free: 0,
                back_money: [0; 3],
                back_cost: 0,
                cut: Tax::default(),
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut st = conn.prepare_cached(
        "SELECT l.relation,i.qty_e3,i.free_qty_e3,i.gross_paise,i.line_discount_paise,i.invoice_discount_paise,
                i.taxable_paise,i.cgst_paise,i.sgst_paise,i.igst_paise,i.cost_paise
         FROM document_links l JOIN document_items i ON i.id=l.to_item_id
         JOIN documents d ON d.id=i.document_id JOIN document_status s ON s.document_id=d.id
         WHERE l.from_item_id=?1 AND s.cancelled_ms IS NULL AND d.doc_type='credit_note'",
    )?;
    for o in &mut rows {
        let mut done = st.query([&o.id])?;
        while let Some(r) = done.next()? {
            let tax = Tax {
                taxable: r.get(6)?,
                cgst: r.get(7)?,
                sgst: r.get(8)?,
                igst: r.get(9)?,
            };
            if r.get::<_, String>(0)? == "returned" {
                o.back.add(&Returned {
                    qty: Qty(r.get(1)?),
                    tax,
                    round_off: 0,
                });
                o.back_free += r.get::<_, i64>(2)?;
                for (n, m) in o.back_money.iter_mut().enumerate() {
                    *m += r.get::<_, i64>(3 + n)?;
                }
                o.back_cost += r.get::<_, i64>(10)?;
            } else {
                o.cut.taxable += tax.taxable;
                o.cut.cgst += tax.cgst;
                o.cut.sgst += tax.sgst;
                o.cut.igst += tax.igst;
            }
        }
    }
    Ok(rows)
}

fn plan(conn: &rusqlite::Connection, n: &NoteInput) -> Result<Plan> {
    let (kind, party, supply, payable, round_off, paid, cancelled): (String, Option<String>, String, i64, i64, i64, bool) =
        conn.query_row(
            "SELECT d.doc_type,d.party_id,d.supply,d.payable_paise,d.round_off_paise,s.paid_paise,s.cancelled_ms IS NOT NULL
             FROM documents d JOIN document_status s ON s.document_id=d.id WHERE d.id=?1",
            [&n.bill_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
        )
        .map_err(|_| Error::NotFound("bill"))?;
    if cancelled {
        return Err(Error::BillCancelled);
    }
    if !DocType::parse(&kind).is_some_and(DocType::is_bill) {
        return Err(Error::Invalid("document_type"));
    }
    let supply = match supply.as_str() {
        "intra_state" => Supply::IntraState,
        "inter_state" => Supply::InterState,
        _ => Supply::Untaxed,
    };
    let originals = originals(conn, &n.bill_id)?;
    let mut lines: Vec<NewLine> = vec![];
    for l in &n.lines {
        let at = originals
            .iter()
            .position(|o| o.id == l.item_id)
            .ok_or(Error::NotFound("item"))?;
        if lines.iter().any(|x| x.from == at) {
            return Err(Error::Invalid("item"));
        }
        let o = &originals[at];
        lines.push(if n.kind == NoteKind::Return {
            returned(o, at, l)?
        } else {
            repriced(o, at, l, n.kind, supply)?
        });
    }
    let mut sum = Tax::default();
    let mut add = |t: &Tax| {
        sum.taxable += t.taxable;
        sum.cgst += t.cgst;
        sum.sgst += t.sgst;
        sum.igst += t.igst;
    };
    lines.iter().for_each(|l| add(&l.tax));

    // Earlier credit notes of this bill: their charges, round-off and total.
    let (charges_back, earlier_round, earlier_total): (i64, i64, i64) = conn.query_row(
        "SELECT coalesce(sum(EXISTS (SELECT 1 FROM document_charges c WHERE c.document_id=d.id)),0),
                coalesce(sum(d.round_off_paise),0),coalesce(sum(d.payable_paise),0)
         FROM documents d JOIN document_status s ON s.document_id=d.id
         WHERE d.source_document_id=?1 AND d.doc_type='credit_note' AND s.cancelled_ms IS NULL",
        [&n.bill_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let mut st = conn.prepare_cached(
        "SELECT taxable_paise,cgst_paise,sgst_paise,igst_paise FROM document_charges WHERE document_id=?1",
    )?;
    let bill_charges = st
        .query_map([&n.bill_id], |r| {
            Ok(Tax {
                taxable: r.get(0)?,
                cgst: r.get(1)?,
                sgst: r.get(2)?,
                igst: r.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let charges_open = !bill_charges.is_empty() && charges_back == 0;
    let charges = n.with_charges && charges_open && n.kind == NoteKind::Return;
    if charges {
        bill_charges.iter().for_each(&mut add);
    }
    if lines.is_empty() && !charges {
        return Err(Error::Calc(CalcError::Empty));
    }
    let total = sum.total();
    // The note that takes back the last piece makes all notes together equal the bill.
    let complete = n.kind == NoteKind::Return
        && (charges || !charges_open)
        && originals.iter().enumerate().all(|(i, o)| {
            let now = lines.iter().find(|l| l.from == i).map_or(0, |l| l.qty);
            o.back.qty.0 + now == o.qty
        });
    let left = payable - earlier_total;
    let rounded = div_round(total as i128, 100) * 100;
    let value = match n.kind {
        NoteKind::PriceRise => rounded,
        _ if complete => total + round_off - earlier_round,
        _ => rounded.min(left),
    };
    if value < 0 || (n.kind != NoteKind::PriceRise && value > left) {
        return Err(Error::Invalid("amount"));
    }
    let due = if n.kind == NoteKind::PriceRise {
        0
    } else {
        (payable - paid).min(value)
    };
    Ok(Plan {
        originals,
        lines,
        charges,
        totals: NoteTotals {
            tax: sum,
            round_off: value - total,
            payable: value,
            against_bill: due,
        },
        party,
        supply,
    })
}

fn returned(o: &Original, at: usize, l: &NoteLine) -> Result<NewLine> {
    let free_left = o.free - o.back_free;
    if !(0..=free_left).contains(&l.free_qty_e3) {
        return Err(Error::MoreThanLeft {
            name: o.text[0].clone(),
            left: format::quantity(Qty(free_left)),
        });
    }
    let original = Returned {
        qty: Qty(o.qty),
        tax: minus(o.tax, o.cut),
        round_off: 0,
    };
    let part = return_part(&original, &o.back, Qty(l.qty_e3)).map_err(|e| match e {
        returns::ReturnError::BadQuantity => Error::Invalid("quantity"),
        returns::ReturnError::MoreThanSold(q) => Error::MoreThanLeft {
            name: o.text[0].clone(),
            left: format::quantity(q),
        },
    })?;
    let left = o.qty - o.back.qty.0;
    let (moved, moved_left) = (l.qty_e3 + l.free_qty_e3, left + free_left);
    Ok(NewLine {
        from: at,
        qty: l.qty_e3,
        free: l.free_qty_e3,
        unit_price: o.unit_price,
        money: std::array::from_fn(|i| share(o.money[i] - o.back_money[i], l.qty_e3, left)),
        tax: part.tax,
        cost: share(o.cost - o.back_cost, moved, moved_left),
        restock: l.restock,
    })
}

/// A price difference on some of the pieces, with the tax rate of the original line.
fn repriced(
    o: &Original,
    at: usize,
    l: &NoteLine,
    kind: NoteKind,
    supply: Supply,
) -> Result<NewLine> {
    if l.change_e4 <= 0 {
        return Err(Error::Invalid("price"));
    }
    let left = o.qty - o.back.qty.0;
    if !(1..=left).contains(&l.qty_e3) {
        return Err(Error::MoreThanLeft {
            name: o.text[0].clone(),
            left: format::quantity(Qty(left)),
        });
    }
    let c = calculate(&InvoiceInput {
        lines: vec![LineInput {
            qty: Qty(l.qty_e3),
            free_qty: Qty(0),
            unit_price: Price(l.change_e4),
            price_includes_tax: o.includes_tax,
            discount: Discount::None,
            rate: RateBp(o.rate),
        }],
        charges: vec![],
        discount: Discount::None,
        supply,
        round_to_rupee: false,
    })?;
    let k = &c.lines[0];
    if kind == NoteKind::PriceCut {
        let open = minus(minus(o.tax, o.cut), o.back.tax);
        let t = &k.tax;
        if t.taxable > open.taxable
            || t.cgst > open.cgst
            || t.sgst > open.sgst
            || t.igst > open.igst
        {
            return Err(Error::Invalid("price"));
        }
    }
    Ok(NewLine {
        from: at,
        qty: l.qty_e3,
        free: 0,
        unit_price: l.change_e4,
        money: [k.gross, 0, 0],
        tax: k.tax,
        cost: 0,
        restock: false,
    })
}

impl Action<'_> {
    fn save_note(&self, n: &NoteInput) -> Result<()> {
        self.head_here(&n.bill_id)?;
        let p = plan(&self.tx, n)?;
        let (party, t) = (p.party.as_deref(), p.totals);
        let rise = n.kind == NoteKind::PriceRise;
        let doc_type = if rise {
            DocType::SalesDebitNote
        } else {
            DocType::CreditNote
        };
        let reason = clean(&n.reason);
        let (registration, seller, buyer, place, supply_reason, extras): (String, String, String, Option<String>, String, String) =
            self.tx.query_row(
                "SELECT registration_type,seller_json,buyer_json,place_of_supply,supply_reason,print_json
                 FROM documents WHERE id=?1",
                [&n.bill_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )?;
        let old: Extras = serde_json::from_str(&extras)?;
        let mut charges: Paise = 0;
        if p.charges {
            charges = self.tx.query_row(
                "SELECT sum(taxable_paise) FROM document_charges WHERE document_id=?1",
                [&n.bill_id],
                |r| r.get(0),
            )?;
        }
        let amounts = Amounts {
            items: t.tax.taxable - charges,
            charges,
            cgst: t.tax.cgst,
            sgst: t.tax.sgst,
            igst: t.tax.igst,
            round_off: t.round_off,
            payable: t.payable,
        };
        self.insert_document(&Header {
            id: &n.id,
            doc_type,
            party,
            registration: &registration,
            seller: &serde_json::from_str(&seller)?,
            buyer: &serde_json::from_str(&buyer)?,
            place_of_supply: place.as_deref(),
            supply: match p.supply {
                Supply::IntraState => "intra_state",
                Supply::InterState => "inter_state",
                Supply::Untaxed => "untaxed",
            },
            reason: &supply_reason,
            discount: p.lines.iter().map(|l| l.money[1] + l.money[2]).sum(),
            amounts,
            notes: clean_lines(&n.reason),
            terms: String::new(),
            due_date: None,
            source: Some(&n.bill_id),
            extras: Extras {
                logo: old.logo,
                signature: old.signature,
                ..Default::default()
            },
        })?;
        let source = || Source {
            kind: "document",
            id: &n.id,
            party,
            reverses: None,
        };
        self.post(
            &if rise {
                sale(&amounts)?
            } else {
                credit_note(&amounts)?
            },
            source(),
        )?;
        for (i, l) in p.lines.iter().enumerate() {
            let o = &p.originals[l.from];
            let id = self.insert_item(&Line {
                document: &n.id,
                line_no: i + 1,
                product: &o.product,
                name: &o.text[0],
                name_alt: &o.text[1],
                hsn: &o.text[2],
                unit: &o.text[3],
                tax_category: &o.text[4],
                qty: l.qty,
                free_qty: l.free,
                unit_price: l.unit_price,
                includes_tax: o.includes_tax,
                rate: o.rate,
                gross: l.money[0],
                line_discount: l.money[1],
                invoice_discount: l.money[2],
                tax: l.tax,
                cost: l.cost,
                restocked: l.restock,
            })?;
            let relation = if n.kind == NoteKind::Return {
                "returned"
            } else {
                "corrected"
            };
            self.link(&o.id, &id, relation, l.qty + l.free)?;
            if l.restock && o.tracked {
                let m = Movement {
                    kind: "sales_return",
                    product: &o.product,
                    document: Some(&n.id),
                    reason: &reason,
                };
                let r = self.receive(m, Qty(l.qty + l.free), l.cost)?;
                self.post(
                    &stock_change(Account::CostOfGoods, r.stock_value, r.cost_correction)?,
                    source(),
                )?;
            }
        }
        if p.charges {
            self.tx.execute(
                "INSERT INTO document_charges SELECT ?1,line_no,name,tax_category_code,amount_paise,includes_tax,
                   rate_bp,taxable_paise,cgst_paise,sgst_paise,igst_paise FROM document_charges WHERE document_id=?2",
                params![n.id, n.bill_id],
            )?;
        }
        let after = self.document_json(&n.id, "document")?;
        self.record(
            "document.finalized",
            &n.id,
            Change {
                after,
                reason: &reason,
                ..Default::default()
            },
        )?;
        if rise {
            return match n.refund {
                Some(_) => Err(Error::Invalid("payment")),
                None => Ok(()),
            };
        }
        let credit = Item::Document(n.id.clone());
        if t.against_bill > 0 {
            self.settle(
                &credit,
                &Item::Document(n.bill_id.clone()),
                t.against_bill,
                party,
            )?;
        }
        let open = t.payable - t.against_bill;
        if let Some(r) = &n.refund {
            if r.amount_paise > open {
                return Err(Error::PaymentTooLarge);
            }
            self.pay_out(r, party, &reason, &[(credit, r.amount_paise)])?;
        }
        if party.is_none() && open != n.refund.as_ref().map_or(0, |r| r.amount_paise) {
            return Err(Error::RefundNeeded);
        }
        Ok(())
    }
}
