use crate::{Error, Result, capture, setup::load_context};
use bos_domain::{Date, new_id};
use bos_sync::access::Access;
use rusqlite::{Connection, Transaction, TransactionBehavior, params, types::ValueRef};
use serde_json::{Map, Value, json};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Once;

/// Clock and randomness come from outside, so tests can control them.
pub trait Env: Send {
    fn now_ms(&self) -> i64;
    fn random(&self) -> [u8; 16];
}

const MIGRATIONS: [(&str, &str); 4] = [
    (
        "0001_core",
        include_str!("../../../migrations/sqlite/0001_core.sql"),
    ),
    (
        "0002_daily_billing",
        include_str!("../../../migrations/sqlite/0002_daily_billing.sql"),
    ),
    (
        "0003_purchases_books",
        include_str!("../../../migrations/sqlite/0003_purchases_books.sql"),
    ),
    (
        "0004_team_sync",
        include_str!("../../../migrations/sqlite/0004_team_sync.sql"),
    ),
];

/// Who and where: stamped on every record.
#[derive(Debug, Clone)]
pub(crate) struct Context {
    pub org: String,
    pub branch: String,
    pub registration: String,
    pub warehouse: String,
    pub device: String,
    pub series: String,
    pub user: String,
    pub tz_offset_min: i32,
    /// What the signed-in person may do. Without a server everything.
    pub access: Access,
    /// The business is on a server, so every change is recorded for it.
    pub linked: bool,
}

pub struct Store {
    pub(crate) path: PathBuf,
    pub(crate) key: [u8; 32],
    pub(crate) conn: Connection,
    pub(crate) env: Box<dyn Env>,
    pub(crate) ctx: Option<Context>,
}

impl Store {
    /// Opens or creates the encrypted database. `key` is 32 random bytes kept by the phone's keystore.
    pub fn open(path: &Path, key: &[u8; 32], env: Box<dyn Env>) -> Result<Self> {
        let mut conn = open_file(path, key)?;
        // FULL: a saved bill survives a dead battery. The cache is 16 MB, so pages are decrypted less often.
        conn.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON; PRAGMA cache_size=-16000;",
        )?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.set_prepared_statement_cache_capacity(64);
        migrate(&mut conn, path, env.now_ms())?;
        let mut store = Self {
            path: path.into(),
            key: *key,
            conn,
            env,
            ctx: None,
        };
        store.load_tax_data()?;
        capture::prepare(&store.conn)?;
        store.ctx = load_context(&store.conn)?;
        store.update_chart()?;
        Ok(store)
    }

    pub(crate) fn context(&self) -> Result<Context> {
        self.ctx.clone().ok_or(Error::NoBusiness)
    }

    /// A new id for a record that the UI is about to create. Sending the same id twice
    /// creates the record only once.
    pub fn new_id(&self) -> String {
        make_id(self.env.as_ref())
    }

    /// Today in the timezone of the business.
    pub fn today(&self) -> Date {
        let offset = self.ctx.as_ref().map_or(330, |c| c.tz_offset_min);
        Date::from_utc_ms(self.env.now_ms(), offset)
    }

    /// Runs one business action in one transaction.
    pub(crate) fn action<T>(&mut self, run: impl FnOnce(&Action) -> Result<T>) -> Result<T> {
        self.act(run)
    }

    /// The same for functions that only read otherwise, such as opening a prescription, which is logged.
    pub(crate) fn act<T>(&self, run: impl FnOnce(&Action) -> Result<T>) -> Result<T> {
        let action = self.begin(self.context()?)?;
        let out = run(&action)?;
        action.commit()?;
        Ok(out)
    }

    pub(crate) fn begin(&self, ctx: Context) -> Result<Action<'_>> {
        Ok(Action {
            tx: Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)?,
            env: self.env.as_ref(),
            ctx,
            now: self.env.now_ms(),
            today: self.today(),
            said: RefCell::new(None),
            extra: RefCell::default(),
        })
    }
}

/// Starts SQLite and its encryption in one thread before any file is opened.
/// SQLite says "ready" to a second thread while the encryption is still starting, and that
/// thread then cannot set its key. All others wait here until the first one is through.
fn start_library() {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        // A failure here is not lost: opening the real file reports it.
        let _ = Connection::open_in_memory();
    });
}

