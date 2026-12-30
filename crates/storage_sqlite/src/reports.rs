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
const CHECKS: [(&str, &str); 8] = [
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
          FROM documents d JOIN document_status s ON s.document_id=d.id WHERE s.cancelled_ms IS NULL
        UNION ALL
        SELECT coalesce(l.party_id,'walk-in'), l.credit_paise-l.debit_paise
          FROM journal_lines l JOIN accounts a ON a.id=l.account_id WHERE a.code='1100')
      GROUP BY k HAVING sum(v)<>0"),
    ("bill_not_equal_items",
     "SELECT d.id FROM documents d JOIN document_items i ON i.document_id=d.id GROUP BY d.id
      HAVING sum(i.taxable_paise)<>d.taxable_paise OR sum(i.cgst_paise)<>d.cgst_paise
          OR sum(i.sgst_paise)<>d.sgst_paise OR sum(i.igst_paise)<>d.igst_paise"),
    ("bill_payments_wrong",
     "SELECT s.document_id FROM document_status s LEFT JOIN payment_allocations a ON a.document_id=s.document_id
      GROUP BY s.document_id HAVING s.paid_paise<>coalesce(sum(a.amount_paise),0)"),
    ("tax_not_equal_ledger",
     "SELECT a.code FROM accounts a WHERE a.code IN ('2100','2110','2120') AND
        (SELECT coalesce(sum(credit_paise-debit_paise),0) FROM journal_lines WHERE account_id=a.id)
        <> (SELECT coalesce(sum(CASE a.code WHEN '2100' THEN cgst_paise WHEN '2110' THEN sgst_paise
              ELSE igst_paise END),0)
            FROM documents d JOIN document_status s ON s.document_id=d.id WHERE s.cancelled_ms IS NULL)"),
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
