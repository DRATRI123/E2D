//! One rule for every table. A test in the storage crate fails when a table has no rule.
use Mode::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Rows are added and never changed or removed: bills, payments, ledger, stock movements.
    /// Only the columns in `once` and `latest` may change later.
    Append,
    /// Rows can be edited on several devices. Edits are merged column by column.
    Edit,
    /// Belongs to one device until another one takes it over.
    Draft,
}

/// What happens when two devices changed the same column without knowing of each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// Both values are kept and a person decides.
    Ask,
    /// The value of the server stays. The other one is shown for information.
    ServerWins,
    /// A step that happens once, such as a cancellation. The second one is refused.
    Once,
    /// The change that reaches the server last stays. Used where order does no harm.
    Latest,
}

#[derive(Debug)]
pub struct Table {
    pub name: &'static str,
    pub key: &'static [&'static str],
    pub mode: Mode,
    pub server_wins: &'static [&'static str],
    pub once: &'static [&'static str],
    pub latest: &'static [&'static str],
    /// Worked out from other rows on every device, so never sent.
    pub derived: &'static [&'static str],
}

impl Table {
    pub fn rule(&self, column: &str) -> Rule {
        if self.once.contains(&column) {
            Rule::Once
        } else if self.latest.contains(&column) || column == "updated_ms" {
            Rule::Latest
        } else if self.server_wins.contains(&column) {
            Rule::ServerWins
        } else {
            Rule::Ask
        }
    }
}

const fn append(name: &'static str, key: &'static [&'static str]) -> Table {
    edit(name, key).with_mode(Append)
}

const fn edit(name: &'static str, key: &'static [&'static str]) -> Table {
    Table {
        name,
        key,
        mode: Edit,
        server_wins: &[],
        once: &[],
        latest: &[],
        derived: &[],
    }
}

impl Table {
    const fn with_mode(mut self, mode: Mode) -> Self {
        self.mode = mode;
        self
    }
    const fn server_wins(mut self, c: &'static [&'static str]) -> Self {
        self.server_wins = c;
        self
    }
    const fn once(mut self, c: &'static [&'static str]) -> Self {
        self.once = c;
        self
    }
    const fn latest(mut self, c: &'static [&'static str]) -> Self {
        self.latest = c;
        self
    }
    const fn derived(mut self, c: &'static [&'static str]) -> Self {
        self.derived = c;
        self
    }
}

const ID: &[&str] = &["id"];
const DOC: &[&str] = &["document_id"];

