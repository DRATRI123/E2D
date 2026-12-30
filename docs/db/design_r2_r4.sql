-- DESIGN, NOT A MIGRATION. Tables planned for R2, R3 and R4 on top of 0001_core.sql.
-- A test applies this file to a real database, so the design is known to fit.
-- Each release turns its part into a numbered migration and may still improve it.
-- Same units as R1: *_paise, *_e4 price, *_e3 quantity, *_bp rate, *_ms UTC time.

-- ================================ R2: daily billing ================================
INSERT INTO doc_types VALUES ('pro_forma'),('quotation'),('estimate'),('sales_order'),
  ('delivery_challan'),('credit_note'),('sales_debit_note'),('receipt_voucher'),('refund_voucher');
INSERT INTO movement_kinds VALUES ('sales_return'),('challan_out'),('challan_back');
INSERT INTO journal_sources VALUES ('expense'),('money_transfer'),('opening'),('payment_reversal'),('fy_opening');

-- A draft has no number and touches neither stock nor ledger. Hold and resume uses the same table.
CREATE TABLE drafts (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  doc_type TEXT NOT NULL REFERENCES doc_types(code),
  owner_device_id TEXT NOT NULL REFERENCES devices(id),
  body_json TEXT NOT NULL CHECK (json_valid(body_json)),
  updated_ms INTEGER NOT NULL
) STRICT;

