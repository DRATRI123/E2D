//! Which rights a change needs, worked out from the rows it writes.
use super::Right;
use crate::Op;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};

/// One right that an action needs, and for what. An approval names the same things.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Need {
    pub right: Right,
    pub what: &'static str,
    pub entity: String,
    /// Paise, or hundredths of a percent for a discount. 0 where no amount matters.
    pub amount: i64,
}

/// What is known about records that an event points to but does not hold.
#[derive(Debug, Clone, Default)]
pub struct Facts {
    pub documents: HashMap<String, DocumentFact>,
    pub payments: HashMap<String, PaymentFact>,
    /// Ledger accounts that show the cost of goods.
    pub cost_accounts: BTreeSet<String>,
    /// Document of a line, for rows that hang on the line.
    pub items: HashMap<String, String>,
    pub entries: HashMap<String, EntryFact>,
}

#[derive(Debug, Clone, Default)]
pub struct EntryFact {
    pub source_type: String,
    pub source_id: String,
    /// One of its lines shows what goods cost.
    pub cost: bool,
}

#[derive(Debug, Clone, Default)]
pub struct DocumentFact {
    pub doc_type: String,
    pub branch: String,
    pub user: String,
    /// It has a prescription.
    pub health: bool,
}

#[derive(Debug, Clone, Default)]
pub struct PaymentFact {
    pub supplier: bool,
    pub user: String,
}

pub(super) const SUPPLIER_DOCS: [&str; 9] = [
    "purchase_order",
    "goods_receipt",
    "purchase_invoice",
    "purchase_return",
    "self_invoice",
    "reverse_charge",
    "payment_voucher",
    "opening_payable",
    "opening_paid_ahead",
];
/// Accounts of the chart that show what goods cost.
pub const COST_CODES: [&str; 3] = ["1200", "1210", "1220"];

impl Facts {
    /// Ids of documents and payments that must be looked up before [`needs`] or [`visible`].
    pub fn wanted(ops: &[Op]) -> (BTreeSet<String>, BTreeSet<String>) {
        let (mut docs, mut pays) = (BTreeSet::new(), BTreeSet::new());
        for op in ops {
            for c in ["document_id", "credit_document_id", "debit_document_id"] {
                docs.extend(op.text(c).map(String::from));
            }
            for c in ["payment_id", "credit_payment_id", "debit_payment_id"] {
                pays.extend(op.text(c).map(String::from));
            }
            if op.table == "journal_entries" {
                docs.extend(op.text("source_id").map(String::from));
                pays.extend(op.text("source_id").map(String::from));
            }
            if op.table == "attachments" {
                docs.extend(op.text("entity_id").map(String::from));
            }
        }
        (docs, pays)
    }

    /// Adds what the event itself says about its new records.
    pub fn learn(&mut self, ops: &[Op]) {
        for op in ops.iter().filter(|o| o.is_insert()) {
            let text = |c: &str| op.text(c).unwrap_or_default().to_string();
            match op.table.as_str() {
                "documents" => {
                    self.documents.insert(
                        text("id"),
                        DocumentFact {
                            doc_type: text("doc_type"),
                            branch: text("branch_id"),
                            user: text("user_id"),
                            health: false,
                        },
                    );
                }
                "prescriptions" => {
                    if let Some(d) = self.documents.get_mut(&text("document_id")) {
                        d.health = true;
                    }
                }
                "document_items" => {
                    self.items.insert(text("id"), text("document_id"));
                }
                "journal_entries" => {
                    let e = self.entries.entry(text("id")).or_default();
                    e.source_type = text("source_type");
                    e.source_id = text("source_id");
                }
                "journal_lines" if self.cost_accounts.contains(&text("account_id")) => {
                    self.entries.entry(text("entry_id")).or_default().cost = true;
                }
                "payments" => {
                    self.payments.insert(
                        text("id"),
                        PaymentFact {
                            supplier: text("side") == "supplier",
                            user: text("user_id"),
                        },
                    );
                }
                _ => {}
            }
        }
    }

    pub(super) fn is_supplier_doc(&self, id: &str) -> bool {
        self.documents
            .get(id)
            .is_some_and(|d| SUPPLIER_DOCS.contains(&d.doc_type.as_str()))
    }
}