/// All tables that travel, parents before children. Rows are written in this order.
pub static TABLES: &[Table] = &[
    edit("organizations", ID).latest(&["created_ms"]),
    edit("gst_registrations", ID),
    edit("branches", ID),
    edit("warehouses", ID),
    edit("custom_roles", ID).server_wins(&["rights_json", "limits_json"]),
    edit("users", ID).server_wins(&["role", "custom_role_id", "scope", "branch_id", "ended_ms"]),
    edit("devices", ID).latest(&["branch_id", "removed_ms", "name", "user_id"]),
    // Before and after are in the event itself, so they are not sent twice.
    append("audit_logs", ID).derived(&["before_json", "after_json"]),
    edit("org_settings", &["org_id", "key"]),
    edit("accounts", ID),
    edit("bank_accounts", &["account_id"]),
    edit("price_lists", ID).server_wins(&["percent_off_bp"]),
    edit("parties", ID)
        .server_wins(&["credit_limit_paise", "credit_days"])
        .latest(&["is_customer", "is_supplier", "created_ms"])
        .derived(&["search_text", "search_key"]),
    edit("products", ID)
        .server_wins(&[
            "selling_price_e4",
            "mrp_paise",
            "tax_category_code",
            "price_includes_tax",
        ])
        .latest(&["purchase_price_e4", "created_ms"])
        .derived(&["search_text", "search_key"]),
    edit("product_units", &["product_id", "unit"]).server_wins(&["selling_price_e4"]),
    edit("combo_items", &["combo_id", "product_id"]),
    edit(
        "price_list_items",
        &["price_list_id", "product_id", "min_qty_e3"],
    )
    .server_wins(&["price_e4"]),
    edit("schemes", ID),
    edit("coupons", ID),
    edit("medicine_details", &["product_id"]),
    edit("batches", ID),
    edit("serials", ID).latest(&["warehouse_id"]),
    edit("stock_levels", &["warehouse_id", "product_id"]),
    append("documents", ID),
    append("document_items", ID),
    append("document_charges", &["document_id", "line_no"]),
    append("document_status", DOC)
        .once(&["cancelled_ms", "closed_ms"])
        .latest(&["cancel_reason"])
        .derived(&["paid_paise"]),
    append("document_links", &["from_item_id", "to_item_id"]),
    append("item_batches", &["item_id", "batch_id"]),
    append("item_serials", &["item_id", "serial_id"]),
    append("receipt_faults", &["item_id"]),
    append("coupon_uses", DOC),
    append("prescriptions", DOC),
    edit("transport_details", DOC),
    edit("government_numbers", &["document_id", "kind", "number"]).latest(&["cancelled_ms"]),
    append("transfers", ID).once(&["received_ms"]),
    append("transfer_items", &["transfer_id", "line_no"]),
    append("stock_counts", ID).once(&["finished_ms"]),
    edit("stock_count_items", &["count_id", "product_id", "batch_id"]).latest(&["expected_e3"]),
    append("inventory_movements", ID),
    append("payments", ID),
    append("payment_status", &["payment_id"])
        .once(&["cancelled_ms"])
        .latest(&["cancel_reason"])
        .derived(&["used_paise"]),
    edit("cheques", &["payment_id"])
        .once(&["state"])
        .latest(&["cheque_date"]),
    append("settlements", ID),
    append("expenses", ID),
    append("expense_status", &["expense_id"])
        .once(&["cancelled_ms"])
        .latest(&["cancel_reason"]),
    append("journal_vouchers", ID),
    append("journal_voucher_status", &["voucher_id"])
        .once(&["cancelled_ms"])
        .latest(&["cancel_reason"]),
    append("journal_entries", ID).derived(&["posted"]),
    append("journal_lines", &["entry_id", "line_no"]),
    append("bank_statement_lines", ID),
    edit(
        "reconciliations",
        &["statement_line_id", "journal_entry_id"],
    )
    .latest(&["user_id", "confirmed_ms"]),
    append("cash_shifts", ID).once(&["closed_ms"]).latest(&[
        "expected_paise",
        "counted_paise",
        "notes",
    ]),
    edit(
        "gst_returns",
        &["gst_registration_id", "form", "period_from", "period_to"],
    )
    .latest(&["file_made_ms"]),
    edit("financial_years", &["org_id", "fy"]).once(&["closed_ms"]),
    edit("period_locks", &["org_id"]).latest(&["locked_until"]),
    append("files", &["sha256"]).derived(&["content"]),
    append("attachments", ID).latest(&["removed_ms"]),
    append("health_access_log", ID),
    append("import_runs", ID).latest(&["undone_ms"]),
    append("import_rows", &["run_id", "row_no"]),
    edit("attendance", ID),
    edit("tasks", ID).latest(&["done_ms", "done_by"]),
    edit("targets", ID),
    append("approvals", ID)
        .once(&["answer", "used_ms"])
        .latest(&["answered_by", "answered_ms", "note"]),
    append("attention", ID)
        .once(&["resolved_ms"])
        .latest(&["resolved_by", "chosen", "other_json"]),
    edit("drafts", ID).with_mode(Draft),
];

/// Tables that never leave the device: settings of the phone, lists that come with the app,
/// totals that every device works out itself, and the state of the sync.
pub static NOT_SENT: &[&str] = &[
    "schema_migrations",
    "local_settings",
    "number_series",
    "doc_types",
    "movement_kinds",
    "journal_sources",
    "roles",
    "tax_categories",
    "tax_rules",
    "stock_balances",
    "batch_balances",
    "account_balances",
    "cost_layers",
    "reservations",
    "sync_outbox",
    "sync_state",
    "sync_shadow",
    "sync_inbox",
];

pub fn table(name: &str) -> Option<&'static Table> {
    TABLES.iter().find(|t| t.name == name)
}

/// Place of a table in the writing order.
pub fn order(name: &str) -> usize {
    TABLES
        .iter()
        .position(|t| t.name == name)
        .unwrap_or(TABLES.len())
}
