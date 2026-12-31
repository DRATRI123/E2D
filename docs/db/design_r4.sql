-- DESIGN, NOT A MIGRATION. Tables planned for R4 on top of the released migrations.
-- A test applies this file to a real database, so the design is known to fit.
-- R4 turns it into a numbered migration and may still improve it.
-- Same units as before: *_paise, *_e4 price, *_e3 quantity, *_bp rate, *_ms UTC time.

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