/// The rights that an action needs, worked out from the rows it changed. No use case can forget
/// a check, and a changed app cannot lie about what it did.
pub fn needs(ops: &[Op], facts: &Facts) -> Vec<Need> {
    use Right::*;
    let mut out: Vec<Need> = vec![];
    let mut add = |right: Right, what: &'static str, entity: &str, amount: i64| {
        if !out
            .iter()
            .any(|n| n.right == right && n.what == what && n.entity == entity && n.amount >= amount)
        {
            out.push(Need {
                right,
                what,
                entity: entity.into(),
                amount,
            });
        }
    };
    let in_event = |table: &str, id: Option<&str>| {
        id.is_some_and(|id| {
            ops.iter()
                .any(|o| o.table == table && o.is_insert() && o.text("id") == Some(id))
        })
    };
    let cancels_document = |id: Option<&str>| {
        ops.iter()
            .any(|o| o.table == "document_status" && !o.is_insert() && o.text("document_id") == id)
    };
    let any = |table: &str| ops.iter().any(|o| o.table == table && o.is_insert());
    let has_documents = any("documents") || ops.iter().any(|o| o.table == "document_status");
    let sells = |t: &str| match t {
        "credit_note" | "sales_debit_note" => SellReturn,
        "receipt_voucher" => ReceiveMoney,
        "refund_voucher" | "write_off" => PayBack,
        "payment_voucher" => PaySupplier,
        "opening_due" | "opening_advance" | "opening_payable" | "opening_paid_ahead" => EditCredit,
        t if SUPPLIER_DOCS.contains(&t) => Buy,
        _ => Sell,
    };
    for op in ops {
        let id = op.id();
        // The columns that really change, apart from the time of the change.
        let touches = |c: &[&str]| {
            op.new.as_ref().is_some_and(|n| {
                n.keys()
                    .any(|k| k != "updated_ms" && !c.contains(&k.as_str()))
            })
        };
        match op.table.as_str() {
            "documents" => {
                let t = op.text("doc_type").unwrap_or_default();
                let total = op.number("payable_paise").unwrap_or(0);
                match sells(t) {
                    PayBack => add(PayBack, "refund", &id, total),
                    r => add(r, "document", &id, 0),
                }
                if sells(t) == Sell {
                    let lines = ops.iter().filter(|o| {
                        o.table == "document_items" && o.text("document_id") == Some(&id)
                    });
                    // The shop decided about its coupons before.
                    let coupon = ops
                        .iter()
                        .any(|o| o.table == "coupon_uses" && o.text("document_id") == Some(&id));
                    let (mut gross, mut off) = (0i64, 0i64);
                    for l in lines {
                        let n = |c| l.number(c).unwrap_or(0);
                        gross = gross.saturating_add(n("gross_paise"));
                        off = off.saturating_add(n("line_discount_paise"));
                        if !coupon {
                            off = off.saturating_add(n("invoice_discount_paise"));
                        }
                    }
                    if off > 0 && gross > 0 {
                        add(
                            ChangePrice,
                            "discount",
                            &id,
                            (off as i128 * 10_000 / gross as i128) as i64,
                        );
                    }
                }
            }
            // The rows of a new document are covered by the document itself.
            "document_items" | "document_charges" | "coupon_uses" | "prescriptions" => {
                if !in_event("documents", op.text("document_id")) {
                    add(Books, "document", &id, 0);
                }
            }
            "document_links" | "item_batches" | "item_serials" | "receipt_faults" => {
                if !has_documents {
                    add(Books, "document", &id, 0);
                }
            }
            "document_status" => {
                if !op.is_insert() {
                    let t = facts.documents.get(&id).map_or("", |d| d.doc_type.as_str());
                    let own_step = op.sets("closed_ms") && !op.sets("cancelled_ms");
                    match sells(t) {
                        r if own_step => add(r, "document", &id, 0),
                        Sell | SellReturn | ReceiveMoney | PayBack => {
                            add(SellCancel, "cancel", &id, 0)
                        }
                        r => add(r, "document", &id, 0),
                    }
                }
            }
            "payments" => {
                let amount = op.number("amount_paise").unwrap_or(0);
                match (
                    op.text("side") == Some("supplier"),
                    op.text("direction") == Some("out"),
                ) {
                    (false, false) => add(ReceiveMoney, "payment", &id, 0),
                    (false, true) => add(PayBack, "refund", &id, amount),
                    (true, true) => add(PaySupplier, "payment", &id, amount),
                    (true, false) => add(PaySupplier, "payment", &id, 0),
                }
            }
            "payment_status" => {
                let by_document = ops
                    .iter()
                    .any(|o| o.table == "document_status" && o.sets("cancelled_ms"));
                if op.sets("cancelled_ms") && !op.is_insert() && !by_document {
                    add(CancelPayment, "cancel", &id, 0);
                }
            }
            "settlements" => {
                if !has_documents && !any("payments") {
                    let supplier = ["credit_document_id", "debit_document_id"]
                        .iter()
                        .any(|c| op.text(c).is_some_and(|d| facts.is_supplier_doc(d)));
                    let undone = ops
                        .iter()
                        .any(|o| o.table == "payment_status" && o.sets("cancelled_ms"));
                    if supplier {
                        add(PaySupplier, "payment", &id, 0);
                    } else if !undone {
                        add(ReceiveMoney, "payment", &id, 0);
                    }
                }
            }
            "cheques" => {
                if !op.is_insert() {
                    add(Bank, "cheque", &id, 0);
                }
            }
            "journal_entries" => {
                let source = op.text("source_id");
                let covered = match op.text("source_type").unwrap_or_default() {
                    "document" => in_event("documents", source),
                    "document_cancel" | "document_close" => cancels_document(source),
                    "payment" => in_event("payments", source),
                    "payment_cancel" => ops
                        .iter()
                        .any(|o| o.table == "payment_status" && Some(o.id().as_str()) == source),
                    "settlement" => any("settlements"),
                    "expense" => in_event("expenses", source),
                    "expense_cancel" => ops.iter().any(|o| o.table == "expense_status"),
                    "stock" => any("inventory_movements"),
                    "transfer" => ops.iter().any(|o| o.table == "transfers"),
                    "cheque" => ops.iter().any(|o| o.table == "cheques"),
                    "shift" => ops.iter().any(|o| o.table == "cash_shifts"),
                    "year_close" => ops.iter().any(|o| o.table == "financial_years"),
                    _ => false,
                };
                if !covered {
                    add(Books, "journal", &id, 0);
                }
            }
            "journal_lines" => {
                if !in_event("journal_entries", op.text("entry_id")) {
                    add(Books, "journal", &id, 0);
                }
            }
            "inventory_movements" => {
                let doc = op.text("document_id");
                let covered =
                    in_event("documents", doc) || (doc.is_some() && cancels_document(doc));
                match op.text("kind").unwrap_or_default() {
                    _ if covered => {}
                    "opening" => add(
                        EditProducts,
                        "product",
                        op.text("product_id").unwrap_or_default(),
                        0,
                    ),
                    "transfer_out" | "transfer_in" => add(MoveStock, "stock", &id, 0),
                    "count" => add(CountStock, "stock", &id, 0),
                    _ => add(
                        AdjustStock,
                        "stock",
                        op.text("product_id").unwrap_or_default(),
                        0,
                    ),
                }
            }
            "transfers" | "transfer_items" => add(MoveStock, "stock", "", 0),
            "stock_counts" | "stock_count_items" => add(CountStock, "stock", "", 0),
            "stock_levels" => add(EditProducts, "product", &id, 0),
            // Batches and serial numbers move with the goods. Changing one by hand is stock work.
            "batches" => {
                if !op.is_insert() && !any("documents") {
                    add(AdjustStock, "batch", &id, 0);
                }
            }
            "serials" => {
                if !any("inventory_movements") {
                    add(AdjustStock, "stock", &id, 0);
                }
            }
            "parties" => {
                if op.is_insert()
                    || touches(&[
                        "is_customer",
                        "is_supplier",
                        "credit_limit_paise",
                        "credit_days",
                        "price_list_id",
                    ])
                {
                    add(EditParties, "party", &id, 0);
                } else if touches(&["is_customer", "is_supplier"]) {
                    add(EditCredit, "party", &id, 0);
                }
                let own = |c: &str| {
                    op.new
                        .as_ref()
                        .and_then(|n| n.get(c))
                        .is_some_and(|v| !v.is_null())
                };
                if op.is_insert() && (own("credit_limit_paise") || own("price_list_id")) {
                    add(EditCredit, "party", &id, 0);
                }
            }
            "products" => {
                let prices = [
                    "selling_price_e4",
                    "mrp_paise",
                    "price_includes_tax",
                    "tax_category_code",
                ];
                let bought = any("documents");
                if op.is_insert() || touches(&[&prices[..], &["purchase_price_e4"]].concat()) {
                    add(EditProducts, "product", &id, 0);
                }
                if !op.is_insert() && prices.iter().any(|c| op.sets(c)) {
                    add(EditPrices, "price", &id, 0);
                }
                if !op.is_insert() && op.sets("purchase_price_e4") && !bought {
                    add(EditPrices, "price", &id, 0);
                }
            }
            "product_units" | "combo_items" | "medicine_details" => {
                add(EditProducts, "product", "", 0)
            }
            "price_lists" | "price_list_items" | "schemes" | "coupons" => {
                add(EditPrices, "price", "", 0)
            }
            "expenses" | "expense_status" => add(Expenses, "expense", "", 0),
            "bank_accounts" | "bank_statement_lines" | "reconciliations" => {
                add(Bank, "bank", "", 0)
            }
            // Accounts that come with the app are added by whichever device is updated first.
            "accounts" if op.is_insert() && op.number("is_system") == Some(1) => {}
            "accounts" | "journal_vouchers" | "journal_voucher_status" => {
                if !ops
                    .iter()
                    .any(|o| ["cash_shifts", "financial_years"].contains(&o.table.as_str()))
                {
                    add(Books, "journal", "", 0);
                }
            }
            "cash_shifts" => add(CashShift, "shift", "", 0),
            "financial_years" | "period_locks" => add(LockBooks, "books", "", 0),
            "gst_returns" => add(Gst, "gst", "", 0),
            "transport_details" | "government_numbers" => {
                if !in_event("documents", op.text("document_id")) {
                    add(
                        Sell,
                        "document",
                        op.text("document_id").unwrap_or_default(),
                        0,
                    );
                }
            }
            "organizations" | "gst_registrations" | "branches" | "warehouses" | "org_settings" => {
                add(Settings, "settings", "", 0)
            }
            "users" | "custom_roles" => add(Staff, "staff", "", 0),
            // A device moves itself to another branch. Everything else about devices is staff work.
            "devices" => {
                if op.is_insert() || touches(&["branch_id"]) {
                    add(Staff, "staff", "", 0);
                }
            }
            // Everybody with tasks may mark a day and finish a task. Targets are set by the owner.
            "tasks" => add(Tasks, "task", "", 0),
            // Everybody marks the own day once. What is there already is changed by a manager.
            "attendance" => {
                let person = op
                    .text("user_id")
                    .filter(|_| op.is_insert())
                    .unwrap_or_default();
                add(Tasks, "attendance", person, 0);
            }
            "targets" => add(Approve, "target", "", 0),
            "approvals" => {
                if op.sets("answer") && op.text("answer").is_some() {
                    add(Approve, "approval", &id, 0);
                }
            }
            "attention" => {
                if op.is_insert() {
                    add(Books, "journal", &id, 0);
                }
            }
            "import_runs" | "import_rows" => {}
            // Written by every action, and checked for the right person and device elsewhere.
            "audit_logs" | "health_access_log" | "files" | "attachments" | "drafts" => {}
            _ => add(Staff, "unknown", &op.table, 0),
        }
    }
    out
}

/// Whether the approved list, as saved in an approval, allows everything that is missing.
pub fn covered(missing: &[Need], approved: &Value) -> bool {
    let list = approved.as_array().map(Vec::as_slice).unwrap_or_default();
    missing.iter().all(|n| {
        list.iter().any(|a| {
            a["right"] == json!(n.right)
                && a["what"] == n.what
                && a["amount"].as_i64().unwrap_or(0) >= n.amount
        })
    })
}
