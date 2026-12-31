//! The server's store. Every business has its own numbered line of changes; a change is applied
//! once, completely or not at all. Row-level security keeps the businesses apart.
mod accounts;
mod apply;
mod checks;
mod error;
mod feed;
mod files;
mod first;
mod rights;
mod rows;
mod schema;
mod value;

pub use accounts::{Invite, NewBusiness, Who};
pub use error::{Error, Result};
pub use feed::HeldRow;
pub use files::BackupRow;

use bos_sync::Row;
use deadpool_postgres::{
    Hook, HookError, Manager, ManagerConfig, Object, Pool, RecyclingMethod, Transaction,
};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio_postgres::NoTls;

pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

#[derive(Clone)]
pub struct Pg {
    pool: Pool,
    /// Columns of every business table.
    columns: Arc<HashMap<String, Vec<String>>>,
    defaults: Arc<HashMap<String, Row>>,
    clock: Clock,
}

impl Pg {
    /// Connects and brings the database up to date.
    pub async fn open(url: &str) -> Result<Self> {
        let clock = || {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as i64)
        };
        Self::open_at(url, Arc::new(clock)).await
    }

    pub async fn open_at(url: &str, clock: Clock) -> Result<Self> {
        let config: tokio_postgres::Config = url.parse()?;
        let shape = schema::migrate(&config).await?;
        let recycling_method = RecyclingMethod::Fast;
        let manager = Manager::from_config(config, NoTls, ManagerConfig { recycling_method });
        // From here on the server works as a role that owns nothing, so the database itself keeps
        // the businesses apart.
        let role = Hook::async_fn(|client: &mut deadpool_postgres::ClientWrapper, _| {
            Box::pin(async move {
                client
                    .batch_execute("SET ROLE bos_app")
                    .await
                    .map_err(HookError::Backend)
            })
        });
        let pool = Pool::builder(manager)
            .max_size(16)
            .post_create(role)
            .build()
            .expect("the pool has no timeouts that need a runtime");
        Ok(Self {
            pool,
            columns: Arc::new(shape.columns),
            defaults: Arc::new(shape.defaults),
            clock,
        })
    }

    pub fn now(&self) -> i64 {
        (self.clock)()
    }

    async fn client(&self) -> Result<Object> {
        Ok(self.pool.get().await?)
    }

    /// The server is alive and reaches its database.
    pub async fn ping(&self) -> Result<()> {
        self.client().await?.simple_query("SELECT 1").await?;
        Ok(())
    }

    /// Changes when the server was restored from a backup.
    pub async fn epoch(&self) -> Result<String> {
        Ok(self
            .client()
            .await?
            .query_one("SELECT epoch FROM srv.meta", &[])
            .await?
            .get(0))
    }

    /// Tells all devices to compare again, after the database was restored from a backup.
    pub async fn restored(&self) -> Result<()> {
        let sql = "UPDATE srv.meta SET epoch=gen_random_uuid()::text";
        self.client().await?.execute(sql, &[]).await?;
        Ok(())
    }
}

/// From now on this transaction sees only one business.
pub(crate) async fn enter(tx: &Transaction<'_>, org: &str) -> Result<()> {
    let st = tx
        .prepare_cached("SELECT set_config('app.org_id',$1,true)")
        .await?;
    tx.execute(&st, &[&org]).await?;
    Ok(())
}

pub(crate) fn hash(text: &str) -> String {
    Sha256::digest(text)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub(crate) fn random<const N: usize>() -> [u8; N] {
    let mut out = [0; N];
    getrandom::fill(&mut out).expect("the system has random numbers");
    out
}

/// Time-ordered id, the same kind as on the phone.
pub(crate) fn new_id(now_ms: i64) -> String {
    let mut b: [u8; 16] = random();
    b[..6].copy_from_slice(&now_ms.to_be_bytes()[2..]);
    b[6] = (b[6] & 0x0F) | 0x70;
    b[8] = (b[8] & 0x3F) | 0x80;
    let h: String = b.iter().map(|b| format!("{b:02x}")).collect();
    [&h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..]].join("-")
}
