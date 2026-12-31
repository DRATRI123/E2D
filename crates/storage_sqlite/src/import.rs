//! Import of products and customers from a table, with a preview and undo.
use crate::db::{Action, Change, rows_json};
use crate::journal::Source;
use crate::setup::clean;
use crate::stock::Movement;
use crate::{Error, PartyInput, ProductInput, Result, Store};
use bos_compliance_in::STATES;
use bos_documents::Side;
use bos_domain::{Price, Qty, parse_scaled};
use bos_ledger::{Account, stock_change};
use bos_reports::read::Table;
use rusqlite::params;
use serde_json::json;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportKind {
    Products,
    Parties,
    /// Lines of bills. They go through `bulk_bills`, not through `import`.
    Bills,
}

/// Field and the column titles by which it is recognised, without spaces and signs.
type Field = (&'static str, &'static [&'static str]);

const PRODUCT_FIELDS: [Field; 10] = [
    (
        "name",
        &[
            "name",
            "item",
            "itemname",
            "product",
            "productname",
            "particulars",
            "description",
            "नाम",
            "वस्तु",
        ],
    ),
    (
        "name-alt",
        &[
            "namealt",
            "secondname",
            "hindiname",
            "localname",
            "namehindi",
            "दूसरानाम",
        ],
    ),
    (
        "price",
        &[
            "price",
            "saleprice",
            "sellingprice",
            "salesprice",
            "rate",
            "salerate",
            "amount",
            "दाम",
            "मूल्य",
        ],
    ),
    ("mrp", &["mrp", "maximumretailprice", "एमआरपी"]),
    (
        "purchase-price",
        &[
            "purchaseprice",
            "purchaserate",
            "cost",
            "costprice",
            "buyingprice",
            "खरीदमूल्य",
        ],
    ),
    (
        "tax",
        &[
            "tax",
            "gst",
            "gstrate",
            "taxrate",
            "taxcategory",
            "gst%",
            "tax%",
            "जीएसटी",
        ],
    ),
    ("hsn", &["hsn", "hsncode", "hsnsac", "sac", "hsn/sac"]),
    ("unit", &["unit", "uom", "units", "इकाई"]),
    ("barcode", &["barcode", "ean", "code", "itemcode", "sku"]),
    (
        "stock",
        &[
            "stock",
            "quantity",
            "qty",
            "openingstock",
            "currentstock",
            "openingquantity",
            "closingstock",
            "मात्रा",
        ],
    ),
];

const PARTY_FIELDS: [Field; 7] = [
    (
        "name",
        &[
            "name",
            "customer",
            "customername",
            "party",
            "partyname",
            "नाम",
            "ग्राहक",
        ],
    ),
    (
        "name-alt",
        &[
            "namealt",
            "secondname",
            "hindiname",
            "localname",
            "namehindi",
            "दूसरानाम",
        ],
    ),
    (
        "phone",
        &[
            "phone",
            "mobile",
            "phoneno",
            "mobileno",
            "phonenumber",
            "mobilenumber",
            "contact",
            "फ़ोन",
            "मोबाइल",
        ],
    ),
    (
        "gstin",
        &["gstin", "gstno", "gst", "gstnumber", "जीएसटीआईएन"],
    ),
    ("state", &["state", "statecode", "placeofsupply", "राज्य"]),
    ("address", &["address", "billingaddress", "city", "पता"]),
    (
        "balance",
        &[
            "balance",
            "openingbalance",
            "due",
            "amountdue",
            "receivable",
            "outstanding",
            "बाकी",
        ],
    ),
];

const BILL_FIELDS: [Field; 8] = [
    (
        "bill-number",
        &[
            "bill",
            "billno",
            "billnumber",
            "invoice",
            "invoiceno",
            "invoicenumber",
            "no",
            "srno",
            "बिल",
            "बिलनंबर",
        ],
    ),
    (
        "customer",
        &[
            "customer",
            "customername",
            "party",
            "partyname",
            "phone",
            "mobile",
            "gstin",
            "name",
            "ग्राहक",
        ],
    ),
    (
        "item",
        &[
            "item",
            "itemname",
            "product",
            "productname",
            "barcode",
            "particulars",
            "description",
            "वस्तु",
        ],
    ),
    ("quantity", &["quantity", "qty", "मात्रा"]),
    ("unit", &["unit", "uom", "इकाई"]),
    (
        "price",
        &["price", "rate", "saleprice", "sellingprice", "दाम", "मूल्य"],
    ),
    (
        "discount",
        &["discount", "discount%", "disc", "disc%", "छूट"],
    ),
    (
        "method",
        &[
            "paidby",
            "payment",
            "paymentmode",
            "method",
            "mode",
            "भुगतान",
        ],
    ),
];

/// Choices for the whole file.
#[derive(Debug, Clone, Default)]
pub struct ImportOptions {
    /// Column of the file for each field, in the order of `import_fields`.
    pub columns: Vec<Option<usize>>,
    /// Tax category of products without one in the file.
    pub tax_category: String,
    pub price_includes_tax: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowError {
    /// Position in the table, from 0.
    pub row: usize,
    pub code: &'static str,
    pub detail: String,
}

#[derive(Debug, Clone, Default)]
pub struct ImportResult {
    pub added: usize,
    pub errors: Vec<RowError>,
}

#[derive(Debug, Clone)]
pub struct ImportRun {
    pub id: String,
    pub kind: ImportKind,
    pub file_name: String,
    pub created_ms: i64,
    pub rows: i64,
    pub undone: bool,
}

pub fn import_fields(kind: ImportKind) -> Vec<&'static str> {
    fields(kind).iter().map(|f| f.0).collect()
}

pub(crate) fn fields(kind: ImportKind) -> &'static [Field] {
    match kind {
        ImportKind::Products => &PRODUCT_FIELDS,
        ImportKind::Parties => &PARTY_FIELDS,
        ImportKind::Bills => &BILL_FIELDS,
    }
}

/// Finds the column of each field by its title.
pub fn guess_columns(kind: ImportKind, headers: &[String]) -> Vec<Option<usize>> {
    let plain = |s: &str| -> String {
        s.to_lowercase()
            .chars()
            .filter(|c| !c.is_whitespace() && !"_-.():*₹".contains(*c))
            .collect()
    };
    let titles: Vec<String> = headers.iter().map(|h| plain(h)).collect();
    let mut used = vec![];
    let find = |(_, names): &Field| {
        let at = names.iter().find_map(|n| {
            titles
                .iter()
                .position(|t| t == n)
                .filter(|i| !used.contains(i))
        });
        used.extend(at);
        at
    };
    fields(kind).iter().map(find).collect()
}

/// A mistake in the file, which only affects its row.
pub(crate) fn row_error(row: usize, e: Error) -> Result<RowError> {
    let (code, detail) = e.code();
    match e {
        Error::Db(_) | Error::Io(_) | Error::Json(_) | Error::Unbalanced(_) | Error::Busy => Err(e),
        _ => Ok(RowError { row, code, detail }),
    }
}

pub(crate) fn number(text: &str, decimals: u32, field: &'static str) -> Result<i64> {
    let t = text
        .trim_start_matches(['₹', ' '])
        .trim_start_matches("Rs.")
        .trim();
    if t.is_empty() {
        Ok(0)
    } else {
        parse_scaled(t, decimals).map_err(|_| Error::Invalid(field))
    }
}

impl Store {
    /// Imports the good rows and reports the others. With `file_name` None it is only a
    /// preview: the same work is done and then taken back.
    pub fn import(
        &mut self,
        kind: ImportKind,
        table: &Table,
        o: &ImportOptions,
        file_name: Option<&str>,
    ) -> Result<ImportResult> {
        if o.columns.len() != fields(kind).len() || o.columns[0].is_none() {
            return Err(Error::Required("name"));
        }
        if kind == ImportKind::Bills {
            return Err(Error::Invalid("import"));
        }
        let registration = self.registration_type()?;
        let mut result = ImportResult::default();
        let done = self.action(|a| {
            let run = a.id();
            a.tx.execute(
                "INSERT INTO import_runs (id,org_id,entity,file_name,created_ms) VALUES (?1,?2,?3,?4,?5)",
                params![run, a.ctx.org, entity(kind), file_name.unwrap_or_default(), a.now],
            )?;
            for (n, row) in table.rows.iter().enumerate() {
                let get = |i: usize| o.columns[i].and_then(|c| row.get(c)).map_or("", |s| s.trim());
                a.tx.execute_batch("SAVEPOINT row")?;
                let one = match kind {
                    ImportKind::Products => a.import_product(&get, o),
                    ImportKind::Parties | ImportKind::Bills => a.import_party(&get, &registration),
                };
                match one {
                    Ok(id) => {
                        a.tx.prepare_cached("INSERT INTO import_rows VALUES (?1,?2,?3)")?
                            .execute(params![run, n as i64, id])?;
                        result.added += 1;
                    }
                    Err(e) => {
                        a.tx.execute_batch("ROLLBACK TO row")?;
                        result.errors.push(row_error(n, e)?);
                    }
                }
                a.tx.execute_batch("RELEASE row")?;
            }
            // Leaving with an error rolls everything back.
            if file_name.is_none() || result.added == 0 { Err(Error::Invalid("preview")) } else { Ok(()) }
        });
        match done {
            Ok(()) | Err(Error::Invalid("preview")) => Ok(result),
            Err(e) => Err(e),
        }
    }

    pub fn imports(&self) -> Result<Vec<ImportRun>> {
        let c = self.context()?;
        let mut st = self.conn.prepare(
            "SELECT r.id,r.entity,r.file_name,r.created_ms,(SELECT count(*) FROM import_rows x WHERE x.run_id=r.id),
                    r.undone_ms IS NOT NULL
             FROM import_runs r WHERE r.org_id=?1 ORDER BY r.id DESC LIMIT 20",
        )?;
        let rows = st.query_map([&c.org], |r| {
            Ok(ImportRun {
                id: r.get(0)?,
                kind: if r.get::<_, String>(1)? == "product" {
                    ImportKind::Products
                } else {
                    ImportKind::Parties
                },
                file_name: r.get(2)?,
                created_ms: r.get(3)?,
                rows: r.get(4)?,
                undone: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Takes back an import. Records that were used since then stay; their number is returned.
    pub fn undo_import(&mut self, run: &str) -> Result<usize> {
        self.action(|a| {
            let n = a.tx.execute(
                "UPDATE import_runs SET undone_ms=?2 WHERE id=?1 AND undone_ms IS NULL",
                params![run, a.now],
            )?;
            if n == 0 {
                return Err(Error::NotFound("import"));
            }
            let entity: String =
                a.tx.query_row("SELECT entity FROM import_runs WHERE id=?1", [run], |r| {
                    r.get(0)
                })?;
            let mut st =
                a.tx.prepare("SELECT entity_id FROM import_rows WHERE run_id=?1")?;
            let ids = st
                .query_map([run], |r| r.get(0))?
                .collect::<rusqlite::Result<Vec<String>>>()?;
            let mut kept = 0;
            for id in &ids {
                let removed = if entity == "product" {
                    a.remove_product(id)?
                } else {
                    a.remove_party(id)?
                };
                kept += usize::from(!removed);
            }
            Ok(kept)
        })
    }
}

fn entity(kind: ImportKind) -> &'static str {
    match kind {
        ImportKind::Products => "product",
        ImportKind::Parties => "party",
        ImportKind::Bills => "bill",
    }
}

impl Action<'_> {
    fn import_product<'t>(
        &self,
        get: &impl Fn(usize) -> &'t str,
        o: &ImportOptions,
    ) -> Result<String> {
        let name = clean(get(0));
        let mrp = number(get(3), 2, "mrp")?;
        let same: i64 = self
            .tx
            .prepare_cached(
                "SELECT count(*) FROM products WHERE org_id=?1 AND archived=0 AND name=?2 COLLATE NOCASE
                 AND coalesce(mrp_paise,0)=?3",
            )?
            .query_row(params![self.ctx.org, name, mrp], |r| r.get(0))?;
        if same > 0 {
            return Err(Error::AlreadyExists(name));
        }
        let id = self.id();
        let unit = clean(get(7));
        self.put_product(&ProductInput {
            id: id.clone(),
            name,
            name_alt: get(1).into(),
            barcode: get(8).into(),
            hsn: get(6).replace([' ', '.'], ""),
            unit: if unit.is_empty() { "pcs".into() } else { unit },
            tax_category: self.tax_category(get(5), &o.tax_category)?,
            track_stock: true,
            selling_price_e4: number(get(2), 4, "price")?,
            price_includes_tax: o.price_includes_tax,
            purchase_price_e4: number(get(4), 4, "purchase_price")?,
            mrp_paise: (mrp > 0).then_some(mrp),
            opening_qty_e3: number(get(9), 3, "quantity")?,
            ..Default::default()
        })?;
        Ok(id)
    }

    /// Accepts a code (GST5), its name, or a rate: 5, 5% or 0.05, as Excel stores 5%.
    fn tax_category(&self, text: &str, default: &str) -> Result<String> {
        let t = text.trim();
        if t.is_empty() {
            return Ok(default.into());
        }
        let digits = t
            .to_lowercase()
            .replace("gst", "")
            .replace([' ', '%', '@'], "");
        let rate = parse_scaled(&digits, 4).unwrap_or(-1);
        let day = self.today.to_string();
        let mut st = self.tx.prepare_cached(
            "SELECT c.code,c.code=?1 COLLATE NOCASE OR c.name_en=?1 COLLATE NOCASE OR c.name_hi=?1,r.rate_bp
             FROM tax_categories c JOIN tax_rules r ON r.category_code=c.code
             WHERE r.effective_from<=?2 AND (r.effective_to IS NULL OR r.effective_to>=?2) ORDER BY c.sort",
        )?;
        let known = st
            .query_map([t, &day], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, bool>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        // A rate of 5 is 500 basis points and 50,000 with four places.
        let by_rate = |bp: i64| known.iter().find(|k| k.2 == bp);
        known
            .iter()
            .find(|k| k.1)
            .or_else(|| {
                (rate >= 0 && rate % 100 == 0)
                    .then(|| by_rate(rate / 100))
                    .flatten()
            })
            .or_else(|| (0..10_000).contains(&rate).then(|| by_rate(rate)).flatten())
            .map(|k| k.0.clone())
            .ok_or(Error::Invalid("tax"))
    }

    fn import_party<'t>(
        &self,
        get: &impl Fn(usize) -> &'t str,
        registration: &str,
    ) -> Result<String> {
        let name = clean(get(0));
        let phone = get(2);
        let same: i64 = self
            .tx
            .prepare_cached("SELECT count(*) FROM parties WHERE org_id=?1 AND archived=0 AND name=?2 COLLATE NOCASE")?
            .query_row(params![self.ctx.org, name], |r| r.get(0))?;
        // Two people can have the same name; the phone number tells them apart.
        if same > 0 && phone.is_empty() {
            return Err(Error::AlreadyExists(name));
        }
        let id = self.id();
        self.put_party(&PartyInput {
            id: id.clone(),
            name,
            name_alt: get(1).into(),
            phone: phone.into(),
            gstin: get(3).into(),
            state_code: state_code(get(4))?,
            address: get(5).into(),
            ..Default::default()
        })?;
        let text = get(6);
        let (minus, text) = match text.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, text),
        };
        let balance = number(text, 2, "balance")?;
        if balance != 0 {
            self.set_opening(
                Side::Customer,
                &self.id(),
                &id,
                registration,
                if minus { -balance } else { balance },
            )?;
        }
        Ok(id)
    }

    /// False when the product was used and has to stay.
    fn remove_product(&self, id: &str) -> Result<bool> {
        let (used, qty): (bool, i64) = self.tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM document_items WHERE product_id=?1)
                 OR EXISTS (SELECT 1 FROM inventory_movements WHERE product_id=?1 AND kind<>'opening'),
                 (SELECT coalesce(sum(qty_e3),0) FROM stock_balances WHERE product_id=?1)",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if used {
            return Ok(false);
        }
        if qty > 0 {
            let m = Movement {
                kind: "adjustment",
                product: id,
                reason: "import undone",
                ..Default::default()
            };
            let cost = self.issue(m, Qty(qty), Price(0), false, "", &[])?;
            let source = Source {
                kind: "stock",
                id,
                party: None,
                reverses: None,
            };
            self.post(&stock_change(Account::OpeningEquity, -cost, 0)?, source)?;
        }
        self.archive("products", "product.archived", id)?;
        Ok(true)
    }

    fn remove_party(&self, id: &str) -> Result<bool> {
        let used: bool = self.tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM payments WHERE party_id=?1) OR EXISTS (SELECT 1 FROM documents
               WHERE party_id=?1 AND doc_type NOT IN ('opening_due','opening_advance'))",
            [id],
            |r| r.get(0),
        )?;
        if used {
            return Ok(false);
        }
        self.set_opening(Side::Customer, "", id, "", 0)?;
        self.archive("parties", "party.archived", id)?;
        Ok(true)
    }

    pub(crate) fn archive(&self, table: &str, event: &str, id: &str) -> Result<()> {
        let n = self.tx.execute(
            &format!("UPDATE {table} SET archived=1, updated_ms=?3 WHERE id=?1 AND org_id=?2"),
            params![id, self.ctx.org, self.now],
        )?;
        if n == 0 {
            return Err(Error::NotFound("record"));
        }
        let after = json!({ table: rows_json(&self.tx, table, "id", id)? });
        self.record(
            event,
            id,
            Change {
                after,
                ..Default::default()
            },
        )
    }
}

/// Code (24, 24-Gujarat) or name of a state.
fn state_code(text: &str) -> Result<Option<String>> {
    let t = text.trim();
    if t.is_empty() {
        return Ok(None);
    }
    let digits: String = t.chars().take_while(char::is_ascii_digit).collect();
    STATES
        .iter()
        .find(|s| s.0 == format!("{digits:0>2}") || s.1.eq_ignore_ascii_case(t) || s.2 == t)
        .map(|s| Some(s.0.clone()))
        .ok_or(Error::Invalid("state"))
}
