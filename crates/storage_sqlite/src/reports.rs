use crate::{Result, Store};
use bos_domain::{Date, Paise};
use bos_ledger::Account;
use rusqlite::params;

#[derive(Debug, Clone, Default)]
pub struct Home {
    pub sales_today: Paise,
    pub bills_today: i64,
    pub received_today: Paise,
    pub receivable: Paise,
    pub low_stock: i64,
    pub products: i64,
    /// Sales of the last 7 days, oldest first.
    pub week: Vec<(Date, Paise)>,
}

/// A difference found by the data check. Shown to the user, never repaired silently.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub check: &'static str,
    pub record: String,
}

/// Each query returns the records that break one rule.
const CHECKS: [(&str, &str); 13] = [
    ("journal_unbalanced",
     "SELECT e.id FROM journal_entries e LEFT JOIN journal_lines l ON l.entry_id=e.id GROUP BY e.id
      HAVING e.posted=0 OR coalesce(sum(l.debit_paise),0)<>coalesce(sum(l.credit_paise),0) OR count(l.line_no)<2"),
    ("balance_not_equal_ledger",
     "SELECT account_id FROM (
        SELECT account_id,balance_paise v FROM account_balances
        UNION ALL SELECT account_id,credit_paise-debit_paise FROM journal_lines)
      GROUP BY account_id HAVING sum(v)<>0"),
    ("stock_not_equal_movements",
     "SELECT product_id FROM (
        SELECT product_id,warehouse_id,qty_e3 q,value_paise v FROM stock_balances
        UNION ALL SELECT product_id,warehouse_id,-qty_e3,-value_paise FROM inventory_movements)
      GROUP BY product_id,warehouse_id HAVING sum(q)<>0 OR sum(v)<>0"),
    ("stock_value_not_equal_ledger",
     "SELECT a.code FROM accounts a WHERE a.code='1200' AND
        (SELECT coalesce(sum(debit_paise-credit_paise),0) FROM journal_lines WHERE account_id=a.id)
        <> (SELECT coalesce(sum(value_paise),0) FROM stock_balances)"),
    ("customer_dues_not_equal_ledger",
     "SELECT k FROM (
        SELECT coalesce(d.party_id,'walk-in') k, d.payable_paise-s.paid_paise v
          FROM documents d JOIN document_status s ON s.document_id=d.id
          WHERE s.cancelled_ms IS NULL AND d.doc_type IN ('tax_invoice','bill_of_supply','sales_debit_note','opening_due')
        UNION ALL
        SELECT coalesce(l.party_id,'walk-in'), l.credit_paise-l.debit_paise
          FROM journal_lines l JOIN accounts a ON a.id=l.account_id WHERE a.code='1100')
      GROUP BY k HAVING sum(v)<>0"),
    ("customer_advances_not_equal_ledger",
     "SELECT k FROM (
        SELECT coalesce(d.party_id,'walk-in') k, d.payable_paise-s.paid_paise v
          FROM documents d JOIN document_status s ON s.document_id=d.id
          WHERE s.cancelled_ms IS NULL AND d.doc_type IN ('credit_note','opening_advance','write_off')
        UNION ALL
        SELECT coalesce(p.party_id,'walk-in'), p.amount_paise-s.used_paise
          FROM payments p JOIN payment_status s ON s.payment_id=p.id WHERE s.cancelled_ms IS NULL AND p.direction='in'
        UNION ALL
        SELECT coalesce(l.party_id,'walk-in'), l.debit_paise-l.credit_paise
          FROM journal_lines l JOIN accounts a ON a.id=l.account_id WHERE a.code='2000')
      GROUP BY k HAVING sum(v)<>0"),
    ("bill_not_equal_items",
     "SELECT d.id FROM documents d JOIN (
        SELECT document_id,taxable_paise t,cgst_paise c,sgst_paise s,igst_paise i FROM document_items
        UNION ALL SELECT document_id,taxable_paise,cgst_paise,sgst_paise,igst_paise FROM document_charges) x
      ON x.document_id=d.id GROUP BY d.id
      HAVING sum(t)<>d.taxable_paise OR sum(c)<>d.cgst_paise OR sum(s)<>d.sgst_paise OR sum(i)<>d.igst_paise"),
    ("bill_payments_wrong",
     "SELECT id FROM (
        SELECT document_id id,-paid_paise v FROM document_status
        UNION ALL SELECT credit_document_id,amount_paise FROM settlements WHERE credit_document_id IS NOT NULL
        UNION ALL SELECT debit_document_id,amount_paise FROM settlements WHERE debit_document_id IS NOT NULL)
      GROUP BY id HAVING sum(v)<>0"),
    ("payment_used_wrong",
     "SELECT id FROM (
        SELECT payment_id id,-used_paise v FROM payment_status
        UNION ALL SELECT credit_payment_id,amount_paise FROM settlements WHERE credit_payment_id IS NOT NULL
        UNION ALL SELECT debit_payment_id,amount_paise FROM settlements WHERE debit_payment_id IS NOT NULL)
      GROUP BY id HAVING sum(v)<>0"),
    ("returned_more_than_sold",
     "SELECT f.id FROM document_links l JOIN document_items f ON f.id=l.from_item_id
      JOIN document_items t ON t.id=l.to_item_id JOIN document_status s ON s.document_id=t.document_id
      WHERE s.cancelled_ms IS NULL AND l.relation IN ('returned','converted') GROUP BY f.id,l.relation
      HAVING sum(l.qty_e3)>f.qty_e3+f.free_qty_e3"),
    ("goods_on_challan_not_equal_ledger",
     "SELECT a.code FROM accounts a WHERE a.code='1210' AND
        (SELECT coalesce(sum(debit_paise-credit_paise),0) FROM journal_lines WHERE account_id=a.id)
        <> (SELECT coalesce(sum(i.cost_paise-(SELECT coalesce(sum(t.cost_paise),0) FROM document_links l
              JOIN document_items t ON t.id=l.to_item_id JOIN document_status ts ON ts.document_id=t.document_id
              WHERE l.from_item_id=i.id AND ts.cancelled_ms IS NULL)),0)
            FROM documents d JOIN document_status s ON s.document_id=d.id JOIN document_items i ON i.document_id=d.id
            WHERE d.doc_type='delivery_challan' AND s.cancelled_ms IS NULL AND s.closed_ms IS NULL)"),
    ("reserved_not_equal_orders",
     "SELECT id FROM (
        SELECT item_id id,-qty_e3 v FROM reservations
        UNION ALL
        SELECT i.id, i.qty_e3+i.free_qty_e3-(SELECT coalesce(sum(l.qty_e3),0) FROM document_links l
             JOIN document_items t ON t.id=l.to_item_id JOIN document_status ts ON ts.document_id=t.document_id
             WHERE l.from_item_id=i.id AND l.relation='converted' AND ts.cancelled_ms IS NULL)
          FROM documents d JOIN document_status s ON s.document_id=d.id JOIN document_items i ON i.document_id=d.id
          JOIN products p ON p.id=i.product_id
          WHERE d.doc_type='sales_order' AND s.cancelled_ms IS NULL AND s.closed_ms IS NULL AND p.track_stock=1)
      GROUP BY id HAVING sum(v)<>0"),
    ("tax_not_equal_ledger",
     "SELECT a.code FROM accounts a WHERE a.code IN ('2100','2110','2120') AND
        (SELECT coalesce(sum(credit_paise-debit_paise),0) FROM journal_lines WHERE account_id=a.id)
        <> (SELECT coalesce(sum(CASE a.code WHEN '2100' THEN cgst_paise WHEN '2110' THEN sgst_paise
              ELSE igst_paise END * CASE d.doc_type WHEN 'credit_note' THEN -1 ELSE 1 END),0)
            FROM documents d JOIN document_status s ON s.document_id=d.id WHERE s.cancelled_ms IS NULL
              AND d.doc_type IN ('tax_invoice','bill_of_supply','sales_debit_note','credit_note'))"),
];

impl Store {
    pub fn home(&self) -> Result<Home> {
        let c = self.context()?;
        let today = self.today();
        let first = today.add_days(-6);
        let mut week: Vec<(Date, Paise)> = (0..7).map(|i| (first.add_days(i), 0)).collect();
        let mut bills_today = 0;
        let mut st = self.conn.prepare_cached(
            "SELECT d.doc_date,sum(d.payable_paise),count(*) FROM documents d
             JOIN document_status s ON s.document_id=d.id
             WHERE d.org_id=?1 AND d.doc_date BETWEEN ?2 AND ?3 AND s.cancelled_ms IS NULL GROUP BY d.doc_date",
        )?;
        let mut rows = st.query(params![c.org, first.to_string(), today.to_string()])?;
        while let Some(r) = rows.next()? {
            let day: String = r.get(0)?;
            if let Some(w) = week.iter_mut().find(|w| w.0.to_string() == day) {
                w.1 = r.get(1)?;
                if w.0 == today {
                    bills_today = r.get(2)?;
                }
            }
        }
        let received_today = self.conn.query_row(
            "SELECT coalesce(sum(amount_paise),0) FROM payments WHERE org_id=?1 AND pay_date=?2",
            [&c.org, &today.to_string()],
            |r| r.get(0),
        )?;
        let receivable = self.conn.query_row(
            "SELECT coalesce(sum(b.balance_paise),0) FROM account_balances b
             JOIN accounts a ON a.id=b.account_id WHERE a.org_id=?1 AND a.code=?2",
            [&c.org, Account::Receivable.code()],
            |r| r.get(0),
        )?;
        // "+" makes SQLite read the products in file order. By index it was 15 times slower.
        let (products, low_stock) = self.conn.query_row(
            "SELECT count(*), coalesce(sum(p.track_stock=1 AND coalesce(b.qty_e3,0)<=p.low_stock_e3),0)
             FROM products p LEFT JOIN stock_balances b ON b.product_id=p.id AND b.warehouse_id=?2
             WHERE +p.org_id=?1 AND p.archived=0",
            [&c.org, &c.warehouse], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(Home {
            sales_today: week[6].1,
            bills_today,
            received_today,
            receivable,
            low_stock,
            products,
            week,
        })
    }

    /// Compares ledger, stock, dues and tax with each other.
    pub fn check_data(&self) -> Result<Vec<Problem>> {
        let mut out = vec![];
        for (check, sql) in CHECKS {
            let mut st = self.conn.prepare(sql)?;
            for r in st.query_map([], |r| r.get::<_, String>(0))? {
                out.push(Problem { check, record: r? });
            }
        }
        Ok(out)
    }
}
