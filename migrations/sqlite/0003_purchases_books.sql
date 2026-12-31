-- R3: purchases, batches, warehouses, prices, books, GST papers, medicine packs.
-- Units are the same as in 0001_core.sql. Runs on a used R1 or R2 database without losing anything.

INSERT INTO doc_types VALUES ('purchase_order'),('goods_receipt'),('purchase_invoice'),('purchase_return'),
  ('self_invoice'),('reverse_charge'),('payment_voucher'),('opening_payable'),('opening_paid_ahead');
INSERT INTO movement_kinds VALUES ('purchase'),('purchase_cancel'),('purchase_return'),('purchase_return_cancel'),
  ('transfer_out'),('transfer_in'),('damage'),('expiry'),('sample'),('own_use'),('drying'),('count'),('batch_change');
INSERT INTO journal_sources VALUES ('transfer'),('journal'),('journal_cancel'),('cheque'),('shift'),('year_close');

-- ---------------------------------------------------------------- products
-- none, batch (number needed), expiry (number and expiry date needed) or serial (one number for each piece)
ALTER TABLE products ADD COLUMN tracking TEXT NOT NULL DEFAULT 'none'
  CHECK (tracking IN ('none','batch','expiry','serial'));
ALTER TABLE products ADD COLUMN sku TEXT NOT NULL DEFAULT '';
ALTER TABLE products ADD COLUMN category TEXT NOT NULL DEFAULT '';
ALTER TABLE products ADD COLUMN brand TEXT NOT NULL DEFAULT '';
ALTER TABLE products ADD COLUMN manufacturer TEXT NOT NULL DEFAULT '';
ALTER TABLE products ADD COLUMN description TEXT NOT NULL DEFAULT '';
-- 1 for a set of other products: selling it takes its parts from the shelf.
ALTER TABLE products ADD COLUMN is_combo INTEGER NOT NULL DEFAULT 0 CHECK (is_combo IN (0,1));
-- The MRP is printed on a pack: a strip of 15 tablets is 15000.
ALTER TABLE products ADD COLUMN pack_base_e3 INTEGER NOT NULL DEFAULT 1000 CHECK (pack_base_e3 > 0);
CREATE UNIQUE INDEX products_sku ON products (org_id, sku) WHERE sku <> '' AND archived = 0;

-- 1 box = 10 strips = 100 tablets: base_qty_e3 is how much of the product's own unit one of these holds.
CREATE TABLE product_units (
  product_id TEXT NOT NULL REFERENCES products(id),
  unit TEXT NOT NULL,
  base_qty_e3 INTEGER NOT NULL CHECK (base_qty_e3 > 0),
  barcode TEXT NOT NULL DEFAULT '',
  selling_price_e4 INTEGER CHECK (selling_price_e4 >= 0),
  PRIMARY KEY (product_id, unit)
) STRICT, WITHOUT ROWID;
CREATE INDEX product_units_barcode ON product_units (barcode) WHERE barcode <> '';

