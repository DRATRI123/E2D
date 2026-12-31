-- R2: all sales documents, returns, advances, expenses, settings, import and backup.
-- Units are the same as in 0001_core.sql. Runs on a used R1 database without losing anything.

INSERT INTO doc_types VALUES ('quotation'),('estimate'),('pro_forma'),('sales_order'),('delivery_challan'),
  ('credit_note'),('sales_debit_note'),('receipt_voucher'),('refund_voucher'),
  ('opening_due'),('opening_advance'),('write_off');
INSERT INTO movement_kinds VALUES ('sales_return'),('return_cancel'),('challan_out'),('challan_cancel'),('challan_back');
INSERT INTO journal_sources VALUES ('document_close'),('settlement'),('payment_cancel'),('expense'),('expense_cancel');

-- ---------------------------------------------------------------- documents
ALTER TABLE documents ADD COLUMN due_date TEXT;
ALTER TABLE documents ADD COLUMN terms TEXT NOT NULL DEFAULT '';
-- The document this one was made from: quotation, order, challan, or the bill of a credit note.
ALTER TABLE documents ADD COLUMN source_document_id TEXT REFERENCES documents(id);
-- Bank, UPI ID, logo and earlier dues as they were on that day, so an old bill always prints the same.
ALTER TABLE documents ADD COLUMN print_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(print_json));
CREATE INDEX documents_by_type ON documents (org_id, doc_type, id);
CREATE INDEX documents_by_due_date ON documents (org_id, due_date) WHERE due_date IS NOT NULL;
CREATE INDEX documents_by_source ON documents (source_document_id) WHERE source_document_id IS NOT NULL;

-- An order or challan can be closed when the rest will not be delivered or billed.
ALTER TABLE document_status ADD COLUMN closed_ms INTEGER;

-- Cost of the goods on this line, so profit and returns do not depend on later purchases.
ALTER TABLE document_items ADD COLUMN cost_paise INTEGER NOT NULL DEFAULT 0;
-- 0 for returned goods that were damaged and did not go back on the shelf.
ALTER TABLE document_items ADD COLUMN restocked INTEGER NOT NULL DEFAULT 1 CHECK (restocked IN (0,1));
DROP TRIGGER document_items_no_update;
-- R1 wrote one movement per stock line, in line order.
UPDATE document_items SET cost_paise = m.cost FROM (
  SELECT i.id AS item, -v.value_paise AS cost
  FROM (SELECT id, document_id, product_id,
               row_number() OVER (PARTITION BY document_id, product_id ORDER BY line_no) AS n
        FROM document_items) i
  JOIN (SELECT document_id, product_id, value_paise,
               row_number() OVER (PARTITION BY document_id, product_id ORDER BY id) AS n
        FROM inventory_movements WHERE kind = 'sale') v
    ON v.document_id = i.document_id AND v.product_id = i.product_id AND v.n = i.n
) m WHERE m.item = document_items.id;
CREATE TRIGGER document_items_no_update BEFORE UPDATE ON document_items
  BEGIN SELECT RAISE(ABORT, 'final documents cannot be changed'); END;

CREATE TABLE document_charges (
  document_id TEXT NOT NULL REFERENCES documents(id),
  line_no INTEGER NOT NULL,
  name TEXT NOT NULL,
  tax_category_code TEXT NOT NULL,
  amount_paise INTEGER NOT NULL CHECK (amount_paise > 0),
  includes_tax INTEGER NOT NULL CHECK (includes_tax IN (0,1)),
  rate_bp INTEGER NOT NULL,
  taxable_paise INTEGER NOT NULL,
  cgst_paise INTEGER NOT NULL,
  sgst_paise INTEGER NOT NULL,
  igst_paise INTEGER NOT NULL,
  PRIMARY KEY (document_id, line_no)
) STRICT, WITHOUT ROWID;

