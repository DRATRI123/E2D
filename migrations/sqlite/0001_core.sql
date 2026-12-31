-- BusinessOS core tables for R1.
-- Money: *_paise. Unit price: *_e4 (4 decimals). Quantity: *_e3 (3 decimals). Rate: *_bp.
-- Time: *_ms, UTC milliseconds. Business dates: TEXT yyyy-mm-dd.

-- Allowed kinds are rows, not CHECK lists: a later release adds rows without rebuilding big tables.
CREATE TABLE doc_types (code TEXT PRIMARY KEY) STRICT, WITHOUT ROWID;
INSERT INTO doc_types VALUES ('tax_invoice'),('bill_of_supply');
CREATE TABLE movement_kinds (code TEXT PRIMARY KEY) STRICT, WITHOUT ROWID;
INSERT INTO movement_kinds VALUES ('opening'),('sale'),('sale_cancel'),('adjustment');
CREATE TABLE journal_sources (code TEXT PRIMARY KEY) STRICT, WITHOUT ROWID;
INSERT INTO journal_sources VALUES ('document'),('document_cancel'),('payment'),('stock');
CREATE TABLE roles (code TEXT PRIMARY KEY) STRICT, WITHOUT ROWID;
INSERT INTO roles VALUES ('owner');

CREATE TABLE organizations (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL CHECK (length(trim(name)) > 0),
  name_alt TEXT NOT NULL DEFAULT '',
  business_type TEXT NOT NULL DEFAULT 'retail',
  address TEXT NOT NULL DEFAULT '',
  phone TEXT NOT NULL DEFAULT '',
  currency TEXT NOT NULL DEFAULT 'INR',
  tz_offset_min INTEGER NOT NULL DEFAULT 330,
  created_ms INTEGER NOT NULL,
  updated_ms INTEGER NOT NULL
) STRICT;

CREATE TABLE gst_registrations (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  registration_type TEXT NOT NULL CHECK (registration_type IN ('regular','composition','unregistered')),
  gstin TEXT NOT NULL DEFAULT '',
  state_code TEXT,
  updated_ms INTEGER NOT NULL
) STRICT;

CREATE TABLE branches (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  gst_registration_id TEXT NOT NULL REFERENCES gst_registrations(id),
  name TEXT NOT NULL
) STRICT;

CREATE TABLE warehouses (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  branch_id TEXT NOT NULL REFERENCES branches(id),
  name TEXT NOT NULL
) STRICT;

CREATE TABLE devices (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  branch_id TEXT NOT NULL REFERENCES branches(id),
  name TEXT NOT NULL,
  series TEXT NOT NULL,
  UNIQUE (org_id, series)
) STRICT;

CREATE TABLE users (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  name TEXT NOT NULL,
  role TEXT NOT NULL REFERENCES roles(code)
) STRICT;

