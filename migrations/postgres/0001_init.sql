-- Server of BusinessOS, first version. The business tables are those of the phone
-- (migrations/sqlite) with org_id in every key. A test compares both.
-- Units: _paise = 1/100 rupee, _e3 = 1/1000, _e4 = 1/10000 rupee, _bp = 1/100 percent, _ms = Unix time.
-- Tables of schema srv belong to the server itself: sign-in, devices, the log of changes.

CREATE SCHEMA srv;

CREATE FUNCTION srv.org() RETURNS text LANGUAGE sql STABLE AS $$ SELECT current_setting('app.org_id', true) $$;

-- Posted records are only added. The arguments name the columns that may still change.
CREATE FUNCTION srv.keep_posted() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'DELETE' OR to_jsonb(OLD) - TG_ARGV::text[] <> to_jsonb(NEW) - TG_ARGV::text[] THEN
    RAISE EXCEPTION 'posted records in % cannot be changed', TG_TABLE_NAME USING ERRCODE = 'P0B01';
  END IF;
  RETURN NEW;
END $$;

-- ---------------------------------------------------------------- business tables
CREATE TABLE organizations (
  id text NOT NULL,
  name text NOT NULL CHECK (length(trim(name)) > 0),
  name_alt text NOT NULL DEFAULT '',
  business_type text NOT NULL DEFAULT 'retail',
  address text NOT NULL DEFAULT '',
  phone text NOT NULL DEFAULT '',
  currency text NOT NULL DEFAULT 'INR',
  tz_offset_min bigint NOT NULL DEFAULT 330,
  created_ms bigint NOT NULL,
  updated_ms bigint NOT NULL,
  PRIMARY KEY (id)
);
CREATE TABLE gst_registrations (
  id text NOT NULL,
  org_id text NOT NULL,
  registration_type text NOT NULL CHECK (registration_type IN ('regular','composition','unregistered')),
  gstin text NOT NULL DEFAULT '',
  state_code text,
  updated_ms bigint NOT NULL,
  lut text NOT NULL DEFAULT '',
  PRIMARY KEY (org_id, id),
  FOREIGN KEY (org_id) REFERENCES organizations (id)
);
CREATE TABLE branches (
  id text NOT NULL,
  org_id text NOT NULL,
  gst_registration_id text NOT NULL,
  name text NOT NULL,
  address text NOT NULL DEFAULT '',
  city text NOT NULL DEFAULT '',
  pin text NOT NULL DEFAULT '',
  PRIMARY KEY (org_id, id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, gst_registration_id) REFERENCES gst_registrations (org_id, id)
);
CREATE TABLE warehouses (
  id text NOT NULL,
  org_id text NOT NULL,
  branch_id text NOT NULL,
  name text NOT NULL,
  PRIMARY KEY (org_id, id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, branch_id) REFERENCES branches (org_id, id)
);
CREATE TABLE custom_roles (
  id text NOT NULL,
  org_id text NOT NULL,
  name text NOT NULL CHECK (length(trim(name)) > 0),
  rights_json text NOT NULL CHECK (rights_json IS JSON),
  limits_json text NOT NULL DEFAULT '{}' CHECK (limits_json IS JSON),
  archived bigint NOT NULL DEFAULT 0,
  updated_ms bigint NOT NULL,
  PRIMARY KEY (org_id, id),
  FOREIGN KEY (org_id) REFERENCES organizations (id)
);
CREATE TABLE users (
  id text NOT NULL,
  org_id text NOT NULL,
  name text NOT NULL,
  role text NOT NULL,
  custom_role_id text,
  phone text NOT NULL DEFAULT '',
  scope text NOT NULL DEFAULT 'all' CHECK (scope IN ('all','branch','own')),
  branch_id text,
  ended_ms bigint,
  updated_ms bigint NOT NULL DEFAULT 0,
  PRIMARY KEY (org_id, id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, custom_role_id) REFERENCES custom_roles (org_id, id),
  FOREIGN KEY (org_id, branch_id) REFERENCES branches (org_id, id)
);
CREATE TABLE devices (
  id text NOT NULL,
  org_id text NOT NULL,
  branch_id text NOT NULL,
  name text NOT NULL,
  series text NOT NULL,
  user_id text,
  removed_ms bigint,
  PRIMARY KEY (org_id, id),
  UNIQUE (org_id, series),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, branch_id) REFERENCES branches (org_id, id),
  FOREIGN KEY (org_id, user_id) REFERENCES users (org_id, id)
);
CREATE TABLE audit_logs (
  id text NOT NULL,
  org_id text NOT NULL,
  user_id text NOT NULL,
  device_id text NOT NULL,
  action text NOT NULL,
  entity text NOT NULL,
  entity_id text NOT NULL,
  before_json text CHECK (before_json IS NULL OR before_json IS JSON),
  after_json text CHECK (after_json IS NULL OR after_json IS JSON),
  reason text NOT NULL DEFAULT '',
  created_ms bigint NOT NULL,
  PRIMARY KEY (org_id, id),
  FOREIGN KEY (org_id) REFERENCES organizations (id)
);
CREATE TABLE org_settings (
  org_id text NOT NULL,
  key text NOT NULL,
  value_json text NOT NULL CHECK (value_json IS JSON),
  updated_ms bigint NOT NULL,
  PRIMARY KEY (org_id, key),
  FOREIGN KEY (org_id) REFERENCES organizations (id)
);
CREATE TABLE accounts (
  id text NOT NULL,
  org_id text NOT NULL,
  code text NOT NULL,
  name text NOT NULL,
  kind text NOT NULL CHECK (kind IN ('asset','liability','equity','income','expense')),
  is_system bigint NOT NULL DEFAULT 0,
  archived bigint NOT NULL DEFAULT 0,
  role text NOT NULL DEFAULT '' CHECK (role IN ('','money')),
  PRIMARY KEY (org_id, id),
  UNIQUE (org_id, code),
  FOREIGN KEY (org_id) REFERENCES organizations (id)
);
CREATE TABLE bank_accounts (
  org_id text NOT NULL,
  account_id text NOT NULL,
  bank_name text NOT NULL,
  number_last4 text NOT NULL CHECK (length(number_last4) <= 4),
  updated_ms bigint NOT NULL,
  PRIMARY KEY (org_id, account_id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, account_id) REFERENCES accounts (org_id, id)
);
CREATE TABLE price_lists (
  id text NOT NULL,
  org_id text NOT NULL,
  name text NOT NULL,
  percent_off_bp bigint NOT NULL DEFAULT 0 CHECK (percent_off_bp BETWEEN 0 AND 10000),
  valid_from text,
  valid_to text,
  archived bigint NOT NULL DEFAULT 0,
  updated_ms bigint NOT NULL,
  PRIMARY KEY (org_id, id),
  FOREIGN KEY (org_id) REFERENCES organizations (id)
);
CREATE TABLE parties (
  id text NOT NULL,
  org_id text NOT NULL,
  is_customer bigint NOT NULL DEFAULT 1,
  is_supplier bigint NOT NULL DEFAULT 0,
  name text NOT NULL CHECK (length(trim(name)) > 0),
  name_alt text NOT NULL DEFAULT '',
  phone text NOT NULL DEFAULT '',
  gstin text NOT NULL DEFAULT '',
  state_code text,
  address text NOT NULL DEFAULT '',
  search_text text NOT NULL DEFAULT '',
  search_key text NOT NULL DEFAULT '',
  archived bigint NOT NULL DEFAULT 0,
  created_ms bigint NOT NULL,
  updated_ms bigint NOT NULL,
  gst_treatment text NOT NULL DEFAULT 'normal' CHECK (gst_treatment IN ('normal','sez','export')),
  credit_days bigint CHECK (credit_days BETWEEN 0 AND 3650),
  pan text NOT NULL DEFAULT '',
  credit_limit_paise bigint CHECK (credit_limit_paise >= 0),
  price_list_id text,
  licence_no text NOT NULL DEFAULT '',
  city text NOT NULL DEFAULT '',
  pin text NOT NULL DEFAULT '',
  PRIMARY KEY (org_id, id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, price_list_id) REFERENCES price_lists (org_id, id)
);
CREATE TABLE products (
  id text NOT NULL,
  org_id text NOT NULL,
  name text NOT NULL CHECK (length(trim(name)) > 0),
  name_alt text NOT NULL DEFAULT '',
  barcode text NOT NULL DEFAULT '',
  hsn text NOT NULL DEFAULT '',
  unit text NOT NULL,
  tax_category_code text NOT NULL,
  track_stock bigint NOT NULL CHECK (track_stock IN (0,1)),
  selling_price_e4 bigint NOT NULL CHECK (selling_price_e4 >= 0),
  price_includes_tax bigint NOT NULL CHECK (price_includes_tax IN (0,1)),
  purchase_price_e4 bigint NOT NULL DEFAULT 0 CHECK (purchase_price_e4 >= 0),
  mrp_paise bigint CHECK (mrp_paise > 0),
  low_stock_e3 bigint NOT NULL DEFAULT 0 CHECK (low_stock_e3 >= 0),
  search_text text NOT NULL DEFAULT '',
  search_key text NOT NULL DEFAULT '',
  archived bigint NOT NULL DEFAULT 0,
  created_ms bigint NOT NULL,
  updated_ms bigint NOT NULL,
  tracking text NOT NULL DEFAULT 'none' CHECK (tracking IN ('none','batch','expiry','serial')),
  sku text NOT NULL DEFAULT '',
  category text NOT NULL DEFAULT '',
  brand text NOT NULL DEFAULT '',
  manufacturer text NOT NULL DEFAULT '',
  description text NOT NULL DEFAULT '',
  is_combo bigint NOT NULL DEFAULT 0 CHECK (is_combo IN (0,1)),
  pack_base_e3 bigint NOT NULL DEFAULT 1000 CHECK (pack_base_e3 > 0),
  PRIMARY KEY (org_id, id),
  FOREIGN KEY (org_id) REFERENCES organizations (id)
);
CREATE TABLE product_units (
  org_id text NOT NULL,
  product_id text NOT NULL,
  unit text NOT NULL,
  base_qty_e3 bigint NOT NULL CHECK (base_qty_e3 > 0),
  barcode text NOT NULL DEFAULT '',
  selling_price_e4 bigint CHECK (selling_price_e4 >= 0),
  PRIMARY KEY (org_id, product_id, unit),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, product_id) REFERENCES products (org_id, id)
);
CREATE TABLE combo_items (
  org_id text NOT NULL,
  combo_id text NOT NULL,
  product_id text NOT NULL,
  qty_e3 bigint NOT NULL CHECK (qty_e3 > 0),
  PRIMARY KEY (org_id, combo_id, product_id),
  CHECK (combo_id <> product_id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, combo_id) REFERENCES products (org_id, id),
  FOREIGN KEY (org_id, product_id) REFERENCES products (org_id, id)
);
CREATE TABLE price_list_items (
  org_id text NOT NULL,
  price_list_id text NOT NULL,
  product_id text NOT NULL,
  min_qty_e3 bigint NOT NULL CHECK (min_qty_e3 >= 0),
  price_e4 bigint NOT NULL CHECK (price_e4 >= 0),
  PRIMARY KEY (org_id, price_list_id, product_id, min_qty_e3),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, price_list_id) REFERENCES price_lists (org_id, id),
  FOREIGN KEY (org_id, product_id) REFERENCES products (org_id, id)
);
CREATE TABLE schemes (
  id text NOT NULL,
  org_id text NOT NULL,
  product_id text NOT NULL,
  buy_qty_e3 bigint NOT NULL CHECK (buy_qty_e3 > 0),
  free_qty_e3 bigint NOT NULL CHECK (free_qty_e3 > 0),
  valid_from text,
  valid_to text,
  archived bigint NOT NULL DEFAULT 0,
  updated_ms bigint NOT NULL,
  PRIMARY KEY (org_id, id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, product_id) REFERENCES products (org_id, id)
);
CREATE TABLE coupons (
  id text NOT NULL,
  org_id text NOT NULL,
  code text NOT NULL,
  percent_bp bigint CHECK (percent_bp BETWEEN 1 AND 10000),
  amount_paise bigint CHECK (amount_paise > 0),
  min_bill_paise bigint NOT NULL DEFAULT 0,
  valid_from text,
  valid_to text,
  max_uses bigint CHECK (max_uses > 0),
  archived bigint NOT NULL DEFAULT 0,
  updated_ms bigint NOT NULL,
  PRIMARY KEY (org_id, id),
  CHECK ((percent_bp IS NULL) <> (amount_paise IS NULL)),
  FOREIGN KEY (org_id) REFERENCES organizations (id)
);
CREATE TABLE medicine_details (
  org_id text NOT NULL,
  product_id text NOT NULL,
  salt text NOT NULL DEFAULT '',
  salt_key text NOT NULL DEFAULT '',
  schedule text NOT NULL DEFAULT '' CHECK (schedule IN ('','H','H1','X','G')),
  dose_form text NOT NULL DEFAULT '',
  pack_size text NOT NULL DEFAULT '',
  ayurveda_kind text NOT NULL DEFAULT '' CHECK (ayurveda_kind IN ('','classical','proprietary')),
  reference_book text NOT NULL DEFAULT '',
  licence_no text NOT NULL DEFAULT '',
  ingredients text NOT NULL DEFAULT '',
  shelf_life_months bigint CHECK (shelf_life_months > 0),
  label_checks text NOT NULL DEFAULT '{}' CHECK (label_checks IS JSON),
  PRIMARY KEY (org_id, product_id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, product_id) REFERENCES products (org_id, id)
);
CREATE TABLE batches (
  id text NOT NULL,
  org_id text NOT NULL,
  product_id text NOT NULL,
  batch_no text NOT NULL CHECK (length(batch_no) > 0),
  made_on text,
  expires_on text,
  mrp_paise bigint CHECK (mrp_paise > 0),
  blocked bigint NOT NULL DEFAULT 0 CHECK (blocked IN (0,1)),
  updated_ms bigint NOT NULL,
  PRIMARY KEY (org_id, id),
  UNIQUE (org_id, product_id, batch_no),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, product_id) REFERENCES products (org_id, id)
);
CREATE TABLE serials (
  id text NOT NULL,
  org_id text NOT NULL,
  product_id text NOT NULL,
  serial_no text NOT NULL CHECK (length(serial_no) > 0),
  warehouse_id text,
  PRIMARY KEY (org_id, id),
  UNIQUE (org_id, product_id, serial_no),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, product_id) REFERENCES products (org_id, id),
  FOREIGN KEY (org_id, warehouse_id) REFERENCES warehouses (org_id, id)
);
CREATE TABLE stock_levels (
  org_id text NOT NULL,
  warehouse_id text NOT NULL,
  product_id text NOT NULL,
  min_e3 bigint NOT NULL DEFAULT 0 CHECK (min_e3 >= 0),
  max_e3 bigint CHECK (max_e3 > 0),
  rack text NOT NULL DEFAULT '',
  PRIMARY KEY (org_id, warehouse_id, product_id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, warehouse_id) REFERENCES warehouses (org_id, id),
  FOREIGN KEY (org_id, product_id) REFERENCES products (org_id, id)
);
CREATE TABLE documents (
  id text NOT NULL,
  org_id text NOT NULL,
  branch_id text NOT NULL,
  gst_registration_id text NOT NULL,
  device_id text NOT NULL,
  user_id text NOT NULL,
  doc_type text NOT NULL,
  number text NOT NULL CHECK (length(number) BETWEEN 1 AND 16),
  fy text NOT NULL,
  doc_date text NOT NULL,
  party_id text,
  registration_type text NOT NULL,
  seller_json text NOT NULL CHECK (seller_json IS JSON),
  buyer_json text NOT NULL CHECK (buyer_json IS JSON),
  buyer_name text NOT NULL,
  buyer_gstin text NOT NULL,
  place_of_supply text,
  supply text NOT NULL CHECK (supply IN ('intra_state','inter_state','untaxed')),
  supply_reason text NOT NULL,
  discount_paise bigint NOT NULL,
  taxable_paise bigint NOT NULL,
  cgst_paise bigint NOT NULL,
  sgst_paise bigint NOT NULL,
  igst_paise bigint NOT NULL,
  round_off_paise bigint NOT NULL,
  payable_paise bigint NOT NULL,
  notes text NOT NULL DEFAULT '',
  created_ms bigint NOT NULL,
  due_date text,
  terms text NOT NULL DEFAULT '',
  source_document_id text,
  print_json text NOT NULL DEFAULT '{}' CHECK (print_json IS JSON),
  ref_number text NOT NULL DEFAULT '',
  ref_date text,
  reverse_charge bigint NOT NULL DEFAULT 0 CHECK (reverse_charge IN (0,1)),
  credit_claimed bigint NOT NULL DEFAULT 1 CHECK (credit_claimed IN (0,1)),
  PRIMARY KEY (org_id, id),
  CHECK (payable_paise = taxable_paise + cgst_paise + sgst_paise + igst_paise + round_off_paise),
  UNIQUE (org_id, gst_registration_id, fy, number),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, branch_id) REFERENCES branches (org_id, id),
  FOREIGN KEY (org_id, gst_registration_id) REFERENCES gst_registrations (org_id, id),
  FOREIGN KEY (org_id, device_id) REFERENCES devices (org_id, id),
  FOREIGN KEY (org_id, user_id) REFERENCES users (org_id, id),
  FOREIGN KEY (org_id, party_id) REFERENCES parties (org_id, id),
  FOREIGN KEY (org_id, source_document_id) REFERENCES documents (org_id, id)
);
CREATE TABLE document_items (
  org_id text NOT NULL,
  id text NOT NULL,
  document_id text NOT NULL,
  line_no bigint NOT NULL,
  product_id text NOT NULL,
  name text NOT NULL,
  name_alt text NOT NULL,
  hsn text NOT NULL,
  unit text NOT NULL,
  tax_category_code text NOT NULL,
  qty_e3 bigint NOT NULL CHECK (qty_e3 > 0),
  free_qty_e3 bigint NOT NULL CHECK (free_qty_e3 >= 0),
  unit_price_e4 bigint NOT NULL,
  price_includes_tax bigint NOT NULL,
  rate_bp bigint NOT NULL,
  gross_paise bigint NOT NULL,
  line_discount_paise bigint NOT NULL,
  invoice_discount_paise bigint NOT NULL,
  taxable_paise bigint NOT NULL,
  cgst_paise bigint NOT NULL,
  sgst_paise bigint NOT NULL,
  igst_paise bigint NOT NULL,
  cost_paise bigint NOT NULL DEFAULT 0,
  restocked bigint NOT NULL DEFAULT 1 CHECK (restocked IN (0,1)),
  unit_base_e3 bigint NOT NULL DEFAULT 1000 CHECK (unit_base_e3 > 0),
  mrp_paise bigint,
  parts_json text NOT NULL DEFAULT '[]' CHECK (parts_json IS JSON),
  PRIMARY KEY (org_id, id),
  UNIQUE (org_id, document_id, line_no),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, document_id) REFERENCES documents (org_id, id),
  FOREIGN KEY (org_id, product_id) REFERENCES products (org_id, id)
);
CREATE TABLE document_charges (
  org_id text NOT NULL,
  document_id text NOT NULL,
  line_no bigint NOT NULL,
  name text NOT NULL,
  tax_category_code text NOT NULL,
  amount_paise bigint NOT NULL CHECK (amount_paise > 0),
  includes_tax bigint NOT NULL CHECK (includes_tax IN (0,1)),
  rate_bp bigint NOT NULL,
  taxable_paise bigint NOT NULL,
  cgst_paise bigint NOT NULL,
  sgst_paise bigint NOT NULL,
  igst_paise bigint NOT NULL,
  PRIMARY KEY (org_id, document_id, line_no),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, document_id) REFERENCES documents (org_id, id)
);
CREATE TABLE document_status (
  org_id text NOT NULL,
  document_id text NOT NULL,
  paid_paise bigint NOT NULL DEFAULT 0 CHECK (paid_paise >= 0),
  cancelled_ms bigint,
  cancel_reason text NOT NULL DEFAULT '',
  closed_ms bigint,
  PRIMARY KEY (org_id, document_id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, document_id) REFERENCES documents (org_id, id)
);
CREATE TABLE document_links (
  org_id text NOT NULL,
  from_item_id text NOT NULL,
  to_item_id text NOT NULL,
  relation text NOT NULL CHECK (relation IN ('converted','returned','corrected')),
  qty_e3 bigint NOT NULL CHECK (qty_e3 > 0),
  PRIMARY KEY (org_id, from_item_id, to_item_id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, from_item_id) REFERENCES document_items (org_id, id),
  FOREIGN KEY (org_id, to_item_id) REFERENCES document_items (org_id, id)
);
CREATE TABLE item_batches (
  org_id text NOT NULL,
  item_id text NOT NULL,
  batch_id text NOT NULL,
  batch_no text NOT NULL,
  expires_on text,
  mrp_paise bigint,
  qty_e3 bigint NOT NULL CHECK (qty_e3 > 0),
  maker text NOT NULL DEFAULT '',
  PRIMARY KEY (org_id, item_id, batch_id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, item_id) REFERENCES document_items (org_id, id),
  FOREIGN KEY (org_id, batch_id) REFERENCES batches (org_id, id)
);
CREATE TABLE item_serials (
  org_id text NOT NULL,
  item_id text NOT NULL,
  serial_id text NOT NULL,
  PRIMARY KEY (org_id, item_id, serial_id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, item_id) REFERENCES document_items (org_id, id),
  FOREIGN KEY (org_id, serial_id) REFERENCES serials (org_id, id)
);
CREATE TABLE receipt_faults (
  org_id text NOT NULL,
  item_id text NOT NULL,
  short_e3 bigint NOT NULL CHECK (short_e3 >= 0),
  damaged_e3 bigint NOT NULL CHECK (damaged_e3 >= 0),
  PRIMARY KEY (org_id, item_id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, item_id) REFERENCES document_items (org_id, id)
);
CREATE TABLE coupon_uses (
  org_id text NOT NULL,
  document_id text NOT NULL,
  coupon_id text NOT NULL,
  PRIMARY KEY (org_id, document_id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, document_id) REFERENCES documents (org_id, id),
  FOREIGN KEY (org_id, coupon_id) REFERENCES coupons (org_id, id)
);
CREATE TABLE prescriptions (
  document_id text NOT NULL,
  org_id text NOT NULL,
  patient text NOT NULL,
  patient_address text NOT NULL,
  prescriber text NOT NULL,
  prescriber_reg_no text NOT NULL,
  prescriber_address text NOT NULL,
  prescribed_on text,
  created_ms bigint NOT NULL,
  PRIMARY KEY (org_id, document_id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, document_id) REFERENCES documents (org_id, id)
);
CREATE TABLE transport_details (
  org_id text NOT NULL,
  document_id text NOT NULL,
  purpose text NOT NULL DEFAULT 'supply',
  mode text NOT NULL DEFAULT '',
  transporter_id text NOT NULL DEFAULT '',
  transporter_name text NOT NULL DEFAULT '',
  transport_doc_no text NOT NULL DEFAULT '',
  transport_doc_date text,
  vehicle_no text NOT NULL DEFAULT '',
  distance_km bigint NOT NULL DEFAULT 0 CHECK (distance_km BETWEEN 0 AND 4000),
  ship_json text CHECK (ship_json IS JSON),
  updated_ms bigint NOT NULL,
  PRIMARY KEY (org_id, document_id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, document_id) REFERENCES documents (org_id, id)
);
CREATE TABLE government_numbers (
  org_id text NOT NULL,
  document_id text NOT NULL,
  kind text NOT NULL CHECK (kind IN ('irn','eway_bill')),
  number text NOT NULL CHECK (length(number) > 0),
  ack_number text NOT NULL DEFAULT '',
  number_date text,
  valid_until text,
  signed_qr text NOT NULL DEFAULT '',
  cancelled_ms bigint,
  updated_ms bigint NOT NULL,
  PRIMARY KEY (org_id, document_id, kind, number),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, document_id) REFERENCES documents (org_id, id)
);
CREATE TABLE transfers (
  id text NOT NULL,
  org_id text NOT NULL,
  from_warehouse_id text NOT NULL,
  to_warehouse_id text NOT NULL,
  notes text NOT NULL,
  user_id text NOT NULL,
  sent_ms bigint NOT NULL,
  received_ms bigint,
  PRIMARY KEY (org_id, id),
  CHECK (from_warehouse_id <> to_warehouse_id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, from_warehouse_id) REFERENCES warehouses (org_id, id),
  FOREIGN KEY (org_id, to_warehouse_id) REFERENCES warehouses (org_id, id),
  FOREIGN KEY (org_id, user_id) REFERENCES users (org_id, id)
);
CREATE TABLE transfer_items (
  org_id text NOT NULL,
  transfer_id text NOT NULL,
  line_no bigint NOT NULL,
  product_id text NOT NULL,
  batch_id text,
  qty_e3 bigint NOT NULL CHECK (qty_e3 > 0),
  value_paise bigint NOT NULL,
  PRIMARY KEY (org_id, transfer_id, line_no),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, transfer_id) REFERENCES transfers (org_id, id),
  FOREIGN KEY (org_id, product_id) REFERENCES products (org_id, id),
  FOREIGN KEY (org_id, batch_id) REFERENCES batches (org_id, id)
);
CREATE TABLE stock_counts (
  id text NOT NULL,
  org_id text NOT NULL,
  warehouse_id text NOT NULL,
  name text NOT NULL,
  started_ms bigint NOT NULL,
  finished_ms bigint,
  PRIMARY KEY (org_id, id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, warehouse_id) REFERENCES warehouses (org_id, id)
);
CREATE TABLE stock_count_items (
  org_id text NOT NULL,
  count_id text NOT NULL,
  product_id text NOT NULL,
  batch_id text NOT NULL DEFAULT '',
  counted_e3 bigint NOT NULL CHECK (counted_e3 >= 0),
  expected_e3 bigint,
  PRIMARY KEY (org_id, count_id, product_id, batch_id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, count_id) REFERENCES stock_counts (org_id, id),
  FOREIGN KEY (org_id, product_id) REFERENCES products (org_id, id)
);
CREATE TABLE inventory_movements (
  id text NOT NULL,
  org_id text NOT NULL,
  warehouse_id text NOT NULL,
  product_id text NOT NULL,
  kind text NOT NULL,
  qty_e3 bigint NOT NULL CHECK (qty_e3 <> 0),
  value_paise bigint NOT NULL,
  document_id text,
  user_id text NOT NULL,
  device_id text NOT NULL,
  reason text NOT NULL DEFAULT '',
  created_ms bigint NOT NULL,
  batch_id text,
  PRIMARY KEY (org_id, id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, warehouse_id) REFERENCES warehouses (org_id, id),
  FOREIGN KEY (org_id, product_id) REFERENCES products (org_id, id),
  FOREIGN KEY (org_id, document_id) REFERENCES documents (org_id, id),
  FOREIGN KEY (org_id, user_id) REFERENCES users (org_id, id),
  FOREIGN KEY (org_id, device_id) REFERENCES devices (org_id, id),
  FOREIGN KEY (org_id, batch_id) REFERENCES batches (org_id, id)
);
CREATE TABLE payments (
  id text NOT NULL,
  org_id text NOT NULL,
  party_id text,
  pay_date text NOT NULL,
  method text NOT NULL CHECK (method IN ('cash','upi','bank','card','cheque')),
  amount_paise bigint NOT NULL CHECK (amount_paise > 0),
  reference text NOT NULL DEFAULT '',
  user_id text NOT NULL,
  device_id text NOT NULL,
  created_ms bigint NOT NULL,
  direction text NOT NULL DEFAULT 'in' CHECK (direction IN ('in','out')),
  number text NOT NULL DEFAULT '',
  notes text NOT NULL DEFAULT '',
  side text NOT NULL DEFAULT 'customer' CHECK (side IN ('customer','supplier')),
  bank_account_id text,
  PRIMARY KEY (org_id, id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, party_id) REFERENCES parties (org_id, id),
  FOREIGN KEY (org_id, user_id) REFERENCES users (org_id, id),
  FOREIGN KEY (org_id, device_id) REFERENCES devices (org_id, id),
  FOREIGN KEY (org_id, bank_account_id) REFERENCES accounts (org_id, id)
);
CREATE TABLE payment_status (
  org_id text NOT NULL,
  payment_id text NOT NULL,
  used_paise bigint NOT NULL DEFAULT 0 CHECK (used_paise >= 0),
  cancelled_ms bigint,
  cancel_reason text NOT NULL DEFAULT '',
  PRIMARY KEY (org_id, payment_id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, payment_id) REFERENCES payments (org_id, id)
);
CREATE TABLE cheques (
  org_id text NOT NULL,
  payment_id text NOT NULL,
  cheque_date text NOT NULL,
  state text NOT NULL CHECK (state IN ('waiting','cleared','bounced')),
  updated_ms bigint NOT NULL,
  PRIMARY KEY (org_id, payment_id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, payment_id) REFERENCES payments (org_id, id)
);
CREATE TABLE settlements (
  id text NOT NULL,
  org_id text NOT NULL,
  credit_payment_id text,
  credit_document_id text,
  debit_payment_id text,
  debit_document_id text,
  amount_paise bigint NOT NULL CHECK (amount_paise <> 0),
  reverses_id text,
  created_ms bigint NOT NULL,
  PRIMARY KEY (org_id, id),
  CHECK ((credit_payment_id IS NULL) <> (credit_document_id IS NULL)),
  CHECK ((debit_payment_id IS NULL) <> (debit_document_id IS NULL)),
  CHECK ((amount_paise < 0) = (reverses_id IS NOT NULL)),
  UNIQUE (org_id, reverses_id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, credit_payment_id) REFERENCES payments (org_id, id),
  FOREIGN KEY (org_id, credit_document_id) REFERENCES documents (org_id, id),
  FOREIGN KEY (org_id, debit_payment_id) REFERENCES payments (org_id, id),
  FOREIGN KEY (org_id, debit_document_id) REFERENCES documents (org_id, id),
  FOREIGN KEY (org_id, reverses_id) REFERENCES settlements (org_id, id)
);
CREATE TABLE expenses (
  id text NOT NULL,
  org_id text NOT NULL,
  branch_id text NOT NULL,
  account_id text NOT NULL,
  expense_date text NOT NULL,
  method text NOT NULL CHECK (method IN ('cash','upi','bank','card','cheque')),
  amount_paise bigint NOT NULL CHECK (amount_paise > 0),
  paid_to text NOT NULL,
  notes text NOT NULL,
  user_id text NOT NULL,
  device_id text NOT NULL,
  created_ms bigint NOT NULL,
  bank_account_id text,
  PRIMARY KEY (org_id, id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, branch_id) REFERENCES branches (org_id, id),
  FOREIGN KEY (org_id, account_id) REFERENCES accounts (org_id, id),
  FOREIGN KEY (org_id, user_id) REFERENCES users (org_id, id),
  FOREIGN KEY (org_id, device_id) REFERENCES devices (org_id, id),
  FOREIGN KEY (org_id, bank_account_id) REFERENCES accounts (org_id, id)
);
CREATE TABLE expense_status (
  org_id text NOT NULL,
  expense_id text NOT NULL,
  cancelled_ms bigint,
  cancel_reason text NOT NULL DEFAULT '',
  PRIMARY KEY (org_id, expense_id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, expense_id) REFERENCES expenses (org_id, id)
);
CREATE TABLE journal_vouchers (
  id text NOT NULL,
  org_id text NOT NULL,
  kind text NOT NULL CHECK (kind IN ('journal','contra','opening','shift','year_close')),
  number bigint NOT NULL,
  voucher_date text NOT NULL,
  notes text NOT NULL,
  user_id text NOT NULL,
  device_id text NOT NULL,
  created_ms bigint NOT NULL,
  series text NOT NULL DEFAULT '',
  PRIMARY KEY (org_id, id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, user_id) REFERENCES users (org_id, id),
  FOREIGN KEY (org_id, device_id) REFERENCES devices (org_id, id)
);
CREATE TABLE journal_voucher_status (
  org_id text NOT NULL,
  voucher_id text NOT NULL,
  cancelled_ms bigint,
  cancel_reason text NOT NULL DEFAULT '',
  PRIMARY KEY (org_id, voucher_id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, voucher_id) REFERENCES journal_vouchers (org_id, id)
);
CREATE TABLE journal_entries (
  id text NOT NULL,
  org_id text NOT NULL,
  entry_date text NOT NULL,
  source_type text NOT NULL,
  source_id text NOT NULL,
  reverses_id text,
  posted bigint NOT NULL DEFAULT 1 CHECK (posted IN (0,1)),
  created_ms bigint NOT NULL,
  PRIMARY KEY (org_id, id),
  UNIQUE (org_id, reverses_id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, reverses_id) REFERENCES journal_entries (org_id, id)
);
CREATE TABLE journal_lines (
  org_id text NOT NULL,
  entry_id text NOT NULL,
  line_no bigint NOT NULL,
  account_id text NOT NULL,
  party_id text,
  debit_paise bigint NOT NULL CHECK (debit_paise >= 0),
  credit_paise bigint NOT NULL CHECK (credit_paise >= 0),
  PRIMARY KEY (org_id, entry_id, line_no),
  CHECK ((debit_paise = 0) <> (credit_paise = 0)),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, entry_id) REFERENCES journal_entries (org_id, id),
  FOREIGN KEY (org_id, account_id) REFERENCES accounts (org_id, id),
  FOREIGN KEY (org_id, party_id) REFERENCES parties (org_id, id)
);
CREATE TABLE bank_statement_lines (
  org_id text NOT NULL,
  id text NOT NULL,
  account_id text NOT NULL,
  line_date text NOT NULL,
  details text NOT NULL,
  amount_paise bigint NOT NULL CHECK (amount_paise <> 0),
  fingerprint text NOT NULL,
  PRIMARY KEY (org_id, id),
  UNIQUE (org_id, account_id, fingerprint),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, account_id) REFERENCES accounts (org_id, id)
);
CREATE TABLE reconciliations (
  org_id text NOT NULL,
  statement_line_id text NOT NULL,
  journal_entry_id text NOT NULL,
  user_id text NOT NULL,
  confirmed_ms bigint NOT NULL,
  PRIMARY KEY (org_id, statement_line_id, journal_entry_id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, statement_line_id) REFERENCES bank_statement_lines (org_id, id),
  FOREIGN KEY (org_id, journal_entry_id) REFERENCES journal_entries (org_id, id),
  FOREIGN KEY (org_id, user_id) REFERENCES users (org_id, id)
);
CREATE TABLE cash_shifts (
  id text NOT NULL,
  org_id text NOT NULL,
  device_id text NOT NULL,
  user_id text NOT NULL,
  opened_ms bigint NOT NULL,
  opening_paise bigint NOT NULL CHECK (opening_paise >= 0),
  closed_ms bigint,
  expected_paise bigint,
  counted_paise bigint CHECK (counted_paise >= 0),
  notes text NOT NULL DEFAULT '',
  PRIMARY KEY (org_id, id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, device_id) REFERENCES devices (org_id, id),
  FOREIGN KEY (org_id, user_id) REFERENCES users (org_id, id)
);
CREATE TABLE gst_returns (
  org_id text NOT NULL,
  gst_registration_id text NOT NULL,
  form text NOT NULL CHECK (form IN ('gstr1','gstr3b')),
  period_from text NOT NULL,
  period_to text NOT NULL,
  file_made_ms bigint,
  ack_number text NOT NULL DEFAULT '',
  filed_on text,
  updated_ms bigint NOT NULL,
  PRIMARY KEY (org_id, gst_registration_id, form, period_from, period_to),
  CHECK ((ack_number = '') = (filed_on IS NULL)),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, gst_registration_id) REFERENCES gst_registrations (org_id, id)
);
CREATE TABLE financial_years (
  org_id text NOT NULL,
  fy text NOT NULL,
  closed_ms bigint,
  PRIMARY KEY (org_id, fy),
  FOREIGN KEY (org_id) REFERENCES organizations (id)
);
CREATE TABLE period_locks (
  org_id text NOT NULL,
  locked_until text NOT NULL,
  PRIMARY KEY (org_id),
  FOREIGN KEY (org_id) REFERENCES organizations (id)
);
CREATE TABLE files (
  org_id text NOT NULL,
  sha256 text NOT NULL CHECK (length(sha256) = 64),
  mime text NOT NULL CHECK (mime IN ('image/png','image/jpeg')),
  content bytea NOT NULL DEFAULT '',
  created_ms bigint NOT NULL,
  PRIMARY KEY (org_id, sha256),
  FOREIGN KEY (org_id) REFERENCES organizations (id)
);
CREATE TABLE attachments (
  id text NOT NULL,
  org_id text NOT NULL,
  entity text NOT NULL CHECK (entity IN ('document','payment','product','party')),
  entity_id text NOT NULL,
  sha256 text NOT NULL,
  name text NOT NULL,
  created_ms bigint NOT NULL,
  removed_ms bigint,
  PRIMARY KEY (org_id, id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, sha256) REFERENCES files (org_id, sha256)
);
CREATE TABLE health_access_log (
  id text NOT NULL,
  org_id text NOT NULL,
  user_id text NOT NULL,
  what text NOT NULL,
  created_ms bigint NOT NULL,
  PRIMARY KEY (org_id, id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, user_id) REFERENCES users (org_id, id)
);
CREATE TABLE import_runs (
  id text NOT NULL,
  org_id text NOT NULL,
  entity text NOT NULL CHECK (entity IN ('product','party')),
  file_name text NOT NULL,
  created_ms bigint NOT NULL,
  undone_ms bigint,
  PRIMARY KEY (org_id, id),
  FOREIGN KEY (org_id) REFERENCES organizations (id)
);
CREATE TABLE import_rows (
  org_id text NOT NULL,
  run_id text NOT NULL,
  row_no bigint NOT NULL,
  entity_id text NOT NULL,
  PRIMARY KEY (org_id, run_id, row_no),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, run_id) REFERENCES import_runs (org_id, id)
);
CREATE TABLE attendance (
  id text NOT NULL,
  org_id text NOT NULL,
  user_id text NOT NULL,
  day text NOT NULL,
  state text NOT NULL CHECK (state IN ('present','half','leave','absent')),
  note text NOT NULL DEFAULT '',
  marked_by text NOT NULL,
  updated_ms bigint NOT NULL,
  PRIMARY KEY (org_id, id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, user_id) REFERENCES users (org_id, id),
  FOREIGN KEY (org_id, marked_by) REFERENCES users (org_id, id)
);
CREATE TABLE tasks (
  id text NOT NULL,
  org_id text NOT NULL,
  title text NOT NULL CHECK (length(trim(title)) > 0),
  details text NOT NULL DEFAULT '',
  for_user text,
  due_on text,
  made_by text NOT NULL,
  done_ms bigint,
  done_by text,
  archived bigint NOT NULL DEFAULT 0,
  updated_ms bigint NOT NULL,
  PRIMARY KEY (org_id, id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, for_user) REFERENCES users (org_id, id),
  FOREIGN KEY (org_id, made_by) REFERENCES users (org_id, id),
  FOREIGN KEY (org_id, done_by) REFERENCES users (org_id, id)
);
CREATE TABLE targets (
  id text NOT NULL,
  org_id text NOT NULL,
  user_id text,
  month text NOT NULL CHECK (length(month) = 7),
  amount_paise bigint NOT NULL CHECK (amount_paise >= 0),
  updated_ms bigint NOT NULL,
  PRIMARY KEY (org_id, id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, user_id) REFERENCES users (org_id, id)
);
CREATE TABLE approvals (
  id text NOT NULL,
  org_id text NOT NULL,
  needs_json text NOT NULL CHECK (needs_json IS JSON),
  entity_id text NOT NULL,
  title text NOT NULL,
  reason text NOT NULL DEFAULT '',
  asked_by text NOT NULL,
  device_id text NOT NULL,
  created_ms bigint NOT NULL,
  answer text CHECK (answer IN ('approved','refused')),
  answered_by text,
  answered_ms bigint,
  note text NOT NULL DEFAULT '',
  used_ms bigint,
  PRIMARY KEY (org_id, id),
  CHECK ((answer IS NULL) = (answered_by IS NULL)),
  CHECK (answered_by IS NULL OR answered_by <> asked_by),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, asked_by) REFERENCES users (org_id, id),
  FOREIGN KEY (org_id, device_id) REFERENCES devices (org_id, id),
  FOREIGN KEY (org_id, answered_by) REFERENCES users (org_id, id)
);
CREATE TABLE attention (
  id text NOT NULL,
  org_id text NOT NULL,
  kind text NOT NULL,
  entity text NOT NULL,
  entity_id text NOT NULL,
  field text NOT NULL DEFAULT '',
  kept_json text NOT NULL DEFAULT 'null' CHECK (kept_json IS JSON),
  other_json text NOT NULL DEFAULT 'null' CHECK (other_json IS JSON),
  event_id text NOT NULL DEFAULT '',
  device_id text NOT NULL DEFAULT '',
  user_id text NOT NULL DEFAULT '',
  created_ms bigint NOT NULL,
  resolved_ms bigint,
  resolved_by text NOT NULL DEFAULT '',
  chosen text NOT NULL DEFAULT '',
  PRIMARY KEY (org_id, id),
  FOREIGN KEY (org_id) REFERENCES organizations (id)
);
CREATE TABLE drafts (
  id text NOT NULL,
  org_id text NOT NULL,
  device_id text NOT NULL,
  kind text NOT NULL,
  title text NOT NULL,
  payable_paise bigint NOT NULL,
  body_json text NOT NULL CHECK (body_json IS JSON),
  updated_ms bigint NOT NULL,
  user_id text,
  PRIMARY KEY (org_id, id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, device_id) REFERENCES devices (org_id, id),
  FOREIGN KEY (org_id, user_id) REFERENCES users (org_id, id)
);
CREATE TABLE stock_balances (
  org_id text NOT NULL,
  warehouse_id text NOT NULL,
  product_id text NOT NULL,
  qty_e3 bigint NOT NULL,
  value_paise bigint NOT NULL,
  PRIMARY KEY (org_id, warehouse_id, product_id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, warehouse_id) REFERENCES warehouses (org_id, id),
  FOREIGN KEY (org_id, product_id) REFERENCES products (org_id, id)
);
CREATE TABLE batch_balances (
  org_id text NOT NULL,
  warehouse_id text NOT NULL,
  batch_id text NOT NULL,
  qty_e3 bigint NOT NULL,
  PRIMARY KEY (org_id, warehouse_id, batch_id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, warehouse_id) REFERENCES warehouses (org_id, id),
  FOREIGN KEY (org_id, batch_id) REFERENCES batches (org_id, id)
);
CREATE TABLE cost_layers (
  org_id text NOT NULL,
  id bigint GENERATED ALWAYS AS IDENTITY,
  warehouse_id text NOT NULL,
  product_id text NOT NULL,
  qty_e3 bigint NOT NULL CHECK (qty_e3 > 0),
  value_paise bigint NOT NULL,
  PRIMARY KEY (org_id, id),
  FOREIGN KEY (org_id) REFERENCES organizations (id),
  FOREIGN KEY (org_id, warehouse_id) REFERENCES warehouses (org_id, id),
  FOREIGN KEY (org_id, product_id) REFERENCES products (org_id, id)
);

