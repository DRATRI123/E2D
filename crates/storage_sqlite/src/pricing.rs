//! What a customer pays: price lists, free goods and coupons.
use crate::db::{Action, Change, rows_json};
use crate::setup::{clean, put_setting};
use crate::stock::in_base;
use crate::{Error, Result, Store};
use bos_domain::{Date, Discount, MAX_PAISE, MAX_PRICE, MAX_QTY, Paise, RateBp, proportion};
use rusqlite::{Connection, OptionalExtension, params};

#[derive(Debug, Clone, Default)]
pub struct PriceList {
    pub id: String,
    pub name: String,
    /// Taken off the usual price of products without a price of their own in this list.
    pub percent_off_bp: i64,
    pub valid_from: Option<Date>,
    pub valid_to: Option<Date>,
    /// Used on this phone's branch for customers without a list of their own.
    pub usual: bool,
}

/// A price in the product's own unit, from this quantity on.
#[derive(Debug, Clone, Default)]
pub struct ListPrice {
    pub product_id: String,
    pub name: String,
    pub unit: String,
    pub min_qty_e3: i64,
    pub price_e4: i64,
}

/// Buy 10, get 1 free. Quantities in the product's own unit.
#[derive(Debug, Clone, Default)]
pub struct Scheme {
    pub id: String,
    pub product_id: String,
    pub product_name: String,
    pub unit: String,
    pub buy_qty_e3: i64,
    pub free_qty_e3: i64,
    pub valid_from: Option<Date>,
    pub valid_to: Option<Date>,
}

#[derive(Debug, Clone, Default)]
pub struct Coupon {
    pub id: String,
    pub code: String,
    /// One of the two: a part of the bill, or a fixed amount.
    pub percent_bp: Option<i64>,
    pub amount_paise: Option<Paise>,
    pub min_bill_paise: Paise,
    pub valid_from: Option<Date>,
    pub valid_to: Option<Date>,
    pub max_uses: Option<i64>,
    /// Read only: bills that used it and are not cancelled.
    pub uses: i64,
}

/// What the app suggests for one line of a bill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub unit_price_e4: i64,
    pub free_qty_e3: i64,
    /// Name of the price list behind the price, or empty.
    pub price_list: String,
}

/// Local setting with the price list of this branch.
const USUAL: &str = "price_list_id";
const VALID: &str = "(valid_from IS NULL OR valid_from<=?2) AND (valid_to IS NULL OR valid_to>=?2)";

fn day(d: Option<Date>) -> Option<String> {
    d.map(|d| d.to_string())
}

fn period_ok(from: Option<Date>, to: Option<Date>) -> Result<()> {
    if from.zip(to).is_some_and(|(a, b)| a > b) {
        return Err(Error::Invalid("period"));
    }
    Ok(())
}