-- Per-phone settings: language, theme, PIN hash. Not synced.
CREATE TABLE local_settings (key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT, WITHOUT ROWID;

CREATE TABLE number_series (
  org_id TEXT NOT NULL REFERENCES organizations(id),
  gst_registration_id TEXT NOT NULL REFERENCES gst_registrations(id),
  device_id TEXT NOT NULL REFERENCES devices(id),
  doc_type TEXT NOT NULL REFERENCES doc_types(code),
  fy TEXT NOT NULL,
  last_number INTEGER NOT NULL CHECK (last_number > 0),
  last_date TEXT NOT NULL,
  PRIMARY KEY (gst_registration_id, device_id, doc_type, fy)
) STRICT, WITHOUT ROWID;

CREATE TABLE tax_categories (
  code TEXT PRIMARY KEY,
  name_en TEXT NOT NULL,
  name_hi TEXT NOT NULL,
  exempt INTEGER NOT NULL CHECK (exempt IN (0,1)),
  sort INTEGER NOT NULL
) STRICT;

CREATE TABLE tax_rules (
  category_code TEXT NOT NULL REFERENCES tax_categories(code),
  effective_from TEXT NOT NULL,
  effective_to TEXT,
  rate_bp INTEGER NOT NULL CHECK (rate_bp BETWEEN 0 AND 10000),
  source TEXT NOT NULL,
  checked_on TEXT NOT NULL,
  PRIMARY KEY (category_code, effective_from)
) STRICT;

CREATE TABLE parties (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  is_customer INTEGER NOT NULL DEFAULT 1,
  is_supplier INTEGER NOT NULL DEFAULT 0,
  name TEXT NOT NULL CHECK (length(trim(name)) > 0),
  name_alt TEXT NOT NULL DEFAULT '',
  phone TEXT NOT NULL DEFAULT '',
  gstin TEXT NOT NULL DEFAULT '',
  state_code TEXT,
  address TEXT NOT NULL DEFAULT '',
  search_text TEXT NOT NULL,
  search_key TEXT NOT NULL,
  archived INTEGER NOT NULL DEFAULT 0,
  created_ms INTEGER NOT NULL,
  updated_ms INTEGER NOT NULL
) STRICT;
CREATE INDEX parties_by_name ON parties (org_id, archived, name COLLATE NOCASE, id);
CREATE UNIQUE INDEX parties_phone ON parties (org_id, phone) WHERE phone <> '' AND archived = 0;

CREATE TABLE products (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  name TEXT NOT NULL CHECK (length(trim(name)) > 0),
  name_alt TEXT NOT NULL DEFAULT '',
  barcode TEXT NOT NULL DEFAULT '',
  hsn TEXT NOT NULL DEFAULT '',
  unit TEXT NOT NULL,
  tax_category_code TEXT NOT NULL REFERENCES tax_categories(code),
  track_stock INTEGER NOT NULL CHECK (track_stock IN (0,1)),
  selling_price_e4 INTEGER NOT NULL CHECK (selling_price_e4 >= 0),
  price_includes_tax INTEGER NOT NULL CHECK (price_includes_tax IN (0,1)),
  purchase_price_e4 INTEGER NOT NULL DEFAULT 0 CHECK (purchase_price_e4 >= 0),
  mrp_paise INTEGER CHECK (mrp_paise > 0),
  low_stock_e3 INTEGER NOT NULL DEFAULT 0 CHECK (low_stock_e3 >= 0),
  search_text TEXT NOT NULL,
  search_key TEXT NOT NULL,
  archived INTEGER NOT NULL DEFAULT 0,
  created_ms INTEGER NOT NULL,
  updated_ms INTEGER NOT NULL
) STRICT;
CREATE INDEX products_by_name ON products (org_id, archived, name COLLATE NOCASE, id);
CREATE UNIQUE INDEX products_barcode ON products (org_id, barcode) WHERE barcode <> '' AND archived = 0;

CREATE TABLE documents (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  branch_id TEXT NOT NULL REFERENCES branches(id),
  gst_registration_id TEXT NOT NULL REFERENCES gst_registrations(id),
  device_id TEXT NOT NULL REFERENCES devices(id),
  user_id TEXT NOT NULL REFERENCES users(id),
  doc_type TEXT NOT NULL REFERENCES doc_types(code),
  number TEXT NOT NULL CHECK (length(number) BETWEEN 1 AND 16),
  fy TEXT NOT NULL,
  doc_date TEXT NOT NULL,
  party_id TEXT REFERENCES parties(id),
  registration_type TEXT NOT NULL,
  seller_json TEXT NOT NULL CHECK (json_valid(seller_json)),
  buyer_json TEXT NOT NULL CHECK (json_valid(buyer_json)),
  buyer_name TEXT NOT NULL,
  buyer_gstin TEXT NOT NULL,
  place_of_supply TEXT,
  supply TEXT NOT NULL CHECK (supply IN ('intra_state','inter_state','untaxed')),
  supply_reason TEXT NOT NULL,
  discount_paise INTEGER NOT NULL,
  taxable_paise INTEGER NOT NULL,
  cgst_paise INTEGER NOT NULL,
  sgst_paise INTEGER NOT NULL,
  igst_paise INTEGER NOT NULL,
  round_off_paise INTEGER NOT NULL,
  payable_paise INTEGER NOT NULL,
  notes TEXT NOT NULL DEFAULT '',
  created_ms INTEGER NOT NULL,
  UNIQUE (gst_registration_id, fy, number),
  CHECK (payable_paise = taxable_paise + cgst_paise + sgst_paise + igst_paise + round_off_paise)
) STRICT;
CREATE INDEX documents_by_date ON documents (org_id, doc_date, id);
CREATE INDEX documents_by_party ON documents (party_id, id);

CREATE TABLE document_items (
  id TEXT PRIMARY KEY,
  document_id TEXT NOT NULL REFERENCES documents(id),
  line_no INTEGER NOT NULL,
  product_id TEXT NOT NULL REFERENCES products(id),
  name TEXT NOT NULL,
  name_alt TEXT NOT NULL,
  hsn TEXT NOT NULL,
  unit TEXT NOT NULL,
  tax_category_code TEXT NOT NULL,
  qty_e3 INTEGER NOT NULL CHECK (qty_e3 > 0),
  free_qty_e3 INTEGER NOT NULL CHECK (free_qty_e3 >= 0),
  unit_price_e4 INTEGER NOT NULL,
  price_includes_tax INTEGER NOT NULL,
  rate_bp INTEGER NOT NULL,
  gross_paise INTEGER NOT NULL,
  line_discount_paise INTEGER NOT NULL,
  invoice_discount_paise INTEGER NOT NULL,
  taxable_paise INTEGER NOT NULL,
  cgst_paise INTEGER NOT NULL,
  sgst_paise INTEGER NOT NULL,
  igst_paise INTEGER NOT NULL,
  UNIQUE (document_id, line_no)
) STRICT;
CREATE INDEX document_items_product ON document_items (product_id);

-- The parts of a document that may change after it is final.
CREATE TABLE document_status (
  document_id TEXT PRIMARY KEY REFERENCES documents(id),
  paid_paise INTEGER NOT NULL DEFAULT 0 CHECK (paid_paise >= 0),
  cancelled_ms INTEGER,
  cancel_reason TEXT NOT NULL DEFAULT ''
) STRICT;

CREATE TABLE inventory_movements (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  warehouse_id TEXT NOT NULL REFERENCES warehouses(id),
  product_id TEXT NOT NULL REFERENCES products(id),
  kind TEXT NOT NULL REFERENCES movement_kinds(code),
  qty_e3 INTEGER NOT NULL CHECK (qty_e3 <> 0),
  value_paise INTEGER NOT NULL,
  document_id TEXT REFERENCES documents(id),
  user_id TEXT NOT NULL REFERENCES users(id),
  device_id TEXT NOT NULL REFERENCES devices(id),
  reason TEXT NOT NULL DEFAULT '',
  created_ms INTEGER NOT NULL
) STRICT;
CREATE INDEX inventory_by_product ON inventory_movements (product_id, id);
CREATE INDEX inventory_by_document ON inventory_movements (document_id) WHERE document_id IS NOT NULL;

-- Fast summary. Can be rebuilt from inventory_movements.
CREATE TABLE stock_balances (
  warehouse_id TEXT NOT NULL REFERENCES warehouses(id),
  product_id TEXT NOT NULL REFERENCES products(id),
  qty_e3 INTEGER NOT NULL,
  value_paise INTEGER NOT NULL,
  PRIMARY KEY (warehouse_id, product_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE accounts (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  code TEXT NOT NULL,
  name TEXT NOT NULL,
  kind TEXT NOT NULL CHECK (kind IN ('asset','liability','equity','income','expense')),
  is_system INTEGER NOT NULL DEFAULT 0,
  UNIQUE (org_id, code)
) STRICT;

CREATE TABLE journal_entries (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  entry_date TEXT NOT NULL,
  source_type TEXT NOT NULL REFERENCES journal_sources(code),
  source_id TEXT NOT NULL,
  reverses_id TEXT UNIQUE REFERENCES journal_entries(id),
  posted INTEGER NOT NULL DEFAULT 0 CHECK (posted IN (0,1)),
  created_ms INTEGER NOT NULL
) STRICT;
CREATE INDEX journal_by_source ON journal_entries (source_type, source_id);

CREATE TABLE journal_lines (
  entry_id TEXT NOT NULL REFERENCES journal_entries(id),
  line_no INTEGER NOT NULL,
  account_id TEXT NOT NULL REFERENCES accounts(id),
  party_id TEXT REFERENCES parties(id),
  debit_paise INTEGER NOT NULL CHECK (debit_paise >= 0),
  credit_paise INTEGER NOT NULL CHECK (credit_paise >= 0),
  PRIMARY KEY (entry_id, line_no),
  CHECK ((debit_paise = 0) <> (credit_paise = 0))
) STRICT, WITHOUT ROWID;
CREATE INDEX journal_lines_account ON journal_lines (account_id, party_id);

-- Fast summary, debit minus credit. Can be rebuilt from journal_lines.
CREATE TABLE account_balances (
  account_id TEXT PRIMARY KEY REFERENCES accounts(id),
  balance_paise INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

CREATE TABLE payments (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  party_id TEXT REFERENCES parties(id),
  pay_date TEXT NOT NULL,
  method TEXT NOT NULL CHECK (method IN ('cash','upi','bank','card','cheque')),
  amount_paise INTEGER NOT NULL CHECK (amount_paise > 0),
  reference TEXT NOT NULL DEFAULT '',
  user_id TEXT NOT NULL REFERENCES users(id),
  device_id TEXT NOT NULL REFERENCES devices(id),
  created_ms INTEGER NOT NULL
) STRICT;
CREATE INDEX payments_by_date ON payments (org_id, pay_date);

CREATE TABLE payment_allocations (
  payment_id TEXT NOT NULL REFERENCES payments(id),
  document_id TEXT NOT NULL REFERENCES documents(id),
  amount_paise INTEGER NOT NULL CHECK (amount_paise > 0),
  PRIMARY KEY (payment_id, document_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX allocations_by_document ON payment_allocations (document_id);

CREATE TABLE audit_logs (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL,
  user_id TEXT NOT NULL,
  device_id TEXT NOT NULL,
  action TEXT NOT NULL,
  entity TEXT NOT NULL,
  entity_id TEXT NOT NULL,
  before_json TEXT CHECK (before_json IS NULL OR json_valid(before_json)),
  after_json TEXT CHECK (after_json IS NULL OR json_valid(after_json)),
  reason TEXT NOT NULL DEFAULT '',
  created_ms INTEGER NOT NULL
) STRICT;
CREATE INDEX audit_by_entity ON audit_logs (entity, entity_id);

-- One row per change, written in the same transaction. seq gives the sending order.
-- The content of the event is its audit row, so it is stored once.
CREATE TABLE sync_outbox (
  seq INTEGER PRIMARY KEY AUTOINCREMENT,
  event_id TEXT NOT NULL UNIQUE REFERENCES audit_logs(id),
  org_id TEXT NOT NULL,
  branch_id TEXT NOT NULL,
  schema_version INTEGER NOT NULL
) STRICT;

-- Posted records can never be changed or removed.
CREATE TRIGGER documents_no_update BEFORE UPDATE ON documents
  BEGIN SELECT RAISE(ABORT, 'final documents cannot be changed'); END;
CREATE TRIGGER documents_no_delete BEFORE DELETE ON documents
  BEGIN SELECT RAISE(ABORT, 'final documents cannot be deleted'); END;
CREATE TRIGGER document_items_no_update BEFORE UPDATE ON document_items
  BEGIN SELECT RAISE(ABORT, 'final documents cannot be changed'); END;
CREATE TRIGGER document_items_no_delete BEFORE DELETE ON document_items
  BEGIN SELECT RAISE(ABORT, 'final documents cannot be deleted'); END;
CREATE TRIGGER document_status_no_delete BEFORE DELETE ON document_status
  BEGIN SELECT RAISE(ABORT, 'final documents cannot be deleted'); END;
CREATE TRIGGER document_status_no_uncancel BEFORE UPDATE ON document_status WHEN OLD.cancelled_ms IS NOT NULL
  BEGIN SELECT RAISE(ABORT, 'a cancelled document cannot be changed'); END;
CREATE TRIGGER movements_no_update BEFORE UPDATE ON inventory_movements
  BEGIN SELECT RAISE(ABORT, 'stock movements cannot be changed'); END;
CREATE TRIGGER movements_no_delete BEFORE DELETE ON inventory_movements
  BEGIN SELECT RAISE(ABORT, 'stock movements cannot be deleted'); END;
CREATE TRIGGER payments_no_update BEFORE UPDATE ON payments
  BEGIN SELECT RAISE(ABORT, 'payments cannot be changed'); END;
CREATE TRIGGER payments_no_delete BEFORE DELETE ON payments
  BEGIN SELECT RAISE(ABORT, 'payments cannot be deleted'); END;
CREATE TRIGGER allocations_no_update BEFORE UPDATE ON payment_allocations
  BEGIN SELECT RAISE(ABORT, 'payments cannot be changed'); END;
CREATE TRIGGER allocations_no_delete BEFORE DELETE ON payment_allocations
  BEGIN SELECT RAISE(ABORT, 'payments cannot be deleted'); END;
CREATE TRIGGER audit_no_update BEFORE UPDATE ON audit_logs
  BEGIN SELECT RAISE(ABORT, 'the change log cannot be changed'); END;
CREATE TRIGGER audit_no_delete BEFORE DELETE ON audit_logs
  BEGIN SELECT RAISE(ABORT, 'the change log cannot be deleted'); END;

-- A journal is written as unposted, filled with lines, then posted. Posting checks the balance.
CREATE TRIGGER journal_insert_unposted BEFORE INSERT ON journal_entries WHEN NEW.posted <> 0
  BEGIN SELECT RAISE(ABORT, 'journal must be posted after its lines'); END;
CREATE TRIGGER journal_post BEFORE UPDATE ON journal_entries
  BEGIN
    SELECT CASE
      WHEN OLD.posted = 1 THEN RAISE(ABORT, 'posted journals cannot be changed')
      WHEN (SELECT count(*) < 2 OR sum(debit_paise) <> sum(credit_paise)
            FROM journal_lines WHERE entry_id = OLD.id) THEN RAISE(ABORT, 'journal does not balance')
    END;
  END;
CREATE TRIGGER journal_no_delete BEFORE DELETE ON journal_entries
  BEGIN SELECT RAISE(ABORT, 'journals cannot be deleted'); END;
CREATE TRIGGER journal_lines_only_unposted BEFORE INSERT ON journal_lines
  WHEN (SELECT posted FROM journal_entries WHERE id = NEW.entry_id) = 1
  BEGIN SELECT RAISE(ABORT, 'posted journals cannot be changed'); END;
CREATE TRIGGER journal_lines_no_update BEFORE UPDATE ON journal_lines
  BEGIN SELECT RAISE(ABORT, 'posted journals cannot be changed'); END;
CREATE TRIGGER journal_lines_no_delete BEFORE DELETE ON journal_lines
  BEGIN SELECT RAISE(ABORT, 'posted journals cannot be deleted'); END;
