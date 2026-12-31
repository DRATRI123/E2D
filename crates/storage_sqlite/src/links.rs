//! Links between documents: how much of a line went into later documents, and open orders.
use crate::catalog::ProductRow;
use crate::db::Action;
use crate::{Error, Result};
use bos_documents::DocType;
use bos_domain::{Paise, Qty, format, proportion};
use rusqlite::{OptionalExtension, params};
use serde_json::{Value, json};

/// Order of the steps from offer to bill. A document can only follow a lower step.
pub(crate) fn rank(t: DocType) -> i32 {
    match t {
        DocType::Quotation | DocType::Estimate => 0,
        DocType::ProForma => 1,
        DocType::SalesOrder => 2,
        DocType::PurchaseOrder => 2,
        DocType::DeliveryChallan | DocType::GoodsReceipt => 3,
        _ => 4,
    }
}

/// The facts about a stored document that later steps need.
pub(crate) struct Head {
    pub doc_type: DocType,
    pub number: String,
    pub party: Option<String>,
    pub payable: Paise,
    pub settled: Paise,
    pub cancelled: bool,
    pub closed: bool,
    pub branch: String,
}

/// What a new line takes from an earlier line.
pub(crate) struct SourceLine {
    /// The goods moved already, with a challan or a goods receipt.
    pub moved: bool,
    /// Quantity to link: never more than what is left.
    pub qty: i64,
    /// Cost of goods that moved then.
    pub cost: Paise,
}

/// What is left of a line after all later documents that still count.
pub(crate) struct Left {
    pub qty: i64,
    pub cost: Paise,
}