CREATE TABLE combo_items (
  combo_id TEXT NOT NULL REFERENCES products(id),
  product_id TEXT NOT NULL REFERENCES products(id),
  qty_e3 INTEGER NOT NULL CHECK (qty_e3 > 0),
  PRIMARY KEY (combo_id, product_id),
  CHECK (combo_id <> product_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE price_lists (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  name TEXT NOT NULL,
  -- Taken off the usual price for products without a price of their own in this list.
  percent_off_bp INTEGER NOT NULL DEFAULT 0 CHECK (percent_off_bp BETWEEN 0 AND 10000),
  valid_from TEXT,
  valid_to TEXT,
  archived INTEGER NOT NULL DEFAULT 0,
  updated_ms INTEGER NOT NULL
) STRICT;
-- min_qty_e3 is in the product's own unit. The largest one that fits the quantity wins.
CREATE TABLE price_list_items (
  price_list_id TEXT NOT NULL REFERENCES price_lists(id),
  product_id TEXT NOT NULL REFERENCES products(id),
  min_qty_e3 INTEGER NOT NULL CHECK (min_qty_e3 >= 0),
  price_e4 INTEGER NOT NULL CHECK (price_e4 >= 0),
  PRIMARY KEY (price_list_id, product_id, min_qty_e3)
) STRICT, WITHOUT ROWID;

-- Buy 10, get 1 free.
CREATE TABLE schemes (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  product_id TEXT NOT NULL REFERENCES products(id),
  buy_qty_e3 INTEGER NOT NULL CHECK (buy_qty_e3 > 0),
  free_qty_e3 INTEGER NOT NULL CHECK (free_qty_e3 > 0),
  valid_from TEXT,
  valid_to TEXT,
  archived INTEGER NOT NULL DEFAULT 0,
  updated_ms INTEGER NOT NULL
) STRICT;
CREATE INDEX schemes_product ON schemes (product_id);

CREATE TABLE coupons (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  code TEXT NOT NULL,
  percent_bp INTEGER CHECK (percent_bp BETWEEN 1 AND 10000),
  amount_paise INTEGER CHECK (amount_paise > 0),
  min_bill_paise INTEGER NOT NULL DEFAULT 0,
  valid_from TEXT,
  valid_to TEXT,
  max_uses INTEGER CHECK (max_uses > 0),
  archived INTEGER NOT NULL DEFAULT 0,
  updated_ms INTEGER NOT NULL,
  CHECK ((percent_bp IS NULL) <> (amount_paise IS NULL))
) STRICT;
CREATE UNIQUE INDEX coupons_code ON coupons (org_id, code) WHERE archived = 0;
CREATE TABLE coupon_uses (
  document_id TEXT PRIMARY KEY REFERENCES documents(id),
  coupon_id TEXT NOT NULL REFERENCES coupons(id)
) STRICT, WITHOUT ROWID;
CREATE INDEX coupon_uses_coupon ON coupon_uses (coupon_id);

-- ---------------------------------------------------------------- parties
ALTER TABLE parties ADD COLUMN pan TEXT NOT NULL DEFAULT '';
ALTER TABLE parties ADD COLUMN credit_limit_paise INTEGER CHECK (credit_limit_paise >= 0);
ALTER TABLE parties ADD COLUMN price_list_id TEXT REFERENCES price_lists(id);
-- Drug licence number of a medicine supplier or trade customer.
ALTER TABLE parties ADD COLUMN licence_no TEXT NOT NULL DEFAULT '';
-- The e-invoice and e-way bill portals ask for town and PIN code apart from the address.
ALTER TABLE parties ADD COLUMN city TEXT NOT NULL DEFAULT '';
ALTER TABLE parties ADD COLUMN pin TEXT NOT NULL DEFAULT '';
ALTER TABLE branches ADD COLUMN city TEXT NOT NULL DEFAULT '';
ALTER TABLE branches ADD COLUMN pin TEXT NOT NULL DEFAULT '';

-- ---------------------------------------------------------------- stock
CREATE TABLE batches (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  product_id TEXT NOT NULL REFERENCES products(id),
  batch_no TEXT NOT NULL CHECK (length(batch_no) > 0),
  made_on TEXT,
  expires_on TEXT,
  mrp_paise INTEGER CHECK (mrp_paise > 0),
  -- Stopped by the maker or the shop. It cannot be sold.
  blocked INTEGER NOT NULL DEFAULT 0 CHECK (blocked IN (0,1)),
  updated_ms INTEGER NOT NULL,
  UNIQUE (product_id, batch_no)
) STRICT;
CREATE INDEX batches_expiry ON batches (org_id, expires_on) WHERE expires_on IS NOT NULL;

CREATE TABLE serials (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  product_id TEXT NOT NULL REFERENCES products(id),
  serial_no TEXT NOT NULL CHECK (length(serial_no) > 0),
  -- Where it is now. Empty when it is sold or gone.
  warehouse_id TEXT REFERENCES warehouses(id),
  UNIQUE (product_id, serial_no)
) STRICT;

ALTER TABLE inventory_movements ADD COLUMN batch_id TEXT REFERENCES batches(id);
CREATE INDEX inventory_by_batch ON inventory_movements (batch_id) WHERE batch_id IS NOT NULL;
CREATE INDEX inventory_by_time ON inventory_movements (created_ms);

-- Fast summary, like stock_balances. Stock of a product without a batch is the difference.
CREATE TABLE batch_balances (
  warehouse_id TEXT NOT NULL REFERENCES warehouses(id),
  batch_id TEXT NOT NULL REFERENCES batches(id),
  qty_e3 INTEGER NOT NULL,
  PRIMARY KEY (warehouse_id, batch_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX batch_balances_batch ON batch_balances (batch_id);

CREATE TABLE stock_levels (
  warehouse_id TEXT NOT NULL REFERENCES warehouses(id),
  product_id TEXT NOT NULL REFERENCES products(id),
  min_e3 INTEGER NOT NULL DEFAULT 0 CHECK (min_e3 >= 0),
  max_e3 INTEGER CHECK (max_e3 > 0),
  rack TEXT NOT NULL DEFAULT '',
  PRIMARY KEY (warehouse_id, product_id)
) STRICT, WITHOUT ROWID;

-- First in, first out: what is left of each receipt, oldest first.
CREATE TABLE cost_layers (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  warehouse_id TEXT NOT NULL REFERENCES warehouses(id),
  product_id TEXT NOT NULL REFERENCES products(id),
  qty_e3 INTEGER NOT NULL CHECK (qty_e3 > 0),
  value_paise INTEGER NOT NULL
) STRICT;
CREATE INDEX cost_layers_product ON cost_layers (warehouse_id, product_id, id);

CREATE TABLE transfers (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  from_warehouse_id TEXT NOT NULL REFERENCES warehouses(id),
  to_warehouse_id TEXT NOT NULL REFERENCES warehouses(id),
  notes TEXT NOT NULL,
  user_id TEXT NOT NULL REFERENCES users(id),
  sent_ms INTEGER NOT NULL,
  received_ms INTEGER,
  CHECK (from_warehouse_id <> to_warehouse_id)
) STRICT;
CREATE TABLE transfer_items (
  transfer_id TEXT NOT NULL REFERENCES transfers(id),
  line_no INTEGER NOT NULL,
  product_id TEXT NOT NULL REFERENCES products(id),
  batch_id TEXT REFERENCES batches(id),
  qty_e3 INTEGER NOT NULL CHECK (qty_e3 > 0),
  value_paise INTEGER NOT NULL,
  PRIMARY KEY (transfer_id, line_no)
) STRICT, WITHOUT ROWID;

CREATE TABLE stock_counts (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  warehouse_id TEXT NOT NULL REFERENCES warehouses(id),
  name TEXT NOT NULL,
  started_ms INTEGER NOT NULL,
  finished_ms INTEGER
) STRICT;
CREATE TABLE stock_count_items (
  count_id TEXT NOT NULL REFERENCES stock_counts(id),
  product_id TEXT NOT NULL REFERENCES products(id),
  -- Empty for stock without a batch.
  batch_id TEXT NOT NULL DEFAULT '',
  counted_e3 INTEGER NOT NULL CHECK (counted_e3 >= 0),
  -- Stock in the app when the count was finished.
  expected_e3 INTEGER,
  PRIMARY KEY (count_id, product_id, batch_id)
) STRICT, WITHOUT ROWID;

-- ---------------------------------------------------------------- documents
-- In a purchase the seller is the supplier and the buyer is this business.
-- buyer_name and buyer_gstin hold the supplier there: they always name the other party.
ALTER TABLE documents ADD COLUMN ref_number TEXT NOT NULL DEFAULT '';
ALTER TABLE documents ADD COLUMN ref_date TEXT;
ALTER TABLE documents ADD COLUMN reverse_charge INTEGER NOT NULL DEFAULT 0 CHECK (reverse_charge IN (0,1));
-- 0 when the GST of a purchase cannot be claimed. It is then part of the cost.
ALTER TABLE documents ADD COLUMN credit_claimed INTEGER NOT NULL DEFAULT 1 CHECK (credit_claimed IN (0,1));
CREATE INDEX documents_by_ref ON documents (party_id, ref_number) WHERE ref_number <> '';

-- The product's own unit in one unit of this line: a strip of 10 tablets is 10000.
ALTER TABLE document_items ADD COLUMN unit_base_e3 INTEGER NOT NULL DEFAULT 1000 CHECK (unit_base_e3 > 0);
ALTER TABLE document_items ADD COLUMN mrp_paise INTEGER;
-- Parts of a set, with the quantity and cost that left the shelf for this line.
ALTER TABLE document_items ADD COLUMN parts_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(parts_json));

-- Batches of a line as they were on that day. qty_e3 is in the product's own unit.
CREATE TABLE item_batches (
  item_id TEXT NOT NULL REFERENCES document_items(id),
  batch_id TEXT NOT NULL REFERENCES batches(id),
  batch_no TEXT NOT NULL,
  expires_on TEXT,
  mrp_paise INTEGER,
  qty_e3 INTEGER NOT NULL CHECK (qty_e3 > 0),
  -- Manufacturer as it was on that day: medicine bills must name it.
  maker TEXT NOT NULL DEFAULT '',
  PRIMARY KEY (item_id, batch_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX item_batches_batch ON item_batches (batch_id);
CREATE TABLE item_serials (
  item_id TEXT NOT NULL REFERENCES document_items(id),
  serial_id TEXT NOT NULL REFERENCES serials(id),
  PRIMARY KEY (item_id, serial_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX item_serials_serial ON item_serials (serial_id);
-- What was missing or broken when goods arrived.
CREATE TABLE receipt_faults (
  item_id TEXT PRIMARY KEY REFERENCES document_items(id),
  short_e3 INTEGER NOT NULL CHECK (short_e3 >= 0),
  damaged_e3 INTEGER NOT NULL CHECK (damaged_e3 >= 0)
) STRICT, WITHOUT ROWID;

-- Vehicle and distance may be added after the bill is final. They change neither money nor stock.
CREATE TABLE transport_details (
  document_id TEXT PRIMARY KEY REFERENCES documents(id),
  purpose TEXT NOT NULL DEFAULT 'supply',
  mode TEXT NOT NULL DEFAULT '',
  transporter_id TEXT NOT NULL DEFAULT '',
  transporter_name TEXT NOT NULL DEFAULT '',
  transport_doc_no TEXT NOT NULL DEFAULT '',
  transport_doc_date TEXT,
  vehicle_no TEXT NOT NULL DEFAULT '',
  distance_km INTEGER NOT NULL DEFAULT 0 CHECK (distance_km BETWEEN 0 AND 4000),
  -- Name, address, town, PIN and state when the goods go somewhere else than to the buyer.
  ship_json TEXT CHECK (json_valid(ship_json)),
  updated_ms INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
-- Numbers from the government portals, typed in by the user. Text: their length may change.
CREATE TABLE government_numbers (
  document_id TEXT NOT NULL REFERENCES documents(id),
  kind TEXT NOT NULL CHECK (kind IN ('irn','eway_bill')),
  number TEXT NOT NULL CHECK (length(number) > 0),
  ack_number TEXT NOT NULL DEFAULT '',
  number_date TEXT,
  valid_until TEXT,
  signed_qr TEXT NOT NULL DEFAULT '',
  cancelled_ms INTEGER,
  updated_ms INTEGER NOT NULL,
  PRIMARY KEY (document_id, kind, number)
) STRICT, WITHOUT ROWID;
-- Returns: when a file was made, and the number the portal gave. Filed only with that number.
CREATE TABLE gst_returns (
  gst_registration_id TEXT NOT NULL REFERENCES gst_registrations(id),
  form TEXT NOT NULL CHECK (form IN ('gstr1','gstr3b')),
  period_from TEXT NOT NULL,
  period_to TEXT NOT NULL,
  file_made_ms INTEGER,
  ack_number TEXT NOT NULL DEFAULT '',
  filed_on TEXT,
  updated_ms INTEGER NOT NULL,
  PRIMARY KEY (gst_registration_id, form, period_from, period_to),
  CHECK ((ack_number = '') = (filed_on IS NULL))
) STRICT, WITHOUT ROWID;

-- ---------------------------------------------------------------- money
-- Customer money and supplier money of one party are kept apart.
ALTER TABLE payments ADD COLUMN side TEXT NOT NULL DEFAULT 'customer' CHECK (side IN ('customer','supplier'));
-- The bank account that was used. Empty means the usual account of the method.
ALTER TABLE payments ADD COLUMN bank_account_id TEXT REFERENCES accounts(id);
ALTER TABLE expenses ADD COLUMN bank_account_id TEXT REFERENCES accounts(id);

-- Accounts made by the owner can be hidden, never deleted.
ALTER TABLE accounts ADD COLUMN archived INTEGER NOT NULL DEFAULT 0;
-- money (cash and bank), or empty
ALTER TABLE accounts ADD COLUMN role TEXT NOT NULL DEFAULT '' CHECK (role IN ('','money'));
UPDATE accounts SET role = 'money' WHERE code IN ('1000','1010','1020','1030','1040');
CREATE TABLE bank_accounts (
  account_id TEXT PRIMARY KEY REFERENCES accounts(id),
  bank_name TEXT NOT NULL,
  number_last4 TEXT NOT NULL CHECK (length(number_last4) <= 4),
  updated_ms INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

-- Entries made by hand: journal, transfer between cash and bank, other income, capital.
CREATE TABLE journal_vouchers (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  kind TEXT NOT NULL CHECK (kind IN ('journal','contra','opening','shift','year_close')),
  number INTEGER NOT NULL,
  voucher_date TEXT NOT NULL,
  notes TEXT NOT NULL,
  user_id TEXT NOT NULL REFERENCES users(id),
  device_id TEXT NOT NULL REFERENCES devices(id),
  created_ms INTEGER NOT NULL
) STRICT;
CREATE INDEX journal_vouchers_by_date ON journal_vouchers (org_id, voucher_date, id);
CREATE TABLE journal_voucher_status (
  voucher_id TEXT PRIMARY KEY REFERENCES journal_vouchers(id),
  cancelled_ms INTEGER,
  cancel_reason TEXT NOT NULL DEFAULT ''
) STRICT, WITHOUT ROWID;

CREATE TABLE cheques (
  payment_id TEXT PRIMARY KEY REFERENCES payments(id),
  cheque_date TEXT NOT NULL,
  -- waiting (in hand, or given and not paid yet), cleared or bounced
  state TEXT NOT NULL CHECK (state IN ('waiting','cleared','bounced')),
  updated_ms INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
INSERT INTO cheques SELECT p.id, p.pay_date, 'waiting', p.created_ms FROM payments p
  JOIN payment_status s ON s.payment_id = p.id WHERE p.method = 'cheque' AND s.cancelled_ms IS NULL;

CREATE TABLE bank_statement_lines (
  id TEXT PRIMARY KEY,
  account_id TEXT NOT NULL REFERENCES accounts(id),
  line_date TEXT NOT NULL,
  details TEXT NOT NULL,
  -- Above zero: money came in.
  amount_paise INTEGER NOT NULL CHECK (amount_paise <> 0),
  -- Importing the same file twice adds nothing.
  fingerprint TEXT NOT NULL,
  UNIQUE (account_id, fingerprint)
) STRICT;
CREATE INDEX bank_statement_by_date ON bank_statement_lines (account_id, line_date);
CREATE TABLE reconciliations (
  statement_line_id TEXT NOT NULL REFERENCES bank_statement_lines(id),
  journal_entry_id TEXT NOT NULL REFERENCES journal_entries(id),
  user_id TEXT NOT NULL REFERENCES users(id),
  confirmed_ms INTEGER NOT NULL,
  PRIMARY KEY (statement_line_id, journal_entry_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX reconciliations_entry ON reconciliations (journal_entry_id);

CREATE TABLE cash_shifts (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  device_id TEXT NOT NULL REFERENCES devices(id),
  user_id TEXT NOT NULL REFERENCES users(id),
  opened_ms INTEGER NOT NULL,
  opening_paise INTEGER NOT NULL CHECK (opening_paise >= 0),
  closed_ms INTEGER,
  expected_paise INTEGER,
  counted_paise INTEGER CHECK (counted_paise >= 0),
  notes TEXT NOT NULL DEFAULT ''
) STRICT;
CREATE UNIQUE INDEX one_open_shift ON cash_shifts (device_id) WHERE closed_ms IS NULL;

CREATE TABLE financial_years (
  org_id TEXT NOT NULL REFERENCES organizations(id),
  fy TEXT NOT NULL,
  closed_ms INTEGER,
  PRIMARY KEY (org_id, fy)
) STRICT, WITHOUT ROWID;
-- One row per business: nothing may be entered on or before this day.
CREATE TABLE period_locks (
  org_id TEXT PRIMARY KEY REFERENCES organizations(id),
  locked_until TEXT NOT NULL
) STRICT, WITHOUT ROWID;

-- ---------------------------------------------------------------- medicine packs
CREATE TABLE medicine_details (
  product_id TEXT PRIMARY KEY REFERENCES products(id),
  -- Composition: names are kept in one order, so equal medicines can be found.
  salt TEXT NOT NULL DEFAULT '',
  salt_key TEXT NOT NULL DEFAULT '',
  -- '', H, H1, X or G
  schedule TEXT NOT NULL DEFAULT '' CHECK (schedule IN ('','H','H1','X','G')),
  dose_form TEXT NOT NULL DEFAULT '',
  pack_size TEXT NOT NULL DEFAULT '',
  -- '', classical or proprietary
  ayurveda_kind TEXT NOT NULL DEFAULT '' CHECK (ayurveda_kind IN ('','classical','proprietary')),
  reference_book TEXT NOT NULL DEFAULT '',
  licence_no TEXT NOT NULL DEFAULT '',
  ingredients TEXT NOT NULL DEFAULT '',
  shelf_life_months INTEGER CHECK (shelf_life_months > 0),
  label_checks TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(label_checks))
) STRICT, WITHOUT ROWID;
CREATE INDEX medicine_salt ON medicine_details (salt_key) WHERE salt_key <> '';

-- Health data: its own table, its own permission later, and every reading is logged.
CREATE TABLE prescriptions (
  document_id TEXT PRIMARY KEY REFERENCES documents(id),
  org_id TEXT NOT NULL REFERENCES organizations(id),
  patient TEXT NOT NULL,
  patient_address TEXT NOT NULL,
  prescriber TEXT NOT NULL,
  prescriber_reg_no TEXT NOT NULL,
  prescriber_address TEXT NOT NULL,
  prescribed_on TEXT,
  created_ms INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
-- Pictures of papers that belong to a record. The picture itself is in files.
CREATE TABLE attachments (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  entity TEXT NOT NULL CHECK (entity IN ('document','payment','product','party')),
  entity_id TEXT NOT NULL,
  sha256 TEXT NOT NULL REFERENCES files(sha256),
  name TEXT NOT NULL,
  created_ms INTEGER NOT NULL,
  removed_ms INTEGER
) STRICT;
CREATE INDEX attachments_of ON attachments (entity, entity_id);
CREATE TABLE health_access_log (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  user_id TEXT NOT NULL REFERENCES users(id),
  what TEXT NOT NULL,
  created_ms INTEGER NOT NULL
) STRICT;

-- ---------------------------------------------------------------- nothing posted can be changed
CREATE TRIGGER item_batches_no_update BEFORE UPDATE ON item_batches
  BEGIN SELECT RAISE(ABORT, 'final documents cannot be changed'); END;
CREATE TRIGGER item_batches_no_delete BEFORE DELETE ON item_batches
  BEGIN SELECT RAISE(ABORT, 'final documents cannot be deleted'); END;
CREATE TRIGGER item_serials_no_update BEFORE UPDATE ON item_serials
  BEGIN SELECT RAISE(ABORT, 'final documents cannot be changed'); END;
CREATE TRIGGER item_serials_no_delete BEFORE DELETE ON item_serials
  BEGIN SELECT RAISE(ABORT, 'final documents cannot be deleted'); END;
CREATE TRIGGER receipt_faults_no_update BEFORE UPDATE ON receipt_faults
  BEGIN SELECT RAISE(ABORT, 'final documents cannot be changed'); END;
CREATE TRIGGER receipt_faults_no_delete BEFORE DELETE ON receipt_faults
  BEGIN SELECT RAISE(ABORT, 'final documents cannot be deleted'); END;
CREATE TRIGGER prescriptions_no_update BEFORE UPDATE ON prescriptions
  BEGIN SELECT RAISE(ABORT, 'final documents cannot be changed'); END;
CREATE TRIGGER prescriptions_no_delete BEFORE DELETE ON prescriptions
  BEGIN SELECT RAISE(ABORT, 'final documents cannot be deleted'); END;
CREATE TRIGGER transfer_items_no_update BEFORE UPDATE ON transfer_items
  BEGIN SELECT RAISE(ABORT, 'stock movements cannot be changed'); END;
CREATE TRIGGER transfer_items_no_delete BEFORE DELETE ON transfer_items
  BEGIN SELECT RAISE(ABORT, 'stock movements cannot be deleted'); END;
CREATE TRIGGER transfers_no_delete BEFORE DELETE ON transfers
  BEGIN SELECT RAISE(ABORT, 'stock movements cannot be deleted'); END;
CREATE TRIGGER vouchers_no_update BEFORE UPDATE ON journal_vouchers
  BEGIN SELECT RAISE(ABORT, 'posted journals cannot be changed'); END;
CREATE TRIGGER vouchers_no_delete BEFORE DELETE ON journal_vouchers
  BEGIN SELECT RAISE(ABORT, 'posted journals cannot be deleted'); END;
CREATE TRIGGER voucher_status_no_uncancel BEFORE UPDATE ON journal_voucher_status WHEN OLD.cancelled_ms IS NOT NULL
  BEGIN SELECT RAISE(ABORT, 'posted journals cannot be changed'); END;
CREATE TRIGGER shifts_no_change BEFORE UPDATE ON cash_shifts WHEN OLD.closed_ms IS NOT NULL
  BEGIN SELECT RAISE(ABORT, 'a closed shift cannot be changed'); END;
CREATE TRIGGER health_log_no_update BEFORE UPDATE ON health_access_log
  BEGIN SELECT RAISE(ABORT, 'the change log cannot be changed'); END;
CREATE TRIGGER health_log_no_delete BEFORE DELETE ON health_access_log
  BEGIN SELECT RAISE(ABORT, 'the change log cannot be deleted'); END;
CREATE TRIGGER journal_period_lock BEFORE INSERT ON journal_entries
  WHEN EXISTS (SELECT 1 FROM period_locks p WHERE p.org_id = NEW.org_id AND NEW.entry_date <= p.locked_until)
  BEGIN SELECT RAISE(ABORT, 'this period is locked'); END;
CREATE TRIGGER documents_period_lock BEFORE INSERT ON documents
  WHEN EXISTS (SELECT 1 FROM period_locks p WHERE p.org_id = NEW.org_id AND NEW.doc_date <= p.locked_until)
  BEGIN SELECT RAISE(ABORT, 'this period is locked'); END;