-- Bills, payments, ledger and stock movements are never changed or deleted.
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON audit_logs FOR EACH ROW EXECUTE FUNCTION srv.keep_posted('before_json', 'after_json');
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON documents FOR EACH ROW EXECUTE FUNCTION srv.keep_posted();
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON document_items FOR EACH ROW EXECUTE FUNCTION srv.keep_posted();
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON document_charges FOR EACH ROW EXECUTE FUNCTION srv.keep_posted();
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON document_status FOR EACH ROW EXECUTE FUNCTION srv.keep_posted('cancelled_ms', 'closed_ms', 'cancel_reason', 'paid_paise');
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON document_links FOR EACH ROW EXECUTE FUNCTION srv.keep_posted();
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON item_batches FOR EACH ROW EXECUTE FUNCTION srv.keep_posted();
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON item_serials FOR EACH ROW EXECUTE FUNCTION srv.keep_posted();
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON receipt_faults FOR EACH ROW EXECUTE FUNCTION srv.keep_posted();
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON coupon_uses FOR EACH ROW EXECUTE FUNCTION srv.keep_posted();
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON prescriptions FOR EACH ROW EXECUTE FUNCTION srv.keep_posted();
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON transfers FOR EACH ROW EXECUTE FUNCTION srv.keep_posted('received_ms');
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON transfer_items FOR EACH ROW EXECUTE FUNCTION srv.keep_posted();
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON stock_counts FOR EACH ROW EXECUTE FUNCTION srv.keep_posted('finished_ms');
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON inventory_movements FOR EACH ROW EXECUTE FUNCTION srv.keep_posted();
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON payments FOR EACH ROW EXECUTE FUNCTION srv.keep_posted();
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON payment_status FOR EACH ROW EXECUTE FUNCTION srv.keep_posted('cancelled_ms', 'cancel_reason', 'used_paise');
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON settlements FOR EACH ROW EXECUTE FUNCTION srv.keep_posted();
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON expenses FOR EACH ROW EXECUTE FUNCTION srv.keep_posted();
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON expense_status FOR EACH ROW EXECUTE FUNCTION srv.keep_posted('cancelled_ms', 'cancel_reason');
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON journal_vouchers FOR EACH ROW EXECUTE FUNCTION srv.keep_posted();
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON journal_voucher_status FOR EACH ROW EXECUTE FUNCTION srv.keep_posted('cancelled_ms', 'cancel_reason');
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON journal_entries FOR EACH ROW EXECUTE FUNCTION srv.keep_posted('posted');
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON journal_lines FOR EACH ROW EXECUTE FUNCTION srv.keep_posted();
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON bank_statement_lines FOR EACH ROW EXECUTE FUNCTION srv.keep_posted();
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON cash_shifts FOR EACH ROW EXECUTE FUNCTION srv.keep_posted('closed_ms', 'expected_paise', 'counted_paise', 'notes');
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON files FOR EACH ROW EXECUTE FUNCTION srv.keep_posted('content');
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON attachments FOR EACH ROW EXECUTE FUNCTION srv.keep_posted('removed_ms');
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON health_access_log FOR EACH ROW EXECUTE FUNCTION srv.keep_posted();
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON import_runs FOR EACH ROW EXECUTE FUNCTION srv.keep_posted('undone_ms');
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON import_rows FOR EACH ROW EXECUTE FUNCTION srv.keep_posted();
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON approvals FOR EACH ROW EXECUTE FUNCTION srv.keep_posted('answer', 'used_ms', 'answered_by', 'answered_ms', 'note');
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON attention FOR EACH ROW EXECUTE FUNCTION srv.keep_posted('resolved_ms', 'resolved_by', 'chosen', 'other_json');

