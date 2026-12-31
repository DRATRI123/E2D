//! "Check my data": compares ledger, stock, dues and tax with each other.
use crate::{Result, Store};

/// A difference found by the data check. Shown to the user, never repaired silently.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub check: &'static str,
    pub record: String,
}

/// Each query returns the records that break one rule.
const CHECKS: [(&str, &str); 20] = [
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
          FROM payments p JOIN payment_status s ON s.payment_id=p.id WHERE s.cancelled_ms IS NULL AND p.direction='in' AND p.side='customer'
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
        SELECT i.id, ((i.qty_e3+i.free_qty_e3-(SELECT coalesce(sum(l.qty_e3),0) FROM document_links l
             JOIN document_items t ON t.id=l.to_item_id JOIN document_status ts ON ts.document_id=t.document_id
             WHERE l.from_item_id=i.id AND l.relation='converted' AND ts.cancelled_ms IS NULL))*i.unit_base_e3+500)/1000
          FROM documents d JOIN document_status s ON s.document_id=d.id JOIN document_items i ON i.document_id=d.id
          JOIN products p ON p.id=i.product_id
          WHERE d.doc_type='sales_order' AND s.cancelled_ms IS NULL AND s.closed_ms IS NULL AND p.track_stock=1)
      GROUP BY id HAVING sum(v)<>0"),
    ("tax_not_equal_ledger",
     "SELECT a.code FROM accounts a WHERE a.code IN ('2100','2110','2120') AND
        (SELECT coalesce(sum(credit_paise-debit_paise),0) FROM journal_lines l JOIN journal_entries e ON e.id=l.entry_id
          WHERE l.account_id=a.id AND e.source_type NOT IN ('journal','journal_cancel'))
        <> (SELECT coalesce(sum(CASE a.code WHEN '2100' THEN cgst_paise WHEN '2110' THEN sgst_paise
              ELSE igst_paise END * CASE d.doc_type WHEN 'credit_note' THEN -1 ELSE 1 END),0)
            FROM documents d JOIN document_status s ON s.document_id=d.id WHERE s.cancelled_ms IS NULL
              AND d.doc_type IN ('tax_invoice','bill_of_supply','sales_debit_note','credit_note'))"),
    ("supplier_dues_not_equal_ledger",
     "SELECT k FROM (
        SELECT d.party_id k, d.payable_paise-s.paid_paise v
          FROM documents d JOIN document_status s ON s.document_id=d.id
          WHERE s.cancelled_ms IS NULL AND d.doc_type IN ('purchase_invoice','opening_payable')
        UNION ALL
        SELECT coalesce(l.party_id,'nobody'), l.debit_paise-l.credit_paise
          FROM journal_lines l JOIN accounts a ON a.id=l.account_id WHERE a.code='2010')
      GROUP BY k HAVING sum(v)<>0"),
    ("supplier_advances_not_equal_ledger",
     "SELECT k FROM (
        SELECT d.party_id k, d.payable_paise-s.paid_paise v
          FROM documents d JOIN document_status s ON s.document_id=d.id
          WHERE s.cancelled_ms IS NULL AND d.doc_type IN ('purchase_return','opening_paid_ahead')
        UNION ALL
        SELECT p.party_id, p.amount_paise-s.used_paise
          FROM payments p JOIN payment_status s ON s.payment_id=p.id
          WHERE s.cancelled_ms IS NULL AND p.direction='out' AND p.side='supplier'
        UNION ALL
        SELECT coalesce(l.party_id,'nobody'), l.credit_paise-l.debit_paise
          FROM journal_lines l JOIN accounts a ON a.id=l.account_id WHERE a.code='1300')
      GROUP BY k HAVING sum(v)<>0"),
    ("goods_received_not_equal_ledger",
     "SELECT a.code FROM accounts a WHERE a.code='2020' AND
        (SELECT coalesce(sum(credit_paise-debit_paise),0) FROM journal_lines WHERE account_id=a.id)
        <> (SELECT coalesce(sum(i.cost_paise-(SELECT coalesce(sum(t.cost_paise),0) FROM document_links l
              JOIN document_items t ON t.id=l.to_item_id JOIN document_status ts ON ts.document_id=t.document_id
              WHERE l.from_item_id=i.id AND ts.cancelled_ms IS NULL)),0)
            FROM documents d JOIN document_status s ON s.document_id=d.id JOIN document_items i ON i.document_id=d.id
            WHERE d.doc_type='goods_receipt' AND s.cancelled_ms IS NULL AND s.closed_ms IS NULL)"),
    ("batches_not_equal_movements",
     "SELECT batch_id FROM (
        SELECT batch_id,warehouse_id,qty_e3 q FROM batch_balances
        UNION ALL SELECT batch_id,warehouse_id,-qty_e3 FROM inventory_movements WHERE batch_id IS NOT NULL)
      GROUP BY batch_id,warehouse_id HAVING sum(q)<>0"),
    ("goods_moving_not_equal_ledger",
     "SELECT a.code FROM accounts a WHERE a.code='1220' AND
        (SELECT coalesce(sum(debit_paise-credit_paise),0) FROM journal_lines WHERE account_id=a.id)
        <> (SELECT coalesce(sum(i.value_paise),0) FROM transfers t JOIN transfer_items i ON i.transfer_id=t.id
            WHERE t.received_ms IS NULL)"),
    ("cost_layers_not_equal_stock",
     "SELECT product_id FROM (
        SELECT product_id,warehouse_id,qty_e3 q,value_paise v FROM cost_layers
        UNION ALL SELECT product_id,warehouse_id,-qty_e3,-value_paise FROM stock_balances
          WHERE qty_e3>0 AND EXISTS (SELECT 1 FROM cost_layers))
      GROUP BY product_id,warehouse_id HAVING sum(q)<>0 OR sum(v)<>0"),
    ("input_tax_not_equal_ledger",
     "SELECT a.code FROM accounts a WHERE a.code IN ('1400','1410','1420','2130','2140','2150') AND
        (SELECT coalesce(sum(debit_paise-credit_paise),0) FROM journal_lines l JOIN journal_entries e ON e.id=l.entry_id
          WHERE l.account_id=a.id AND e.source_type IN ('document','document_cancel'))
        <> (SELECT coalesce(sum(CASE WHEN a.code IN ('1400','2130') THEN cgst_paise WHEN a.code IN ('1410','2140') THEN sgst_paise
              ELSE igst_paise END * CASE WHEN a.code<'2000' THEN credit_claimed*CASE d.doc_type WHEN 'purchase_return' THEN -1 ELSE 1 END
              ELSE -(d.doc_type IN ('self_invoice','reverse_charge')) END),0)
            FROM documents d JOIN document_status s ON s.document_id=d.id WHERE s.cancelled_ms IS NULL
              AND d.doc_type IN ('purchase_invoice','purchase_return','self_invoice','reverse_charge'))"),
];

impl Store {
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