pub(crate) fn date_opt(r: &rusqlite::Row, i: usize) -> rusqlite::Result<Option<Date>> {
    let text: Option<String> = r.get(i)?;
    text.map(|t| t.parse()).transpose().map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(i, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn usual_list(conn: &Connection) -> Result<Option<String>> {
    Ok(conn
        .prepare_cached("SELECT value FROM local_settings WHERE key=?1 AND value<>''")?
        .query_row([USUAL], |r| r.get(0))
        .optional()?)
}

impl Store {
    pub fn price_lists(&self) -> Result<Vec<PriceList>> {
        let c = self.context()?;
        let usual = usual_list(&self.conn)?;
        let mut st = self.conn.prepare_cached(
            "SELECT id,name,percent_off_bp,valid_from,valid_to FROM price_lists WHERE org_id=?1 AND archived=0
             ORDER BY name COLLATE NOCASE,id",
        )?;
        let rows = st.query_map([&c.org], |r| {
            let id: String = r.get(0)?;
            Ok(PriceList {
                usual: usual.as_ref() == Some(&id),
                id,
                name: r.get(1)?,
                percent_off_bp: r.get(2)?,
                valid_from: date_opt(r, 3)?,
                valid_to: date_opt(r, 4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn save_price_list(&mut self, l: &PriceList) -> Result<()> {
        let name = clean(&l.name);
        if name.is_empty() {
            return Err(Error::Required("name"));
        }
        if !(0..=10_000).contains(&l.percent_off_bp) {
            return Err(Error::Invalid("discount"));
        }
        period_ok(l.valid_from, l.valid_to)?;
        let usual = usual_list(&self.conn)?;
        self.action(|a| {
            a.changed("price_lists", "price_list.saved", &l.id, || {
                a.tx.execute(
                    "INSERT INTO price_lists (id,org_id,name,percent_off_bp,valid_from,valid_to,updated_ms)
                     VALUES (?1,?2,?3,?4,?5,?6,?7) ON CONFLICT (id) DO UPDATE SET name=excluded.name,
                       percent_off_bp=excluded.percent_off_bp,valid_from=excluded.valid_from,
                       valid_to=excluded.valid_to,updated_ms=excluded.updated_ms",
                    params![l.id, a.ctx.org, name, l.percent_off_bp, day(l.valid_from), day(l.valid_to), a.now],
                )?;
                Ok(())
            })?;
            match usual {
                _ if l.usual => put_setting(&a.tx, USUAL, &l.id),
                Some(u) if u == l.id => put_setting(&a.tx, USUAL, ""),
                _ => Ok(()),
            }
        })
    }

    /// Customers with this list go back to the usual prices.
    pub fn archive_price_list(&mut self, id: &str) -> Result<()> {
        self.action(|a| a.archive("price_lists", "price_list.archived", id))
    }

    pub fn list_prices(&self, list: &str) -> Result<Vec<ListPrice>> {
        let mut st = self.conn.prepare_cached(
            "SELECT p.id,p.name,p.unit,i.min_qty_e3,i.price_e4 FROM price_list_items i JOIN products p ON p.id=i.product_id
             WHERE i.price_list_id=?1 AND p.archived=0 ORDER BY p.name COLLATE NOCASE,p.id,i.min_qty_e3",
        )?;
        let rows = st.query_map([list], |r| {
            Ok(ListPrice {
                product_id: r.get(0)?,
                name: r.get(1)?,
                unit: r.get(2)?,
                min_qty_e3: r.get(3)?,
                price_e4: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Replaces the prices of one product in a list. Without prices the product follows the list's discount.
    pub fn set_list_prices(
        &mut self,
        list: &str,
        product: &str,
        prices: &[ListPrice],
    ) -> Result<()> {
        if prices
            .iter()
            .any(|p| !(0..=MAX_PRICE).contains(&p.price_e4))
        {
            return Err(Error::Invalid("price"));
        }
        let mut from: Vec<i64> = prices.iter().map(|p| p.min_qty_e3).collect();
        from.sort_unstable();
        from.dedup();
        if from.len() != prices.len() || from.iter().any(|q| !(0..=MAX_QTY).contains(q)) {
            return Err(Error::Invalid("quantity"));
        }
        self.product(product)?;
        self.action(|a| {
            a.changed("price_lists", "price_list.saved", list, || {
                a.tx.execute(
                    "DELETE FROM price_list_items WHERE price_list_id=?1 AND product_id=?2",
                    [list, product],
                )?;
                for p in prices {
                    a.tx.execute(
                        "INSERT INTO price_list_items VALUES (?1,?2,?3,?4)",
                        params![list, product, p.min_qty_e3, p.price_e4],
                    )?;
                }
                Ok(())
            })
        })
    }

    pub fn schemes(&self) -> Result<Vec<Scheme>> {
        let c = self.context()?;
        let mut st = self.conn.prepare_cached(
            "SELECT s.id,p.id,p.name,p.unit,s.buy_qty_e3,s.free_qty_e3,s.valid_from,s.valid_to
             FROM schemes s JOIN products p ON p.id=s.product_id
             WHERE s.org_id=?1 AND s.archived=0 AND p.archived=0 ORDER BY p.name COLLATE NOCASE,s.buy_qty_e3",
        )?;
        let rows = st.query_map([&c.org], |r| {
            Ok(Scheme {
                id: r.get(0)?,
                product_id: r.get(1)?,
                product_name: r.get(2)?,
                unit: r.get(3)?,
                buy_qty_e3: r.get(4)?,
                free_qty_e3: r.get(5)?,
                valid_from: date_opt(r, 6)?,
                valid_to: date_opt(r, 7)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn save_scheme(&mut self, s: &Scheme) -> Result<()> {
        for q in [s.buy_qty_e3, s.free_qty_e3] {
            if !(1..=MAX_QTY).contains(&q) {
                return Err(Error::Invalid("quantity"));
            }
        }
        period_ok(s.valid_from, s.valid_to)?;
        self.product(&s.product_id)?;
        self.action(|a| {
            a.changed("schemes", "scheme.saved", &s.id, || {
                a.tx.execute(
                    "INSERT INTO schemes (id,org_id,product_id,buy_qty_e3,free_qty_e3,valid_from,valid_to,updated_ms)
                     VALUES (?1,?2,?3,?4,?5,?6,?7,?8) ON CONFLICT (id) DO UPDATE SET product_id=excluded.product_id,
                       buy_qty_e3=excluded.buy_qty_e3,free_qty_e3=excluded.free_qty_e3,
                       valid_from=excluded.valid_from,valid_to=excluded.valid_to,updated_ms=excluded.updated_ms",
                    params![
                        s.id, a.ctx.org, s.product_id, s.buy_qty_e3, s.free_qty_e3, day(s.valid_from),
                        day(s.valid_to), a.now
                    ],
                )?;
                Ok(())
            })
        })
    }

    pub fn archive_scheme(&mut self, id: &str) -> Result<()> {
        self.action(|a| a.archive("schemes", "scheme.archived", id))
    }

    pub fn coupons(&self) -> Result<Vec<Coupon>> {
        let c = self.context()?;
        let mut st = self
            .conn
            .prepare_cached(&format!("{COUPON} AND c.archived=0 ORDER BY c.code"))?;
        let rows = st.query_map([&c.org], coupon_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn save_coupon(&mut self, c: &Coupon) -> Result<()> {
        let code = clean(&c.code).to_uppercase();
        if code.is_empty() {
            return Err(Error::Required("coupon"));
        }
        let good = match (c.percent_bp, c.amount_paise) {
            (Some(p), None) => (1..=10_000).contains(&p),
            (None, Some(a)) => (1..=MAX_PAISE).contains(&a),
            _ => false,
        };
        if !good {
            return Err(Error::Invalid("discount"));
        }
        if !(0..=MAX_PAISE).contains(&c.min_bill_paise) || c.max_uses.is_some_and(|n| n < 1) {
            return Err(Error::Invalid("coupon"));
        }
        period_ok(c.valid_from, c.valid_to)?;
        if self
            .coupons()?
            .iter()
            .any(|o| o.code == code && o.id != c.id)
        {
            return Err(Error::AlreadyExists(code));
        }
        self.action(|a| {
            a.changed("coupons", "coupon.saved", &c.id, || {
                a.tx.execute(
                    "INSERT INTO coupons (id,org_id,code,percent_bp,amount_paise,min_bill_paise,valid_from,valid_to,
                       max_uses,updated_ms) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)
                     ON CONFLICT (id) DO UPDATE SET code=excluded.code,percent_bp=excluded.percent_bp,
                       amount_paise=excluded.amount_paise,min_bill_paise=excluded.min_bill_paise,
                       valid_from=excluded.valid_from,valid_to=excluded.valid_to,max_uses=excluded.max_uses,
                       updated_ms=excluded.updated_ms",
                    params![
                        c.id, a.ctx.org, code, c.percent_bp, c.amount_paise, c.min_bill_paise, day(c.valid_from),
                        day(c.valid_to), c.max_uses, a.now
                    ],
                )?;
                Ok(())
            })
        })
    }

    pub fn archive_coupon(&mut self, id: &str) -> Result<()> {
        self.action(|a| a.archive("coupons", "coupon.archived", id))
    }

    /// The price and free goods for a quantity, from the customer's list, today.
    pub fn offer(
        &self,
        product: &str,
        unit: &str,
        qty_e3: i64,
        party: Option<&str>,
    ) -> Result<Offer> {
        let p = self.product(product)?;
        let (unit, base) = self.unit(&p, unit)?;
        let qty = in_base(qty_e3, base);
        let today = self.today().to_string();
        let own_unit = self.units(&p.id)?.into_iter().find(|u| u.unit == unit);
        let usual = own_unit
            .and_then(|u| u.selling_price_e4)
            .unwrap_or_else(|| proportion(p.selling_price_e4, base, 1000));
        let list = match party {
            Some(id) => self.party(id)?.party.price_list_id,
            None => None,
        };
        let list = match list {
            Some(l) => Some(l),
            None => usual_list(&self.conn)?,
        };
        let list: Option<(String, String, i64)> = match list {
            Some(id) => self
                .conn
                .prepare_cached(&format!(
                    "SELECT id,name,percent_off_bp FROM price_lists WHERE id=?1 AND archived=0 AND {VALID}"
                ))?
                .query_row([&id, &today], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .optional()?,
            None => None,
        };
        let (mut price, mut name) = (usual, String::new());
        if let Some((id, title, off)) = list {
            let own: Option<i64> = self
                .conn
                .prepare_cached(
                    "SELECT price_e4 FROM price_list_items WHERE price_list_id=?1 AND product_id=?2 AND min_qty_e3<=?3
                     ORDER BY min_qty_e3 DESC LIMIT 1",
                )?
                .query_row(params![id, p.id, qty], |r| r.get(0))
                .optional()?;
            price = match own {
                Some(o) => proportion(o, base, 1000),
                None => usual - proportion(usual, off, 10_000),
            };
            if price != usual {
                name = title;
            }
        }
        // The scheme that gives most: buy 10 get 1, buy 50 get 7.
        let free: i64 = self
            .conn
            .prepare_cached(&format!(
                "SELECT coalesce(max(?3/buy_qty_e3*free_qty_e3),0) FROM schemes WHERE product_id=?1 AND archived=0 AND {VALID}"
            ))?
            .query_row(params![p.id, today, qty], |r| r.get(0))?;
        Ok(Offer {
            unit_price_e4: price,
            free_qty_e3: free * 1000 / base,
            price_list: name,
        })
    }

    /// The discount of a coupon for a bill with this total. The coupon must still be open.
    pub(crate) fn coupon(&self, code: &str, total: Paise) -> Result<(String, Discount)> {
        let org = self.context()?.org;
        let code = clean(code).to_uppercase();
        let c = self
            .conn
            .prepare_cached(&format!("{COUPON} AND c.archived=0 AND c.code=?2"))?
            .query_row([&org, &code], coupon_row)
            .optional()?
            .ok_or(Error::NotFound("coupon"))?;
        let today = self.today();
        let late = c.valid_from.is_some_and(|d| today < d) || c.valid_to.is_some_and(|d| today > d);
        if late || c.max_uses.is_some_and(|m| c.uses >= m) || total < c.min_bill_paise {
            return Err(Error::CouponNotValid(c.code));
        }
        let discount = match (c.percent_bp, c.amount_paise) {
            (Some(p), _) => Discount::Percent(RateBp(p)),
            (None, a) => Discount::Amount(a.unwrap_or_default()),
        };
        Ok((c.id, discount))
    }
}

const COUPON: &str = "SELECT c.id,c.code,c.percent_bp,c.amount_paise,c.min_bill_paise,c.valid_from,c.valid_to,c.max_uses,
    (SELECT count(*) FROM coupon_uses u JOIN document_status s ON s.document_id=u.document_id
     WHERE u.coupon_id=c.id AND s.cancelled_ms IS NULL) FROM coupons c WHERE c.org_id=?1";

fn coupon_row(r: &rusqlite::Row) -> rusqlite::Result<Coupon> {
    Ok(Coupon {
        id: r.get(0)?,
        code: r.get(1)?,
        percent_bp: r.get(2)?,
        amount_paise: r.get(3)?,
        min_bill_paise: r.get(4)?,
        valid_from: date_opt(r, 5)?,
        valid_to: date_opt(r, 6)?,
        max_uses: r.get(7)?,
        uses: r.get(8)?,
    })
}

impl Action<'_> {
    /// Changes one record of a table that may be edited, and logs it before and after.
    pub(crate) fn changed(
        &self,
        table: &str,
        event: &str,
        id: &str,
        change: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let read = || -> Result<serde_json::Value> {
            let mut v = rows_json(&self.tx, table, "id", id)?;
            if table == "price_lists" && v[0].is_object() {
                v[0]["prices"] = rows_json(&self.tx, "price_list_items", "price_list_id", id)?;
            }
            Ok(v)
        };
        let before = read()?;
        change()?;
        let after = read()?;
        if !after[0].is_object() {
            return Err(Error::NotFound("record"));
        }
        let before = before[0].is_object().then_some(before);
        self.record(
            event,
            id,
            Change {
                before,
                after,
                reason: "",
            },
        )
    }
}