-- Totals that the server keeps to notice stock below zero and bills paid twice.
CREATE INDEX settlements_credit_document ON settlements (org_id, credit_document_id) WHERE credit_document_id IS NOT NULL;
CREATE INDEX settlements_debit_document ON settlements (org_id, debit_document_id) WHERE debit_document_id IS NOT NULL;
CREATE INDEX links_from ON document_links (org_id, from_item_id);
CREATE INDEX items_by_document ON document_items (org_id, document_id);
CREATE INDEX entries_by_source ON journal_entries (org_id, source_id);
CREATE INDEX lines_by_party ON journal_lines (org_id, party_id) WHERE party_id IS NOT NULL;
CREATE INDEX movements_by_document ON inventory_movements (org_id, document_id);
CREATE INDEX layers_by_product ON cost_layers (org_id, warehouse_id, product_id, id);
CREATE INDEX parties_by_phone ON parties (org_id, phone) WHERE phone <> '';
CREATE INDEX products_by_barcode ON products (org_id, barcode) WHERE barcode <> '';
CREATE INDEX products_by_sku ON products (org_id, sku) WHERE sku <> '';
CREATE INDEX approvals_by_entity ON approvals (org_id, entity_id);
CREATE INDEX attention_open ON attention (org_id, kind, entity_id) WHERE resolved_ms IS NULL;
CREATE UNIQUE INDEX one_open_shift ON cash_shifts (org_id, device_id) WHERE closed_ms IS NULL;

