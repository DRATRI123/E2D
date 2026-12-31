//! What a person may see of a change.
use super::needs::SUPPLIER_DOCS;
use super::{Access, Facts, Right, Scope};
use crate::{Op, Row};
use serde_json::{Value, json};

/// What this person's device gets of a change. None: nothing at all.
pub fn visible(op: &Op, who: &Access, facts: &Facts) -> Option<Op> {
    use Right::*;
    let cost = who.has(SeeCost);
    let doc = |id: Option<&str>| -> bool {
        let Some(d) = id.and_then(|i| facts.documents.get(i)) else {
            return true;
        };
        let supplier = SUPPLIER_DOCS.contains(&d.doc_type.as_str());
        let mine = match &who.scope {
            Scope::All => true,
            Scope::Branch(b) => d.branch == *b,
            Scope::Own(u) => d.user == *u,
        };
        mine && (!supplier || who.has(Buy) || who.has(SeeBooks) || who.has(PaySupplier))
    };
    let pay = |id: Option<&str>| -> bool {
        id.and_then(|i| facts.payments.get(i)).is_none_or(|p| {
            !p.supplier || who.has(Buy) || who.has(SeeBooks) || who.has(PaySupplier)
        })
    };
    // An entry is shown without the right to the books when it belongs to a visible document or
    // customer payment and no line shows what goods cost.
    let entry = |id: Option<&str>| -> bool {
        let Some(e) = id.and_then(|i| facts.entries.get(i)) else {
            return false;
        };
        let source = Some(e.source_id.as_str());
        let of_sale = if facts.documents.contains_key(&e.source_id) {
            doc(source) && !facts.is_supplier_doc(&e.source_id)
        } else {
            facts
                .payments
                .get(&e.source_id)
                .is_some_and(|p| !p.supplier)
        };
        let own = matches!(
            e.source_type.as_str(),
            "journal" | "journal_cancel" | "year_close"
        );
        !e.cost && of_sale && !own
    };
    let line = |id: Option<&str>| doc(id.and_then(|i| facts.items.get(i)).map(String::as_str));
    let mut out = op.clone();
    let mut hide = |columns: &[&str], zero: bool| {
        for side in [&mut out.old, &mut out.new] {
            for c in columns {
                if let Some(v) = side.as_mut().and_then(|r| {
                    if zero {
                        r.get_mut(*c)
                    } else {
                        r.remove(*c);
                        None
                    }
                }) {
                    *v = json!(0);
                }
            }
        }
    };
    let keep = match op.table.as_str() {
        "documents" => doc(op.text("id")),
        "document_items" => {
            if !cost {
                hide(&["cost_paise"], false);
                for r in [&mut out.old, &mut out.new].into_iter().flatten() {
                    if let Some(v) = r.get_mut("parts_json") {
                        *v = json!(parts_without_cost(v.as_str().unwrap_or("[]")));
                    }
                }
            }
            doc(op.text("document_id"))
        }
        "document_charges" | "document_status" | "coupon_uses" | "transport_details"
        | "government_numbers" => doc(op.text("document_id")),
        "item_batches" | "item_serials" | "receipt_faults" => line(op.text("item_id")),
        "document_links" => line(op.text("to_item_id")),
        "prescriptions" => who.has(SeePrescriptions) && doc(op.text("document_id")),
        "health_access_log" => who.has(SeePrescriptions),
        "attachments" => {
            let health = op
                .text("entity_id")
                .and_then(|i| facts.documents.get(i))
                .is_some_and(|d| d.health);
            (!health || who.has(SeePrescriptions))
                && (op.text("entity") != Some("document") || doc(op.text("entity_id")))
        }
        "payments" => pay(op.text("id")),
        "payment_status" | "cheques" => pay(op.text("payment_id")),
        "settlements" => {
            ["credit_document_id", "debit_document_id"]
                .iter()
                .all(|c| doc(op.text(c)))
                && ["credit_payment_id", "debit_payment_id"]
                    .iter()
                    .all(|c| pay(op.text(c)))
        }
        "products" => {
            if !cost {
                hide(&["purchase_price_e4"], false);
            }
            true
        }
        "inventory_movements" => {
            if !cost {
                hide(&["value_paise"], true);
            }
            if !doc(op.text("document_id")) {
                for r in [&mut out.old, &mut out.new].into_iter().flatten() {
                    r.insert("document_id".into(), Value::Null);
                }
            }
            true
        }
        "transfer_items" => {
            if !cost {
                hide(&["value_paise"], true);
            }
            true
        }
        // A part of the ledger is worth nothing alone, and all of it shows the profit. Without the
        // right to the books only entries of visible bills and customer payments are sent.
        "journal_entries" => who.has(SeeBooks) || entry(op.text("id")),
        "journal_lines" => who.has(SeeBooks) || entry(op.text("entry_id")),
        "expenses" | "expense_status" => who.has(Expenses) || who.has(SeeBooks),
        "journal_vouchers" | "journal_voucher_status" | "financial_years" => who.has(SeeBooks),
        "bank_statement_lines" | "reconciliations" => who.has(Bank) || who.has(SeeBooks),
        "gst_returns" => who.has(Gst),
        "audit_logs" => who.has(SeeActivity),
        // Questions are for the people who can answer them.
        "attention" => who.has(Approve) || who.has(Books),
        "approvals" => who.has(Approve) || op.text("asked_by") == Some(&who.user) || op.is_update(),
        "users" => {
            if !who.has(Staff) {
                hide(&["phone"], false);
            }
            true
        }
        _ => true,
    };
    if !keep {
        return None;
    }
    // Nothing left of a change that touched only hidden columns.
    if out.is_update()
        && out
            .new
            .as_ref()
            .is_some_and(|n| n.keys().all(|k| k == "updated_ms"))
        && op.new != out.new
    {
        return None;
    }
    Some(out)
}

fn parts_without_cost(text: &str) -> String {
    let mut parts: Vec<Row> = serde_json::from_str(text).unwrap_or_default();
    for p in &mut parts {
        p.insert("cost".into(), json!(0));
    }
    json!(parts).to_string()
}

/// The part of an event that a person may see.
pub fn visible_ops(ops: &[Op], who: &Access, facts: &Facts) -> Vec<Op> {
    ops.iter()
        .filter_map(|op| visible(op, who, facts))
        .collect()
}
