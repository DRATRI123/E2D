-- R4: staff, rights, approvals, several devices, sync with a server.
-- Units are the same as in 0001_core.sql. Runs on a used database of any released version
-- without losing anything. An app without a server keeps working as before.

-- ---------------------------------------------------------------- staff
INSERT INTO roles VALUES ('administrator'),('manager'),('accountant'),('salesperson'),('warehouse_manager'),
  ('cashier'),('marketing_manager'),('pharmacist'),('delivery'),('view_only'),('custom');
-- A role that the owner made. Rights are codes of crates/sync/src/access.rs.
CREATE TABLE custom_roles (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  name TEXT NOT NULL CHECK (length(trim(name)) > 0),
  rights_json TEXT NOT NULL CHECK (json_valid(rights_json)),
  limits_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(limits_json)),
  archived INTEGER NOT NULL DEFAULT 0,
  updated_ms INTEGER NOT NULL
) STRICT;
ALTER TABLE users ADD COLUMN custom_role_id TEXT REFERENCES custom_roles(id);
ALTER TABLE users ADD COLUMN phone TEXT NOT NULL DEFAULT '';
-- all records, those of one branch, or only the person's own
ALTER TABLE users ADD COLUMN scope TEXT NOT NULL DEFAULT 'all' CHECK (scope IN ('all','branch','own'));
ALTER TABLE users ADD COLUMN branch_id TEXT REFERENCES branches(id);
-- Set when somebody leaves. The name stays on old bills.
ALTER TABLE users ADD COLUMN ended_ms INTEGER;
ALTER TABLE users ADD COLUMN updated_ms INTEGER NOT NULL DEFAULT 0;
-- The person who signed in on the device.
ALTER TABLE devices ADD COLUMN user_id TEXT REFERENCES users(id);
ALTER TABLE devices ADD COLUMN removed_ms INTEGER;

CREATE TABLE attendance (
  -- The same person and day give the same id on every device.
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  user_id TEXT NOT NULL REFERENCES users(id),
  day TEXT NOT NULL,
  state TEXT NOT NULL CHECK (state IN ('present','half','leave','absent')),
  note TEXT NOT NULL DEFAULT '',
  marked_by TEXT NOT NULL REFERENCES users(id),
  updated_ms INTEGER NOT NULL
) STRICT;
CREATE INDEX attendance_by_day ON attendance (org_id, day);
CREATE TABLE tasks (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  title TEXT NOT NULL CHECK (length(trim(title)) > 0),
  details TEXT NOT NULL DEFAULT '',
  for_user TEXT REFERENCES users(id),
  due_on TEXT,
  made_by TEXT NOT NULL REFERENCES users(id),
  done_ms INTEGER,
  done_by TEXT REFERENCES users(id),
  archived INTEGER NOT NULL DEFAULT 0,
  updated_ms INTEGER NOT NULL
) STRICT;
CREATE INDEX tasks_open ON tasks (org_id, archived, done_ms, due_on);
-- What a person, or the whole shop, wants to sell in a month (yyyy-mm).
CREATE TABLE targets (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  user_id TEXT REFERENCES users(id),
  month TEXT NOT NULL CHECK (length(month) = 7),
  amount_paise INTEGER NOT NULL CHECK (amount_paise >= 0),
  updated_ms INTEGER NOT NULL
) STRICT;

-- A question to somebody with more rights. It is good for one action, up to the amount.
CREATE TABLE approvals (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  needs_json TEXT NOT NULL CHECK (json_valid(needs_json)),
  -- The record that the action makes or changes.
  entity_id TEXT NOT NULL,
  title TEXT NOT NULL,
  reason TEXT NOT NULL DEFAULT '',
  asked_by TEXT NOT NULL REFERENCES users(id),
  device_id TEXT NOT NULL REFERENCES devices(id),
  created_ms INTEGER NOT NULL,
  answer TEXT CHECK (answer IN ('approved','refused')),
  answered_by TEXT REFERENCES users(id),
  answered_ms INTEGER,
  note TEXT NOT NULL DEFAULT '',
  used_ms INTEGER,
  CHECK ((answer IS NULL) = (answered_by IS NULL)),
  CHECK (answered_by IS NULL OR answered_by <> asked_by)
) STRICT;
CREATE INDEX approvals_by_entity ON approvals (entity_id);
CREATE INDEX approvals_open ON approvals (org_id, created_ms) WHERE answer IS NULL;

