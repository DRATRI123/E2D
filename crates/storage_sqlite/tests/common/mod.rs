#![allow(dead_code)]
#[allow(unused_imports)]
pub use bos_documents::Side;
use bos_storage_sqlite::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering::SeqCst};

pub const KEY: [u8; 32] = [7; 32];
/// 30 December 2026, 12:00 in India.
pub const NOON: i64 = 1_798_612_200_000;

#[derive(Clone)]
pub struct TestEnv {
    pub now: Arc<AtomicI64>,
    seed: Arc<AtomicU64>,
}

impl Env for TestEnv {
    fn now_ms(&self) -> i64 {
        // Every reading moves the clock a little, so ids stay in order.
        self.now.fetch_add(1, SeqCst)
    }
    fn random(&self) -> [u8; 16] {
        let mut out = [0; 16];
        for b in out.chunks_mut(8) {
            let mut z = self.seed.fetch_add(0x9E37_79B9_7F4A_7C15, SeqCst);
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            b.copy_from_slice(&(z ^ (z >> 31)).to_le_bytes());
        }
        out
    }
}

pub struct Shop {
    pub s: Store,
    pub env: TestEnv,
    pub path: PathBuf,
}

impl Drop for Shop {
    fn drop(&mut self) {
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

pub fn temp_db() -> PathBuf {
    static N: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "bos-{}-{}",
        std::process::id(),
        N.fetch_add(1, SeqCst)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("shop.db")
}

pub fn env(seed: u64) -> TestEnv {
    TestEnv {
        now: Arc::new(AtomicI64::new(NOON)),
        seed: Arc::new(AtomicU64::new(seed)),
    }
}

pub fn open(path: &Path, env: &TestEnv) -> Store {
    Store::open(path, &KEY, Box::new(env.clone())).unwrap()
}

pub fn business(registration: &str) -> BusinessInput {
    BusinessInput {
        name: "Asha Ayurved".into(),
        business_type: "pharmacy".into(),
        registration: registration.into(),
        state_code: Some("24".into()),
        ..Default::default()
    }
}

pub fn shop(registration: &str) -> Shop {
    let (path, env) = (temp_db(), env(1));
    let mut s = open(&path, &env);
    s.setup_business(&business(registration)).unwrap();
    Shop { s, env, path }
}

impl Shop {
    pub fn set_time(&self, ms: i64) {
        self.env.now.store(ms, SeqCst);
    }

    /// A tracked product at a price without tax.
    pub fn product(&mut self, name: &str, rupees: i64, cost: i64, stock: i64, tax: &str) -> String {
        let id = self.s.new_id();
        self.s
            .save_product(&ProductInput {
                id: id.clone(),
                name: name.into(),
                unit: "PCS".into(),
                tax_category: tax.into(),
                track_stock: true,
                selling_price_e4: rupees * 10_000,
                purchase_price_e4: cost * 10_000,
                opening_qty_e3: stock * 1000,
                hsn: "3004".into(),
                ..Default::default()
            })
            .unwrap();
        id
    }

    pub fn party(&mut self, name: &str, state: Option<&str>) -> String {
        let id = self.s.new_id();
        self.s
            .save_party(&PartyInput {
                id: id.clone(),
                name: name.into(),
                state_code: state.map(String::from),
                ..Default::default()
            })
            .unwrap();
        id
    }

    pub fn bill(&self, party: Option<&str>, items: &[(&str, i64, i64)]) -> BillInput {
        BillInput {
            id: self.s.new_id(),
            party_id: party.map(String::from),
            lines: items
                .iter()
                .map(|(p, qty, rupees)| BillLineInput {
                    product_id: p.to_string(),
                    qty_e3: qty * 1000,
                    free_qty_e3: 0,
                    unit_price_e4: rupees * 10_000,
                    price_includes_tax: false,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    /// A second connection that sees the raw tables.
    pub fn raw(&self) -> rusqlite::Connection {
        raw(&self.path)
    }

    pub fn stock(&self, product: &str) -> i64 {
        self.s.product(product).unwrap().stock_e3 / 1000
    }

    pub fn assert_sound(&self) {
        assert_eq!(self.s.check_data().unwrap(), []);
    }
}

pub fn raw(path: &Path) -> rusqlite::Connection {
    let c = rusqlite::Connection::open(path).unwrap();
    let hex: String = KEY.iter().map(|b| format!("{b:02x}")).collect();
    c.pragma_update(None, "key", format!("x'{hex}'")).unwrap();
    c
}

pub fn count(c: &rusqlite::Connection, table: &str) -> i64 {
    c.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

pub fn account(c: &rusqlite::Connection, code: &str) -> i64 {
    c.query_row(
        "SELECT coalesce(sum(debit_paise-credit_paise),0) FROM journal_lines l
         JOIN accounts a ON a.id=l.account_id WHERE a.code=?1",
        [code],
        |r| r.get(0),
    )
    .unwrap()
}

pub fn cash(s: &Store, rupees: i64) -> PaymentInput {
    PaymentInput {
        id: s.new_id(),
        method: "cash".into(),
        amount_paise: rupees * 100,
        ..Default::default()
    }
}

pub fn code<T: std::fmt::Debug>(r: Result<T>) -> &'static str {
    r.unwrap_err().code().0
}

pub fn day(s: &str) -> bos_domain::Date {
    s.parse().unwrap()
}

impl Shop {
    pub fn supplier(&mut self, name: &str, gstin: &str, state: Option<&str>) -> String {
        let id = self.s.new_id();
        self.s
            .save_party(&PartyInput {
                id: id.clone(),
                name: name.into(),
                gstin: gstin.into(),
                state_code: state.map(String::from),
                is_supplier: true,
                ..Default::default()
            })
            .unwrap();
        id
    }

    /// A bill of a supplier: product, quantity, price in rupees without tax.
    pub fn buy(&self, party: &str, number: &str, items: &[(&str, i64, i64)]) -> PurchaseInput {
        PurchaseInput {
            id: self.s.new_id(),
            party_id: party.into(),
            ref_number: number.into(),
            lines: items
                .iter()
                .map(|(p, qty, rupees)| PurchaseLine {
                    product_id: p.to_string(),
                    qty_e3: qty * 1000,
                    unit_price_e4: rupees * 10_000,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    /// Changes one product after it was made.
    pub fn change(&mut self, id: &str, f: impl FnOnce(&mut ProductInput)) -> Result<()> {
        let mut p = self.s.product_input(id).unwrap();
        f(&mut p);
        self.s.save_product(&p)
    }

    pub fn balance(&self, code: &str) -> i64 {
        account(&self.raw(), code)
    }
}
