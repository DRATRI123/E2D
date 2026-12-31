//! Goods back to a supplier, or a lower price after the bill. Prices and tax come from the bill.
use crate::billing::{BoughtHead, Header, Item as Line};
use crate::db::{Action, Change};
use crate::journal::Source;
use crate::returns::{NoteInput, NoteKind, plan};
use crate::settle::Item;
use crate::setup::{clean, clean_lines};
use crate::stock::{Choice, Movement, in_base};
use crate::{Error, Result};
use bos_documents::{DocType, Extras, Side};
use bos_domain::*;
use bos_ledger::{Account, Amounts, Bought, purchase_return, transfer};
use rusqlite::params;

impl Action<'_> {
    pub(crate) fn save_purchase_return(&self, n: &NoteInput) -> Result<()> {
        if n.kind == NoteKind::PriceRise {
            return Err(Error::Invalid("document_type"));
        }
        type Old = (
            String,
            String,
            String,
            Option<String>,
            bool,
            bool,
            String,
            String,
        );
        let (registration, seller, buyer, place, reverse, claimed, ref_number, supply): Old =
            self.tx.query_row(
                "SELECT registration_type,seller_json,buyer_json,place_of_supply,reverse_charge,credit_claimed,
                    ref_number,supply FROM documents WHERE id=?1",
                [&n.bill_id],
                |r| {
                    Ok((
                        r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?,
                        r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?,
                    ))
                },
            )?;
        // Its tax stands on another paper; only cancelling takes back both.
        if reverse {
            return Err(Error::Invalid("reverse_charge_return"));
        }
        let p = plan(&self.tx, n)?;
        let (party, t, reason) = (p.party.as_deref(), p.totals, clean(&n.reason));
        let kept = |t: &Tax| t.taxable + if claimed { 0 } else { t.cgst + t.sgst + t.igst };
        let mut goods = 0;
        for l in p.lines.iter().filter(|l| p.originals[l.from].tracked) {
            goods += kept(&l.tax);
        }
        let mut b = Bought {
            goods,
            other: kept(&t.tax) - goods,
            round_off: t.round_off,
            payable: t.payable,
            ..Default::default()
        };
        if claimed {
            (b.cgst, b.sgst, b.igst) = (t.tax.cgst, t.tax.sgst, t.tax.igst);
        }
        self.insert_document(&Header {
            id: &n.id,
            doc_type: DocType::PurchaseReturn,
            party,
            registration: &registration,
            seller: &serde_json::from_str(&seller)?,
            buyer: &serde_json::from_str(&buyer)?,
            place_of_supply: place.as_deref(),
            supply: &supply,
            reason: "",
            discount: p.lines.iter().map(|l| l.money[1] + l.money[2]).sum(),
            amounts: Amounts {
                items: t.tax.taxable,
                charges: 0,
                cgst: t.tax.cgst,
                sgst: t.tax.sgst,
                igst: t.tax.igst,
                round_off: t.round_off,
                payable: t.payable,
            },
            notes: clean_lines(&n.reason),
            terms: String::new(),
            due_date: None,
            source: Some(&n.bill_id),
            extras: Extras::default(),
            bought: Some(BoughtHead {
                ref_number: &ref_number,
                claimed,
                ..Default::default()
            }),
        })?;
        let source = Source {
            kind: "document",
            id: &n.id,
            party,
            reverses: None,
        };
        self.post(&purchase_return(&b)?, source)?;
        for (i, l) in p.lines.iter().enumerate() {
            let o = &p.originals[l.from];
            let moved = l.qty + l.free;
            let base = in_base(moved, o.unit_base);
            let leaves = n.kind == NoteKind::Return && l.restock && o.tracked;
            let (mut cost, mut picks) = (0, vec![]);
            if leaves {
                let prod = self.product_at(&o.product, &self.ctx.warehouse)?;
                picks = self.batches_left(&o.id, "returned", base)?;
                if picks.is_empty() {
                    let any = Choice {
                        allow_expired: true,
                        ..Default::default()
                    };
                    picks = self.choose(&prod, &self.ctx.warehouse, base, any)?;
                }
                let m = Movement {
                    kind: "purchase_return",
                    product: &prod.id,
                    document: Some(&n.id),
                    reason: &reason,
                    ..Default::default()
                };
                let price = Price(prod.purchase_price_e4);
                cost = self.issue(m, Qty(base), price, false, &prod.name, &picks)?;
                let j = transfer(Account::PriceDifference, Account::Inventory, cost)?;
                self.post(&j, source)?;
            }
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
                cost,
                restocked: leaves,
                unit_base: o.unit_base,
                mrp: o.mrp,
                parts: &[],
            })?;
            self.save_picks(&id, &picks)?;
            let relation = if n.kind == NoteKind::Return {
                "returned"
            } else {
                "corrected"
            };
            self.link(&o.id, &id, relation, moved)?;
            if leaves {
                let prod = self.product_at(&o.product, &self.ctx.warehouse)?;
                let numbers = &n.lines[i].serials;
                self.serials_out(&prod, &self.ctx.warehouse, Some(&id), numbers, base)?;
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
        let claim = Item::Document(n.id.clone());
        if t.against_bill > 0 {
            let bill = Item::Document(n.bill_id.clone());
            self.settle(Side::Supplier, &claim, &bill, t.against_bill, party)?;
        }
        if let Some(r) = &n.refund {
            if r.amount_paise > t.payable - t.against_bill {
                return Err(Error::PaymentTooLarge);
            }
            self.pay_back(
                Side::Supplier,
                r,
                party,
                &reason,
                &[(claim, r.amount_paise)],
            )?;
        }
        Ok(())
    }
}