-- Things that only a person can sort out after devices met again: two values for one field,
-- the last piece sold twice, a bill paid twice. Written by the server.
CREATE TABLE attention (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES organizations(id),
  kind TEXT NOT NULL,
  -- Table and key of the record it is about.
  entity TEXT NOT NULL,
  entity_id TEXT NOT NULL,
  field TEXT NOT NULL DEFAULT '',
  kept_json TEXT NOT NULL DEFAULT 'null' CHECK (json_valid(kept_json)),
  other_json TEXT NOT NULL DEFAULT 'null' CHECK (json_valid(other_json)),
  event_id TEXT NOT NULL DEFAULT '',
  device_id TEXT NOT NULL DEFAULT '',
  user_id TEXT NOT NULL DEFAULT '',
  created_ms INTEGER NOT NULL,
  resolved_ms INTEGER,
  resolved_by TEXT NOT NULL DEFAULT '',
  chosen TEXT NOT NULL DEFAULT ''
) STRICT;
CREATE INDEX attention_open ON attention (org_id, created_ms) WHERE resolved_ms IS NULL;

-- ---------------------------------------------------------------- several devices
-- Every device counts its own journal vouchers: B2-7. Empty on vouchers from before.
ALTER TABLE journal_vouchers ADD COLUMN series TEXT NOT NULL DEFAULT '';
ALTER TABLE drafts ADD COLUMN user_id TEXT REFERENCES users(id);
CREATE INDEX audit_by_time ON audit_logs (org_id, created_ms, id);
-- Two devices without internet can enter the same phone number or barcode. Both records are kept
-- and shown to the user, so the database must be able to hold them. The app still refuses it
-- on one device.
DROP INDEX parties_phone;
CREATE INDEX parties_phone ON parties (org_id, phone) WHERE phone <> '' AND archived = 0;
DROP INDEX products_barcode;
CREATE INDEX products_barcode ON products (org_id, barcode) WHERE barcode <> '' AND archived = 0;
DROP INDEX products_sku;
CREATE INDEX products_sku ON products (org_id, sku) WHERE sku <> '' AND archived = 0;
DROP INDEX coupons_code;
CREATE INDEX coupons_code ON coupons (org_id, code) WHERE archived = 0;

-- ---------------------------------------------------------------- sync, only on this device
-- The outbox of R1 to R3 only pointed to audit rows. Joining a server sends a full copy first,
-- so nothing of it is needed.
DROP TABLE sync_outbox;
CREATE TABLE sync_outbox (
  seq INTEGER PRIMARY KEY AUTOINCREMENT,
  event_id TEXT NOT NULL UNIQUE,
  body_json TEXT NOT NULL CHECK (json_valid(body_json)),
  state TEXT NOT NULL DEFAULT 'waiting' CHECK (state IN ('waiting','sent','refused','undone')),
  server_seq INTEGER,
  reason TEXT NOT NULL DEFAULT '',
  detail TEXT NOT NULL DEFAULT ''
) STRICT;
CREATE INDEX outbox_open ON sync_outbox (state, seq) WHERE state IN ('waiting','refused');
-- Events of other devices that could not be applied. They do not stop the rest.
CREATE TABLE sync_inbox (
  server_seq INTEGER PRIMARY KEY,
  body_json TEXT NOT NULL CHECK (json_valid(body_json)),
  problem TEXT NOT NULL
) STRICT;
-- Value on the server of a column that has an unsent change here.
CREATE TABLE sync_shadow (
  tbl TEXT NOT NULL,
  row_key TEXT NOT NULL,
  col TEXT NOT NULL,
  value_json TEXT NOT NULL CHECK (json_valid(value_json)),
  PRIMARY KEY (tbl, row_key, col)
) STRICT, WITHOUT ROWID;
-- Address of the server, tokens, how far this device has read.
CREATE TABLE sync_state (key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT, WITHOUT ROWID;