-- ---------------------------------------------------------------- the server itself
CREATE TABLE srv.meta (
  one boolean PRIMARY KEY DEFAULT true CHECK (one),
  -- Changes when the database was restored from a backup.
  epoch text NOT NULL
);
INSERT INTO srv.meta (epoch) VALUES (gen_random_uuid()::text);

CREATE TABLE srv.orgs (
  org_id text PRIMARY KEY,
  -- Number of the last change. Locked while a change is written, so numbers have no gaps.
  head bigint NOT NULL DEFAULT 0,
  -- The first copy is complete and other devices may load it.
  ready boolean NOT NULL DEFAULT false,
  created_ms bigint NOT NULL
);

-- Every accepted change with what it did, in the order in which it was applied.
CREATE TABLE srv.events (
  org_id text NOT NULL REFERENCES srv.orgs (org_id),
  seq bigint NOT NULL,
  id text NOT NULL,
  schema bigint NOT NULL,
  device_id text NOT NULL,
  user_id text NOT NULL,
  made_ms bigint NOT NULL,
  received_ms bigint NOT NULL,
  kind text NOT NULL,
  entity_id text NOT NULL,
  reason text NOT NULL,
  ops jsonb NOT NULL,
  -- It was applied exactly as sent, so the sender need not get it back.
  same boolean NOT NULL,
  PRIMARY KEY (org_id, seq),
  UNIQUE (org_id, id)
);
CREATE TRIGGER posted BEFORE UPDATE OR DELETE ON srv.events FOR EACH ROW EXECUTE FUNCTION srv.keep_posted();