/// Opens an encrypted file and proves that the key fits.
pub(crate) fn open_file(path: &Path, key: &[u8; 32]) -> Result<Connection> {
    start_library();
    let conn = Connection::open(path)?;
    conn.pragma_update(None, "key", format!("x'{}'", hex(key)))?;
    conn.query_row("SELECT count(*) FROM sqlite_master", [], |r| {
        r.get::<_, i64>(0)
    })
    .map_err(|_| Error::CannotOpen)?;
    Ok(conn)
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn make_id(env: &dyn Env) -> String {
    new_id(env.now_ms(), env.random()[..10].try_into().unwrap())
}

/// An open transaction with everything needed to write records.
pub(crate) struct Action<'a> {
    pub tx: Transaction<'a>,
    pub env: &'a dyn Env,
    pub ctx: Context,
    pub now: i64,
    pub today: Date,
    /// Name, record and reason of the last entry in the change log: the action as a whole.
    pub said: RefCell<Option<(String, String, String)>>,
    /// Rights that the changed rows alone do not show.
    pub extra: RefCell<Vec<bos_sync::access::Need>>,
}

impl Action<'_> {
    pub fn id(&self) -> String {
        make_id(self.env)
    }

    /// Commits, after checking the rights and recording the changed rows for the server.
    pub fn commit(self) -> Result<()> {
        if self.ctx.linked {
            self.queue_changes()?;
        }
        Ok(self.tx.commit()?)
    }

    /// Writes the change log entry. A new bill or payment is its own record and never changes,
    /// so `after` may stay empty for it.
    pub fn record(&self, kind: &str, id: &str, change: Change) -> Result<()> {
        // Two records without an id would be one record.
        if id.is_empty() {
            return Err(Error::Invalid("id"));
        }
        let entity = kind.split('.').next().unwrap_or(kind);
        self.tx
            .prepare_cached("INSERT INTO audit_logs VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)")?
            .execute(params![
                self.id(),
                self.ctx.org,
                self.ctx.user,
                self.ctx.device,
                kind,
                entity,
                id,
                change.before.map(|b| b.to_string()),
                (!change.after.is_null()).then(|| change.after.to_string()),
                change.reason,
                self.now
            ])?;
        *self.said.borrow_mut() = Some((kind.into(), id.into(), change.reason.into()));
        Ok(())
    }
}

#[derive(Default)]
pub(crate) struct Change<'a> {
    pub before: Option<Value>,
    pub after: Value,
    pub reason: &'a str,
}

/// All matching rows of a table as JSON, for the change log.
pub(crate) fn rows_json(conn: &Connection, table: &str, column: &str, id: &str) -> Result<Value> {
    let mut st = conn.prepare_cached(&format!("SELECT * FROM {table} WHERE {column} = ?1"))?;
    let names: Vec<String> = st.column_names().map(String::from).collect();
    let mut rows = st.query([id])?;
    let mut out = vec![];
    while let Some(row) = rows.next()? {
        let mut o = Map::new();
        for (i, name) in names.iter().enumerate() {
            // Search columns are derived, so they are not part of the record.
            if name.starts_with("search_") {
                continue;
            }
            let v = match row.get_ref(i)? {
                ValueRef::Null => Value::Null,
                ValueRef::Integer(n) => json!(n),
                ValueRef::Text(t) => json!(String::from_utf8_lossy(t)),
                ValueRef::Real(_) | ValueRef::Blob(_) => return Err(Error::Invalid("column type")),
            };
            o.insert(name.clone(), v);
        }
        out.push(Value::Object(o));
    }
    Ok(Value::Array(out))
}

fn migrate(conn: &mut Connection, path: &Path, now: i64) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations
         (version INTEGER PRIMARY KEY, name TEXT NOT NULL, applied_ms INTEGER NOT NULL) STRICT;",
    )?;
    let done: usize = conn.query_row("SELECT count(*) FROM schema_migrations", [], |r| {
        r.get::<_, i64>(0)
    })? as usize;
    if done > MIGRATIONS.len() {
        return Err(Error::NewerData);
    }
    if done == MIGRATIONS.len() {
        return Ok(());
    }
    if done > 0 {
        backup_file(conn, path, done)?;
    }
    for (i, (name, sql)) in MIGRATIONS.iter().enumerate().skip(done) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.execute(
            "INSERT INTO schema_migrations VALUES (?1,?2,?3)",
            params![i as i64 + 1, name, now],
        )?;
        tx.commit()?;
    }
    Ok(())
}

/// Encrypted copy beside the database, made before its structure changes.
fn backup_file(conn: &Connection, path: &Path, version: usize) -> Result<PathBuf> {
    conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
    let copy = path.with_extension(format!("before-v{}.bak", version + 1));
    std::fs::copy(path, &copy)?;
    Ok(copy)
}
