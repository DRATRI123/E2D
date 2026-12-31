//! Scanning, barcodes of weighing scales, and own barcodes for goods without one.
use crate::settings::read;
use crate::{Error, ProductRow, Result, Store};
use bos_documents::PriceLabel;
use rusqlite::params;
use serde::{Deserialize, Serialize};

/// Labels of a weighing scale hold the item and its weight or price in 13 digits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScaleSettings {
    /// First two digits, "20" to "29". Empty: no scale.
    pub prefix: String,
    /// Digits of the item code. The other digits before the last one are the weight or price.
    pub item_digits: u32,
    /// The value is a price in paise and not a weight in grams.
    pub holds_price: bool,
}

impl Default for ScaleSettings {
    fn default() -> Self {
        Self {
            prefix: String::new(),
            item_digits: 5,
            holds_price: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Scanned {
    pub product: ProductRow,
    /// Unit of the barcode, or empty for the main unit.
    pub unit: String,
    /// Weight from a scale, in the main unit.
    pub qty_e3: Option<i64>,
}

/// The last digit of a 13-digit barcode.
fn check_digit_fits(code: &str) -> bool {
    let sum: u32 = code
        .bytes()
        .enumerate()
        .map(|(i, b)| u32::from(b - b'0') * if i % 2 == 0 { 1 } else { 3 })
        .sum();
    sum.is_multiple_of(10)
}

impl Store {
    pub fn scale_settings(&self) -> Result<ScaleSettings> {
        read(&self.conn, &self.context()?.org, "scale")
    }

    pub fn set_scale_settings(&mut self, s: &ScaleSettings) -> Result<()> {
        let prefix_ok = s.prefix.len() == 2
            && s.prefix.starts_with('2')
            && s.prefix.bytes().all(|b| b.is_ascii_digit());
        if !(s.prefix.is_empty() || prefix_ok) || !(4..=6).contains(&s.item_digits) {
            return Err(Error::Invalid("scale"));
        }
        self.action(|a| a.put_setting("scale", &serde_json::to_value(s)?))
    }

    /// What a scanned code means. None: nobody knows this code.
    pub fn scan(&self, code: &str) -> Result<Option<Scanned>> {
        let code = code.trim();
        if let Some((product, unit)) = self.product_by_barcode(code)? {
            return Ok(Some(Scanned {
                product,
                unit,
                qty_e3: None,
            }));
        }
        let s = self.scale_settings()?;
        let digits = code.len() == 13 && code.bytes().all(|b| b.is_ascii_digit());
        if s.prefix.is_empty() || !digits || !code.starts_with(&s.prefix) || !check_digit_fits(code)
        {
            return Ok(None);
        }
        let split = 2 + s.item_digits as usize;
        let Some((product, _)) = self.product_by_barcode(&code[2..split])? else {
            return Ok(None);
        };
        let value: i64 = code[split..12]
            .parse()
            .map_err(|_| Error::Invalid("barcode"))?;
        let qty = if s.holds_price {
            // Rounded to grams, as on the scale.
            let price = product.selling_price_e4;
            if price <= 0 {
                return Err(Error::Invalid("price"));
            }
            (value * 100 * 1000 + price / 2) / price
        } else {
            value
        };
        Ok(Some(Scanned {
            product,
            unit: String::new(),
            qty_e3: Some(qty),
        }))
    }

    /// Labels for goods: product and how many. Every product needs a barcode first.
    pub fn price_labels(&self, wanted: &[(String, u32)]) -> Result<Vec<PriceLabel>> {
        let business = self.business()?.ok_or(Error::NoBusiness)?;
        if wanted.iter().map(|w| u64::from(w.1)).sum::<u64>() > 2_000 {
            return Err(Error::Invalid("quantity"));
        }
        let mut out = vec![];
        for (id, count) in wanted {
            let p = self.product(id)?;
            if p.barcode.is_empty() {
                return Err(Error::Required("barcode"));
            }
            // A price without tax would mislead the customer, so it is left out.
            let own = p.price_includes_tax.then_some(p.selling_price_e4 / 100);
            let label = PriceLabel {
                shop: business.name.clone(),
                name: p.name,
                name_alt: p.name_alt,
                code: p.barcode,
                mrp: p.mrp_paise,
                price: own.filter(|v| *v > 0 && Some(*v) != p.mrp_paise),
            };
            out.extend(std::iter::repeat_n(label, *count as usize));
        }
        Ok(out)
    }

    /// Gives an own barcode to each of these products that has none. Returns how many.
    pub fn give_barcodes(&mut self, products: &[String]) -> Result<usize> {
        self.action(|a| {
            let mut given = 0;
            for id in products {
                if !a.product_at(id, &a.ctx.warehouse)?.barcode.is_empty() {
                    continue;
                }
                // Eight digits, unlike the 12 or 13 on goods of other makers.
                let code = loop {
                    let r = u32::from_le_bytes(a.env.random()[..4].try_into().unwrap_or_default());
                    let code = (10_000_000 + r % 90_000_000).to_string();
                    let taken: bool = a.tx.query_row(
                        "SELECT EXISTS (SELECT 1 FROM products WHERE barcode=?1 AND archived=0) OR EXISTS (SELECT 1 FROM product_units WHERE barcode=?1)",
                        [&code],
                        |r| r.get(0),
                    )?;
                    if !taken {
                        break code;
                    }
                };
                a.changed("products", "product.updated", id, || {
                    a.tx.execute(
                        "UPDATE products SET barcode=?2,updated_ms=?3,search_text=?2||' '||search_text WHERE id=?1",
                        params![id, code, a.now],
                    )?;
                    Ok(())
                })?;
                given += 1;
            }
            Ok(given)
        })
    }
}