-- Changes that wait for the owner, for example from a device that was removed.
CREATE TABLE srv.held (
  org_id text NOT NULL REFERENCES srv.orgs (org_id),
  id text NOT NULL,
  device_id text NOT NULL,
  user_id text NOT NULL,
  received_ms bigint NOT NULL,
  reason text NOT NULL,
  body jsonb NOT NULL,
  decided_ms bigint,
  decision text NOT NULL DEFAULT '' CHECK (decision IN ('', 'accepted', 'refused')),
  PRIMARY KEY (org_id, id)
);

-- Which device touched a bill or payment last, to refuse steps that did not know of it.
CREATE TABLE srv.touched (
  org_id text NOT NULL REFERENCES srv.orgs (org_id),
  id text NOT NULL,
  device_id text NOT NULL,
  seq bigint NOT NULL,
  PRIMARY KEY (org_id, id, device_id)
);

-- Files of the phone's own encrypted backup. The server cannot open them.
CREATE TABLE srv.backups (
  org_id text NOT NULL REFERENCES srv.orgs (org_id),
  id text NOT NULL,
  device_id text NOT NULL,
  made_ms bigint NOT NULL,
  size bigint NOT NULL,
  sha256 text NOT NULL,
  content bytea NOT NULL,
  PRIMARY KEY (org_id, id)
);