impl Action<'_> {
    pub(crate) fn head(&self, id: &str) -> Result<Head> {
        self.tx
            .prepare_cached(
                "SELECT d.doc_type,d.number,d.party_id,d.payable_paise,s.paid_paise,
                        s.cancelled_ms IS NOT NULL,s.closed_ms IS NOT NULL,d.branch_id
                 FROM documents d JOIN document_status s ON s.document_id=d.id WHERE d.id=?1 AND d.org_id=?2",
            )?
            .query_row([id, &self.ctx.org], |r| {
                let t: String = r.get(0)?;
                Ok(Head {
                    doc_type: DocType::parse(&t).ok_or(rusqlite::Error::InvalidQuery)?,
                    number: r.get(1)?,
                    party: r.get(2)?,
                    payable: r.get(3)?,
                    settled: r.get(4)?,
                    cancelled: r.get(5)?,
                    closed: r.get(6)?,
                    branch: r.get(7)?,
                })
            })
            .optional()?
            .ok_or(Error::NotFound("bill"))
    }

    /// The same, for steps that move stock or take a number: they belong to one branch.
    pub(crate) fn head_here(&self, id: &str) -> Result<Head> {
        let h = self.head(id)?;
        if h.branch == self.ctx.branch {
            Ok(h)
        } else {
            Err(Error::OtherBranch)
        }
    }

    /// Quantity and cost not yet taken by a later document.
    pub(crate) fn left(&self, item: &str) -> Result<Left> {
        Ok(self
            .tx
            .prepare_cached(
                "SELECT i.qty_e3+i.free_qty_e3-coalesce(sum(CASE WHEN t.id IS NOT NULL THEN l.qty_e3 END),0),
                   i.cost_paise-coalesce(sum(t.cost_paise),0)
                 FROM document_items i
                 LEFT JOIN document_links l ON l.from_item_id=i.id AND l.relation='converted'
                 LEFT JOIN document_items t ON t.id=l.to_item_id
                   AND EXISTS (SELECT 1 FROM document_status s WHERE s.document_id=t.document_id AND s.cancelled_ms IS NULL)
                 WHERE i.id=?1 GROUP BY i.id",
            )?
            .query_row([item], |r| {
                Ok(Left {
                    qty: r.get(0)?,
                    cost: r.get(1)?,
                })
            })?)
    }

    pub(crate) fn source_line(
        &self,
        item: &str,
        product: &ProductRow,
        unit_base: i64,
        qty: i64,
        to: DocType,
    ) -> Result<SourceLine> {
        let (t, of, unit): (String, String, i64) = self.tx.query_row(
            "SELECT d.doc_type,i.product_id,i.unit_base_e3 FROM document_items i JOIN documents d ON d.id=i.document_id WHERE i.id=?1",
            [item],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        if of != product.id {
            return Err(Error::NotFound("item"));
        }
        // Quantities are compared one to one, so the unit stays the same along the chain.
        if unit != unit_base {
            return Err(Error::Invalid("unit"));
        }
        let left = self.left(item)?;
        let moved = t == DocType::DeliveryChallan.as_str() && to.is_bill()
            || t == DocType::GoodsReceipt.as_str() && to == DocType::PurchaseInvoice;
        if moved && qty > left.qty {
            return Err(Error::MoreThanLeft {
                name: product.name.clone(),
                left: format::quantity(Qty(left.qty)),
            });
        }
        // The last part takes what is left, so all parts together equal the challan.
        let cost = if qty == left.qty {
            left.cost
        } else {
            proportion(left.cost, qty.min(left.qty), left.qty.max(1))
        };
        Ok(SourceLine {
            moved,
            qty: qty.min(left.qty),
            cost: if moved { cost } else { 0 },
        })
    }

    pub(crate) fn link(&self, from: &str, to: &str, relation: &str, qty: i64) -> Result<()> {
        self.tx
            .prepare_cached("INSERT INTO document_links VALUES (?1,?2,?3,?4)")?
            .execute(params![from, to, relation, qty])?;
        Ok(())
    }

    /// Brings the reserved quantity of an order line up to date.
    pub(crate) fn sync_reservation(&self, item: &str) -> Result<()> {
        let row: Option<(String, i64, i64)> = self
            .tx
            .prepare_cached(
                "SELECT i.product_id, d.doc_type='sales_order' AND s.cancelled_ms IS NULL AND s.closed_ms IS NULL
                        AND p.track_stock, i.unit_base_e3
                 FROM document_items i JOIN documents d ON d.id=i.document_id
                 JOIN document_status s ON s.document_id=d.id JOIN products p ON p.id=i.product_id WHERE i.id=?1",
            )?
            .query_row([item], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?;
        let Some((product, open, unit)) = row else {
            return Ok(());
        };
        let left = crate::stock::in_base(self.left(item)?.qty, unit);
        if open == 1 && left > 0 {
            self.tx.execute(
                "INSERT INTO reservations VALUES (?1,?2,?3,?4) ON CONFLICT (item_id) DO UPDATE SET qty_e3=excluded.qty_e3",
                params![item, self.ctx.warehouse, product, left],
            )?;
        } else {
            self.tx
                .execute("DELETE FROM reservations WHERE item_id=?1", [item])?;
        }
        Ok(())
    }

    /// Lines of earlier documents that feed this document.
    pub(crate) fn sources_of(&self, document: &str) -> Result<Vec<String>> {
        let mut st = self.tx.prepare_cached(
            "SELECT l.from_item_id FROM document_links l JOIN document_items i ON i.id=l.to_item_id
             WHERE i.document_id=?1 AND l.relation='converted'",
        )?;
        let ids = st.query_map([document], |r| r.get(0))?;
        Ok(ids.collect::<rusqlite::Result<_>>()?)
    }

    pub(crate) fn items_of(&self, document: &str) -> Result<Vec<String>> {
        let mut st = self.tx.prepare_cached(
            "SELECT id FROM document_items WHERE document_id=?1 ORDER BY line_no",
        )?;
        let ids = st.query_map([document], |r| r.get(0))?;
        Ok(ids.collect::<rusqlite::Result<_>>()?)
    }

    /// Number of a later document that still counts, if there is one.
    pub(crate) fn follower(&self, document: &str) -> Result<Option<String>> {
        Ok(self
            .tx
            .query_row(
                "SELECT d.number FROM documents d JOIN document_status s ON s.document_id=d.id
                 WHERE d.source_document_id=?1 AND s.cancelled_ms IS NULL ORDER BY d.id LIMIT 1",
                [document],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub(crate) fn links_json(&self, document: &str) -> Result<Value> {
        let mut st = self.tx.prepare_cached(
            "SELECT l.from_item_id,l.to_item_id,l.relation,l.qty_e3 FROM document_links l
             JOIN document_items i ON i.id=l.to_item_id WHERE i.document_id=?1 ORDER BY i.line_no",
        )?;
        let rows = st.query_map([document], |r| {
            Ok(json!({
                "from_item_id": r.get::<_, String>(0)?, "to_item_id": r.get::<_, String>(1)?,
                "relation": r.get::<_, String>(2)?, "qty_e3": r.get::<_, i64>(3)?,
            }))
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?.into())
    }
}