-- Quotation -> order -> challan -> invoice, invoice -> credit note. Line links allow part quantities.
CREATE TABLE document_links (
  from_item_id TEXT NOT NULL REFERENCES document_items(id),
  to_item_id TEXT NOT NULL REFERENCES document_items(id),
  relation TEXT NOT NULL CHECK (relation IN ('converted','returned','corrected')),
  qty_e3 INTEGER NOT NULL CHECK (qty_e3 > 0),
  PRIMARY KEY (from_item_id, to_item_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX document_links_to ON document_links (to_item_id);

ALTER TABLE documents ADD COLUMN due_date TEXT;
ALTER TABLE documents ADD COLUMN terms TEXT NOT NULL DEFAULT '';
ALTER TABLE documents ADD COLUMN original_document_id TEXT REFERENCES documents(id);

-- Money can now also go out. A wrong payment is reversed, never edited.
ALTER TABLE payments ADD COLUMN direction TEXT NOT NULL DEFAULT 'in' CHECK (direction IN ('in','out'));
ALTER TABLE payments ADD COLUMN reverses_id TEXT REFERENCES payments(id);
CREATE UNIQUE INDEX payments_one_reversal ON payments (reverses_id) WHERE reverses_id IS NOT NULL;
-- Time of an allocation: an advance is received first and used against a bill later.
CREATE TABLE advance_uses (
  id TEXT PRIMARY KEY,
  payment_id TEXT NOT NULL REFERENCES payments(id),
  document_id TEXT NOT NULL REFERENCES documents(id),
  amount_paise INTEGER NOT NULL CHECK (amount_paise <> 0),
  reverses_id TEXT UNIQUE REFERENCES advance_uses(id),
  created_ms INTEGER NOT NULL
) STRICT;
CREATE INDEX advance_uses_document ON advance_uses (document_id);

CREATE TABLE expenses (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  account_id TEXT NOT NULL REFERENCES accounts(id),
  party_id TEXT REFERENCES parties(id),
  expense_date TEXT NOT NULL,
  method TEXT NOT NULL,
  amount_paise INTEGER NOT NULL CHECK (amount_paise > 0),
  tax_paise INTEGER NOT NULL DEFAULT 0,
  notes TEXT NOT NULL DEFAULT '',
  reverses_id TEXT UNIQUE REFERENCES expenses(id),
  created_ms INTEGER NOT NULL
) STRICT;
CREATE INDEX expenses_by_date ON expenses (org_id, expense_date);

CREATE TABLE print_templates (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  paper TEXT NOT NULL CHECK (paper IN ('a4','a5','80mm','58mm')),
  settings_json TEXT NOT NULL CHECK (json_valid(settings_json)),
  updated_ms INTEGER NOT NULL
) STRICT;

-- Files are stored once by content hash.
CREATE TABLE attachments (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  entity TEXT NOT NULL,
  entity_id TEXT NOT NULL,
  sha256 TEXT NOT NULL CHECK (length(sha256) = 64),
  mime TEXT NOT NULL,
  bytes INTEGER NOT NULL CHECK (bytes > 0),
  created_ms INTEGER NOT NULL
) STRICT;
CREATE INDEX attachments_entity ON attachments (entity, entity_id);

-- An import can be undone while nothing uses its rows.
CREATE TABLE import_runs (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  entity TEXT NOT NULL,
  file_name TEXT NOT NULL,
  row_count INTEGER NOT NULL,
  undone_ms INTEGER,
  created_ms INTEGER NOT NULL
) STRICT;
CREATE TABLE import_rows (
  run_id TEXT NOT NULL REFERENCES import_runs(id),
  row_no INTEGER NOT NULL,
  entity_id TEXT,
  error TEXT NOT NULL DEFAULT '',
  PRIMARY KEY (run_id, row_no)
) STRICT, WITHOUT ROWID;

CREATE TABLE backups (
  id TEXT PRIMARY KEY,
  target TEXT NOT NULL,
  sha256 TEXT NOT NULL,
  bytes INTEGER NOT NULL,
  opened_ok INTEGER NOT NULL CHECK (opened_ok IN (0,1)),
  created_ms INTEGER NOT NULL
) STRICT;

-- =========================== R3: purchases, stock, accounts ===========================
INSERT INTO doc_types VALUES ('purchase_order'),('goods_receipt'),('purchase_invoice'),
  ('purchase_return'),('self_invoice'),('payment_voucher'),('packing_list');
INSERT INTO movement_kinds VALUES ('purchase'),('purchase_return'),('transfer_out'),('transfer_in'),
  ('damage'),('expiry'),('sample'),('free'),('count_correction');
INSERT INTO journal_sources VALUES ('manual'),('contra'),('cheque_bounce'),('year_close');

CREATE TABLE categories (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  kind TEXT NOT NULL CHECK (kind IN ('category','group','brand','manufacturer')),
  parent_id TEXT REFERENCES categories(id),
  name TEXT NOT NULL,
  name_alt TEXT NOT NULL DEFAULT '',
  archived INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE TABLE product_categories (
  product_id TEXT NOT NULL REFERENCES products(id),
  category_id TEXT NOT NULL REFERENCES categories(id),
  PRIMARY KEY (product_id, category_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE product_variants (
  id TEXT PRIMARY KEY,
  product_id TEXT NOT NULL REFERENCES products(id),
  options_json TEXT NOT NULL CHECK (json_valid(options_json)),
  barcode TEXT NOT NULL DEFAULT '',
  archived INTEGER NOT NULL DEFAULT 0
) STRICT;
-- 1 box = 10 strips = 100 tablets: each unit holds a whole number of base units (×1000).
CREATE TABLE product_units (
  product_id TEXT NOT NULL REFERENCES products(id),
  unit TEXT NOT NULL,
  base_qty_e3 INTEGER NOT NULL CHECK (base_qty_e3 > 0),
  barcode TEXT NOT NULL DEFAULT '',
  selling_price_e4 INTEGER,
  PRIMARY KEY (product_id, unit)
) STRICT, WITHOUT ROWID;

CREATE TABLE price_lists (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  name TEXT NOT NULL,
  valid_from TEXT NOT NULL,
  valid_to TEXT,
  archived INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE TABLE price_list_items (
  price_list_id TEXT NOT NULL REFERENCES price_lists(id),
  product_id TEXT NOT NULL REFERENCES products(id),
  min_qty_e3 INTEGER NOT NULL DEFAULT 1 CHECK (min_qty_e3 > 0),
  price_e4 INTEGER NOT NULL CHECK (price_e4 >= 0),
  PRIMARY KEY (price_list_id, product_id, min_qty_e3)
) STRICT, WITHOUT ROWID;
CREATE TABLE combo_items (
  combo_product_id TEXT NOT NULL REFERENCES products(id),
  product_id TEXT NOT NULL REFERENCES products(id),
  qty_e3 INTEGER NOT NULL CHECK (qty_e3 > 0),
  PRIMARY KEY (combo_product_id, product_id),
  CHECK (combo_product_id <> product_id)
) STRICT, WITHOUT ROWID;
CREATE TABLE schemes (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  product_id TEXT NOT NULL REFERENCES products(id),
  buy_qty_e3 INTEGER NOT NULL CHECK (buy_qty_e3 > 0),
  free_qty_e3 INTEGER NOT NULL CHECK (free_qty_e3 > 0),
  valid_from TEXT NOT NULL,
  valid_to TEXT
) STRICT;

CREATE TABLE batches (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  product_id TEXT NOT NULL REFERENCES products(id),
  batch_no TEXT NOT NULL,
  made_on TEXT,
  expires_on TEXT,
  mrp_paise INTEGER CHECK (mrp_paise > 0),
  recalled_ms INTEGER,
  UNIQUE (product_id, batch_no)
) STRICT;
CREATE INDEX batches_expiry ON batches (org_id, expires_on) WHERE expires_on IS NOT NULL;
CREATE TABLE serials (
  id TEXT PRIMARY KEY,
  product_id TEXT NOT NULL REFERENCES products(id),
  serial_no TEXT NOT NULL,
  UNIQUE (product_id, serial_no)
) STRICT;

ALTER TABLE inventory_movements ADD COLUMN variant_id TEXT REFERENCES product_variants(id);
ALTER TABLE inventory_movements ADD COLUMN batch_id TEXT REFERENCES batches(id);
ALTER TABLE inventory_movements ADD COLUMN serial_id TEXT REFERENCES serials(id);
ALTER TABLE document_items ADD COLUMN batch_id TEXT REFERENCES batches(id);
-- The summary gets finer keys. It holds nothing of its own, so it is dropped and rebuilt.
CREATE TABLE batch_balances (
  warehouse_id TEXT NOT NULL REFERENCES warehouses(id),
  batch_id TEXT NOT NULL REFERENCES batches(id),
  qty_e3 INTEGER NOT NULL,
  PRIMARY KEY (warehouse_id, batch_id)
) STRICT, WITHOUT ROWID;
CREATE TABLE reorder_levels (
  warehouse_id TEXT NOT NULL REFERENCES warehouses(id),
  product_id TEXT NOT NULL REFERENCES products(id),
  min_e3 INTEGER NOT NULL DEFAULT 0,
  max_e3 INTEGER,
  rack TEXT NOT NULL DEFAULT '',
  PRIMARY KEY (warehouse_id, product_id)
) STRICT, WITHOUT ROWID;
-- FIFO only: what is left of each receipt.
CREATE TABLE cost_layers (
  movement_id TEXT PRIMARY KEY REFERENCES inventory_movements(id),
  left_qty_e3 INTEGER NOT NULL CHECK (left_qty_e3 >= 0),
  left_value_paise INTEGER NOT NULL
) STRICT;

CREATE TABLE transfers (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  from_warehouse_id TEXT NOT NULL REFERENCES warehouses(id),
  to_warehouse_id TEXT NOT NULL REFERENCES warehouses(id),
  sent_ms INTEGER NOT NULL,
  received_ms INTEGER,
  CHECK (from_warehouse_id <> to_warehouse_id)
) STRICT;
CREATE TABLE stock_counts (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  warehouse_id TEXT NOT NULL REFERENCES warehouses(id),
  started_ms INTEGER NOT NULL,
  finished_ms INTEGER
) STRICT;
CREATE TABLE stock_count_items (
  count_id TEXT NOT NULL REFERENCES stock_counts(id),
  product_id TEXT NOT NULL REFERENCES products(id),
  batch_id TEXT NOT NULL DEFAULT '',
  expected_e3 INTEGER NOT NULL,
  counted_e3 INTEGER,
  PRIMARY KEY (count_id, product_id, batch_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE financial_years (
  org_id TEXT NOT NULL REFERENCES organizations(id),
  fy TEXT NOT NULL,
  locked_until TEXT,
  closed_ms INTEGER,
  PRIMARY KEY (org_id, fy)
) STRICT, WITHOUT ROWID;
CREATE TRIGGER journal_period_lock BEFORE INSERT ON journal_entries
  WHEN EXISTS (SELECT 1 FROM financial_years f WHERE f.org_id = NEW.org_id AND NEW.entry_date <= f.locked_until)
  BEGIN SELECT RAISE(ABORT, 'this period is locked'); END;

CREATE TABLE bank_accounts (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  account_id TEXT NOT NULL UNIQUE REFERENCES accounts(id),
  bank_name TEXT NOT NULL,
  number_last4 TEXT NOT NULL CHECK (length(number_last4) <= 4)
) STRICT;
CREATE TABLE bank_statement_lines (
  id TEXT PRIMARY KEY,
  bank_account_id TEXT NOT NULL REFERENCES bank_accounts(id),
  line_date TEXT NOT NULL,
  details TEXT NOT NULL,
  amount_paise INTEGER NOT NULL CHECK (amount_paise <> 0),
  -- Importing the same file twice adds nothing.
  fingerprint TEXT NOT NULL,
  UNIQUE (bank_account_id, fingerprint)
) STRICT;
CREATE TABLE reconciliations (
  statement_line_id TEXT NOT NULL REFERENCES bank_statement_lines(id),
  journal_entry_id TEXT NOT NULL REFERENCES journal_entries(id),
  confirmed_by TEXT NOT NULL REFERENCES users(id),
  confirmed_ms INTEGER NOT NULL,
  PRIMARY KEY (statement_line_id, journal_entry_id)
) STRICT, WITHOUT ROWID;
CREATE TABLE cheques (
  payment_id TEXT PRIMARY KEY REFERENCES payments(id),
  cheque_no TEXT NOT NULL,
  cheque_date TEXT NOT NULL,
  state TEXT NOT NULL CHECK (state IN ('held','deposited','cleared','bounced')),
  updated_ms INTEGER NOT NULL
) STRICT;
CREATE TABLE cash_shifts (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  device_id TEXT NOT NULL REFERENCES devices(id),
  user_id TEXT NOT NULL REFERENCES users(id),
  opened_ms INTEGER NOT NULL,
  opening_paise INTEGER NOT NULL,
  closed_ms INTEGER,
  counted_paise INTEGER
) STRICT;
CREATE UNIQUE INDEX one_open_shift ON cash_shifts (device_id) WHERE closed_ms IS NULL;

-- 'accepted' needs the official reply, so the IRN or bill number and the reply are required.
CREATE TABLE government_filings (
  id TEXT PRIMARY KEY,
  document_id TEXT NOT NULL REFERENCES documents(id),
  kind TEXT NOT NULL CHECK (kind IN ('einvoice','eway_bill')),
  state TEXT NOT NULL CHECK (state IN ('json_made','sent','accepted','refused','cancelled')),
  official_number TEXT,
  request_json TEXT NOT NULL CHECK (json_valid(request_json)),
  reply_json TEXT CHECK (reply_json IS NULL OR json_valid(reply_json)),
  updated_ms INTEGER NOT NULL,
  CHECK (state <> 'accepted' OR (official_number IS NOT NULL AND reply_json IS NOT NULL))
) STRICT;

-- Pharmacy and Ayurveda packs.
CREATE TABLE medicine_details (
  product_id TEXT PRIMARY KEY REFERENCES products(id),
  salt TEXT NOT NULL DEFAULT '',
  schedule TEXT NOT NULL DEFAULT '',
  dose_form TEXT NOT NULL DEFAULT '',
  licence_no TEXT NOT NULL DEFAULT ''
) STRICT;
CREATE TABLE prescriptions (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  party_id TEXT NOT NULL REFERENCES parties(id),
  document_id TEXT REFERENCES documents(id),
  prescriber TEXT NOT NULL,
  prescriber_reg_no TEXT NOT NULL,
  created_ms INTEGER NOT NULL
) STRICT;

-- ================================ R4: server and team ================================
INSERT INTO roles VALUES ('manager'),('cashier'),('salesperson'),('storekeeper'),('accountant');
CREATE TABLE permissions (code TEXT PRIMARY KEY) STRICT, WITHOUT ROWID;
CREATE TABLE role_permissions (
  org_id TEXT NOT NULL REFERENCES organizations(id),
  role TEXT NOT NULL REFERENCES roles(code),
  permission TEXT NOT NULL REFERENCES permissions(code),
  PRIMARY KEY (org_id, role, permission)
) STRICT, WITHOUT ROWID;
CREATE TABLE memberships (
  user_id TEXT NOT NULL REFERENCES users(id),
  branch_id TEXT NOT NULL REFERENCES branches(id),
  role TEXT NOT NULL REFERENCES roles(code),
  ended_ms INTEGER,
  PRIMARY KEY (user_id, branch_id)
) STRICT, WITHOUT ROWID;
CREATE TABLE approvals (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  action TEXT NOT NULL,
  request_json TEXT NOT NULL CHECK (json_valid(request_json)),
  asked_by TEXT NOT NULL REFERENCES users(id),
  answered_by TEXT REFERENCES users(id),
  answer TEXT CHECK (answer IN ('approved','refused')),
  created_ms INTEGER NOT NULL,
  CHECK (answered_by IS NULL OR answered_by <> asked_by)
) STRICT;

-- What the server said about each event. The outbox row itself never changes.
CREATE TABLE sync_acks (
  event_id TEXT PRIMARY KEY REFERENCES sync_outbox(event_id),
  result TEXT NOT NULL CHECK (result IN ('accepted','already_done','rejected')),
  reason TEXT NOT NULL DEFAULT '',
  resolved_ms INTEGER,
  acked_ms INTEGER NOT NULL
) STRICT;
CREATE TABLE sync_inbox (
  event_id TEXT PRIMARY KEY,
  server_seq INTEGER NOT NULL UNIQUE,
  applied_ms INTEGER,
  problem TEXT NOT NULL DEFAULT '',
  payload_json TEXT NOT NULL CHECK (json_valid(payload_json))
) STRICT;
CREATE TABLE sync_cursors (stream TEXT PRIMARY KEY, server_seq INTEGER NOT NULL) STRICT, WITHOUT ROWID;
CREATE TABLE sync_conflicts (
  id TEXT PRIMARY KEY,
  entity TEXT NOT NULL,
  entity_id TEXT NOT NULL,
  field TEXT NOT NULL,
  mine TEXT NOT NULL,
  theirs TEXT NOT NULL,
  chosen TEXT,
  created_ms INTEGER NOT NULL
) STRICT;