-- Sign-in is looked up before the business is known, so these have no row-level security. They
-- hold no business data.
CREATE TABLE srv.logins (
  login text PRIMARY KEY CHECK (length(login) BETWEEN 3 AND 100),
  org_id text NOT NULL REFERENCES srv.orgs (org_id),
  user_id text NOT NULL,
  password_hash text NOT NULL,
  failed bigint NOT NULL DEFAULT 0,
  locked_until_ms bigint NOT NULL DEFAULT 0,
  created_ms bigint NOT NULL,
  UNIQUE (org_id, user_id)
);
CREATE TABLE srv.sessions (
  id text PRIMARY KEY,
  org_id text NOT NULL REFERENCES srv.orgs (org_id),
  user_id text NOT NULL,
  device_id text NOT NULL,
  -- Only hashes: whoever reads the database cannot use them.
  access_hash text NOT NULL UNIQUE,
  access_until_ms bigint NOT NULL,
  refresh_hash text NOT NULL UNIQUE,
  refresh_until_ms bigint NOT NULL,
  -- The one before. Seeing it again later means that somebody copied it.
  old_refresh_hash text UNIQUE,
  rotated_ms bigint NOT NULL,
  created_ms bigint NOT NULL,
  seen_ms bigint NOT NULL,
  ended_ms bigint
);
CREATE INDEX sessions_by_device ON srv.sessions (org_id, device_id);
CREATE TABLE srv.invites (
  code_hash text PRIMARY KEY,
  org_id text NOT NULL REFERENCES srv.orgs (org_id),
  user_id text NOT NULL,
  made_by text NOT NULL,
  expires_ms bigint NOT NULL,
  used_ms bigint
);
-- One-time codes for putting a new business on this server, made by its administrator.
CREATE TABLE srv.setup_codes (
  code_hash text PRIMARY KEY,
  expires_ms bigint NOT NULL,
  used_ms bigint
);