-- Quotation -> order -> challan -> bill, and bill -> credit or debit note.
-- qty_e3 is billed plus free quantity taken from the earlier line.
CREATE TABLE document_links (
  from_item_id TEXT NOT NULL REFERENCES document_items(id),
  to_item_id TEXT NOT NULL REFERENCES document_items(id),
  relation TEXT NOT NULL CHECK (relation IN ('converted','returned','corrected')),
  qty_e3 INTEGER NOT NULL CHECK (qty_e3 > 0),
  PRIMARY KEY (from_item_id, to_item_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX document_links_to ON document_links (to_item_id);

-- Fast summary of open orders: goods promised but still on the shelf. Can be rebuilt.
CREATE TABLE reservations (
  item_id TEXT PRIMARY KEY REFERENCES document_items(id),
  warehouse_id TEXT NOT NULL REFERENCES warehouses(id),
  product_id TEXT NOT NULL REFERENCES products(id),
  qty_e3 INTEGER NOT NULL CHECK (qty_e3 > 0)
) STRICT, WITHOUT ROWID;
CREATE INDEX reservations_product ON reservations (product_id);

-- A draft has no number and touches neither stock nor ledger. Hold and resume uses the same table.
CREATE TABLE drafts (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  device_id TEXT NOT NULL REFERENCES devices(id),
  kind TEXT NOT NULL,
  title TEXT NOT NULL,
  payable_paise INTEGER NOT NULL,
  body_json TEXT NOT NULL CHECK (json_valid(body_json)),
  updated_ms INTEGER NOT NULL
) STRICT;

-- ---------------------------------------------------------------- money
ALTER TABLE payments ADD COLUMN direction TEXT NOT NULL DEFAULT 'in' CHECK (direction IN ('in','out'));
ALTER TABLE payments ADD COLUMN number TEXT NOT NULL DEFAULT '';
ALTER TABLE payments ADD COLUMN notes TEXT NOT NULL DEFAULT '';
CREATE INDEX payments_by_party ON payments (party_id, id) WHERE party_id IS NOT NULL;

-- The parts of a payment that may change: how much of it is used, and whether it was cancelled.
CREATE TABLE payment_status (
  payment_id TEXT PRIMARY KEY REFERENCES payments(id),
  used_paise INTEGER NOT NULL DEFAULT 0 CHECK (used_paise >= 0),
  cancelled_ms INTEGER,
  cancel_reason TEXT NOT NULL DEFAULT ''
) STRICT, WITHOUT ROWID;
INSERT INTO payment_status (payment_id, used_paise)
  SELECT p.id, coalesce((SELECT sum(amount_paise) FROM payment_allocations a WHERE a.payment_id = p.id), 0)
  FROM payments p;

-- Joins money the customer gave (payment, credit note) with money the customer owes (bill)
-- or got back (refund). Undone by a second row with a negative amount.
CREATE TABLE settlements (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  credit_payment_id TEXT REFERENCES payments(id),
  credit_document_id TEXT REFERENCES documents(id),
  debit_payment_id TEXT REFERENCES payments(id),
  debit_document_id TEXT REFERENCES documents(id),
  amount_paise INTEGER NOT NULL CHECK (amount_paise <> 0),
  reverses_id TEXT UNIQUE REFERENCES settlements(id),
  created_ms INTEGER NOT NULL,
  CHECK ((credit_payment_id IS NULL) <> (credit_document_id IS NULL)),
  CHECK ((debit_payment_id IS NULL) <> (debit_document_id IS NULL)),
  CHECK ((amount_paise < 0) = (reverses_id IS NOT NULL))
) STRICT;
CREATE INDEX settlements_credit_payment ON settlements (credit_payment_id) WHERE credit_payment_id IS NOT NULL;
CREATE INDEX settlements_credit_document ON settlements (credit_document_id) WHERE credit_document_id IS NOT NULL;
CREATE INDEX settlements_debit_payment ON settlements (debit_payment_id) WHERE debit_payment_id IS NOT NULL;
CREATE INDEX settlements_debit_document ON settlements (debit_document_id) WHERE debit_document_id IS NOT NULL;
-- In R1 every payment belonged to exactly one bill, so the payment id is unique here too.
INSERT INTO settlements (id, org_id, credit_payment_id, debit_document_id, amount_paise, created_ms)
  SELECT p.id, p.org_id, p.id, a.document_id, a.amount_paise, p.created_ms
  FROM payment_allocations a JOIN payments p ON p.id = a.payment_id;
DROP TABLE payment_allocations;

CREATE TABLE expenses (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  branch_id TEXT NOT NULL REFERENCES branches(id),
  account_id TEXT NOT NULL REFERENCES accounts(id),
  expense_date TEXT NOT NULL,
  method TEXT NOT NULL CHECK (method IN ('cash','upi','bank','card','cheque')),
  amount_paise INTEGER NOT NULL CHECK (amount_paise > 0),
  paid_to TEXT NOT NULL,
  notes TEXT NOT NULL,
  user_id TEXT NOT NULL REFERENCES users(id),
  device_id TEXT NOT NULL REFERENCES devices(id),
  created_ms INTEGER NOT NULL
) STRICT;
CREATE INDEX expenses_by_date ON expenses (org_id, expense_date, id);
CREATE TABLE expense_status (
  expense_id TEXT PRIMARY KEY REFERENCES expenses(id),
  cancelled_ms INTEGER,
  cancel_reason TEXT NOT NULL DEFAULT ''
) STRICT, WITHOUT ROWID;

CREATE INDEX journal_by_date ON journal_entries (org_id, entry_date);

-- ---------------------------------------------------------------- business details
-- normal, sez (customer in a special economic zone) or export
ALTER TABLE parties ADD COLUMN gst_treatment TEXT NOT NULL DEFAULT 'normal'
  CHECK (gst_treatment IN ('normal','sez','export'));
ALTER TABLE parties ADD COLUMN credit_days INTEGER CHECK (credit_days BETWEEN 0 AND 3650);
-- Letter of undertaking number: allows export and SEZ bills without tax.
ALTER TABLE gst_registrations ADD COLUMN lut TEXT NOT NULL DEFAULT '';
-- Address of a second place of business. Empty means the address of the business.
ALTER TABLE branches ADD COLUMN address TEXT NOT NULL DEFAULT '';

-- Settings of the whole business, unlike local_settings of one phone.
CREATE TABLE org_settings (
  org_id TEXT NOT NULL REFERENCES organizations(id),
  key TEXT NOT NULL,
  value_json TEXT NOT NULL CHECK (json_valid(value_json)),
  updated_ms INTEGER NOT NULL,
  PRIMARY KEY (org_id, key)
) STRICT, WITHOUT ROWID;

-- Logo and signature pictures, stored once by content. Kept here so a backup holds them too.
CREATE TABLE files (
  sha256 TEXT PRIMARY KEY CHECK (length(sha256) = 64),
  mime TEXT NOT NULL CHECK (mime IN ('image/png','image/jpeg')),
  content BLOB NOT NULL,
  created_ms INTEGER NOT NULL
) STRICT;

-- ---------------------------------------------------------------- import and backup
CREATE TABLE import_runs (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  entity TEXT NOT NULL CHECK (entity IN ('product','party')),
  file_name TEXT NOT NULL,
  created_ms INTEGER NOT NULL,
  undone_ms INTEGER
) STRICT;
CREATE TABLE import_rows (
  run_id TEXT NOT NULL REFERENCES import_runs(id),
  row_no INTEGER NOT NULL,
  entity_id TEXT NOT NULL,
  PRIMARY KEY (run_id, row_no)
) STRICT, WITHOUT ROWID;

-- ---------------------------------------------------------------- nothing posted can be changed
CREATE TRIGGER document_charges_no_update BEFORE UPDATE ON document_charges
  BEGIN SELECT RAISE(ABORT, 'final documents cannot be changed'); END;
CREATE TRIGGER document_charges_no_delete BEFORE DELETE ON document_charges
  BEGIN SELECT RAISE(ABORT, 'final documents cannot be deleted'); END;
CREATE TRIGGER document_links_no_update BEFORE UPDATE ON document_links
  BEGIN SELECT RAISE(ABORT, 'final documents cannot be changed'); END;
CREATE TRIGGER document_links_no_delete BEFORE DELETE ON document_links
  BEGIN SELECT RAISE(ABORT, 'final documents cannot be deleted'); END;
CREATE TRIGGER settlements_no_update BEFORE UPDATE ON settlements
  BEGIN SELECT RAISE(ABORT, 'payments cannot be changed'); END;
CREATE TRIGGER settlements_no_delete BEFORE DELETE ON settlements
  BEGIN SELECT RAISE(ABORT, 'payments cannot be deleted'); END;
CREATE TRIGGER payment_status_no_delete BEFORE DELETE ON payment_status
  BEGIN SELECT RAISE(ABORT, 'payments cannot be deleted'); END;
CREATE TRIGGER payment_status_no_uncancel BEFORE UPDATE ON payment_status WHEN OLD.cancelled_ms IS NOT NULL
  BEGIN SELECT RAISE(ABORT, 'a cancelled payment cannot be changed'); END;
CREATE TRIGGER expenses_no_update BEFORE UPDATE ON expenses
  BEGIN SELECT RAISE(ABORT, 'expenses cannot be changed'); END;
CREATE TRIGGER expenses_no_delete BEFORE DELETE ON expenses
  BEGIN SELECT RAISE(ABORT, 'expenses cannot be deleted'); END;
CREATE TRIGGER expense_status_no_delete BEFORE DELETE ON expense_status
  BEGIN SELECT RAISE(ABORT, 'expenses cannot be deleted'); END;
CREATE TRIGGER expense_status_no_uncancel BEFORE UPDATE ON expense_status WHEN OLD.cancelled_ms IS NOT NULL
  BEGIN SELECT RAISE(ABORT, 'a cancelled expense cannot be changed'); END;