-- ---------------------------------------------------------------- one business cannot see another
-- The server works as the role bos_app, which owns nothing and cannot switch the policies off.
DO $$
DECLARE t record;
BEGIN
  FOR t IN
    SELECT c.oid::regclass AS name, EXISTS (
      SELECT 1 FROM pg_attribute a WHERE a.attrelid = c.oid AND a.attname = 'org_id' AND NOT a.attisdropped) AS has_org
    FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
    WHERE c.relkind = 'r' AND (n.nspname = 'public'
      OR (n.nspname = 'srv' AND c.relname IN ('events', 'held', 'touched', 'backups')))
  LOOP
    EXECUTE format('ALTER TABLE %s ENABLE ROW LEVEL SECURITY', t.name);
    EXECUTE format('ALTER TABLE %s FORCE ROW LEVEL SECURITY', t.name);
    EXECUTE format('CREATE POLICY own_business ON %s USING (%I = srv.org()) WITH CHECK (%I = srv.org())',
      t.name, CASE WHEN t.has_org THEN 'org_id' ELSE 'id' END, CASE WHEN t.has_org THEN 'org_id' ELSE 'id' END);
  END LOOP;
END $$;
GRANT USAGE ON SCHEMA srv, public TO bos_app;
GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA srv, public TO bos_app;
GRANT USAGE ON ALL SEQUENCES IN SCHEMA public TO bos_app;
REVOKE UPDATE, DELETE ON srv.events FROM bos_app;
REVOKE INSERT, DELETE ON srv.meta FROM bos_app;
REVOKE INSERT, DELETE ON srv.setup_codes FROM bos_app;
