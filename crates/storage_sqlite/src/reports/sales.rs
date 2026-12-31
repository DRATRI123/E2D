//! Sales and customers.
use super::{DATE, DAY_COLUMNS, Def, Kind::*, Time::*};

pub(super) const DEFS: &[Def] = &[
    Def {
        key: "day-summary",
        time: Period,
        link: "",
        columns: &DAY_COLUMNS,
        sql: "SELECT day,sum(n),sum(sold),sum(back),sum(cash),sum(other),sum(paid_back),sum(suppliers),sum(spent),
                     sum(cash)-sum(cash_out),NULL FROM ({DAYS}) GROUP BY day ORDER BY day DESC",
    },
    Def {
        key: "month-summary",
        time: Period,
        link: "",
        columns: &[
            ("month", Text, false),
            DAY_COLUMNS[1],
            DAY_COLUMNS[2],
            DAY_COLUMNS[3],
            DAY_COLUMNS[4],
            DAY_COLUMNS[5],
            DAY_COLUMNS[6],
            DAY_COLUMNS[7],
            DAY_COLUMNS[8],
            DAY_COLUMNS[9],
        ],
        sql: "SELECT substr(day,1,7),sum(n),sum(sold),sum(back),sum(cash),sum(other),sum(paid_back),sum(suppliers),sum(spent),
                     sum(cash)-sum(cash_out),NULL FROM ({DAYS}) GROUP BY 1 ORDER BY 1 DESC",
    },
    Def {
        key: "sales-register",
        time: Period,
        link: "bill",
        columns: &[
            DATE,
            ("number", Text, false),
            ("document", Label, false),
            ("customer", Text, false),
            ("gstin", Text, false),
            ("taxable", Money, true),
            ("cgst", Money, true),
            ("sgst", Money, true),
            ("igst", Money, true),
            ("total", Money, true),
        ],
        sql: "SELECT d.doc_date,d.number,replace(d.doc_type,'_','-'),d.buyer_name,
                     coalesce(json_extract(d.buyer_json,'$.gstin'),''),
                     d.taxable_paise*{SIGN},d.cgst_paise*{SIGN},d.sgst_paise*{SIGN},d.igst_paise*{SIGN},d.payable_paise*{SIGN},d.id
              FROM documents d JOIN document_status s ON s.document_id=d.id
              WHERE d.org_id=?1 AND d.branch_id=?2 AND d.doc_date BETWEEN ?4 AND ?5 AND +d.doc_type IN {SALES}
                AND s.cancelled_ms IS NULL ORDER BY d.doc_date,d.id",
    },
    Def {
        key: "sales-by-product",
        time: Period,
        link: "product",
        columns: &[
            ("item", Text, false),
            ("quantity", Qty, false),
            ("unit", Text, false),
            ("taxable", Money, true),
            ("cost", Money, true),
            ("profit", Money, true),
        ],
        sql: "SELECT p.name,sum(q),p.unit,sum(t),sum(c),sum(t)-sum(c),p.id FROM (
                SELECT i.product_id AS product,i.taxable_paise*{SIGN} AS t,
                  CASE WHEN d.doc_type='credit_note' THEN -i.cost_paise*i.restocked ELSE i.cost_paise END AS c,
                  -- A price change has pieces on its lines, but no goods moved.
                  CASE WHEN d.doc_type IN ('tax_invoice','bill_of_supply') THEN i.qty_e3+i.free_qty_e3
                    WHEN d.doc_type='credit_note' AND EXISTS (SELECT 1 FROM document_links l
                      WHERE l.to_item_id=i.id AND l.relation='returned') THEN -i.qty_e3-i.free_qty_e3 ELSE 0 END AS q
                FROM documents d JOIN document_status s ON s.document_id=d.id JOIN document_items i ON i.document_id=d.id
                WHERE d.org_id=?1 AND d.doc_date BETWEEN ?4 AND ?5 AND +d.doc_type IN {SALES} AND s.cancelled_ms IS NULL)
              JOIN products p ON p.id=product GROUP BY p.id ORDER BY sum(t) DESC",
    },
    Def {
        key: "sales-by-customer",
        time: Period,
        link: "party",
        columns: &[
            ("customer", Label, false),
            ("bills", Count, true),
            ("taxable", Money, true),
            ("total", Money, true),
        ],
        sql: "SELECT coalesce(p.name,'walk-in'),sum(d.doc_type IN ('tax_invoice','bill_of_supply')),
                     sum(d.taxable_paise*{SIGN}),sum(d.payable_paise*{SIGN}),p.id
              FROM documents d JOIN document_status s ON s.document_id=d.id LEFT JOIN parties p ON p.id=d.party_id
              WHERE d.org_id=?1 AND d.doc_date BETWEEN ?4 AND ?5 AND +d.doc_type IN {SALES} AND s.cancelled_ms IS NULL
              GROUP BY d.party_id ORDER BY 4 DESC",
    },
    Def {
        key: "profit-by-bill",
        time: Period,
        link: "bill",
        columns: &[
            DATE,
            ("number", Text, false),
            ("customer", Text, false),
            ("taxable", Money, true),
            ("cost", Money, true),
            ("profit", Money, true),
        ],
        sql: "SELECT day,number,name,t,c,t-c,id FROM (
                SELECT d.doc_date AS day,d.number AS number,d.buyer_name AS name,d.taxable_paise*{SIGN} AS t,
                  (SELECT coalesce(sum(i.cost_paise*i.restocked),0) FROM document_items i WHERE i.document_id=d.id)*{SIGN} AS c,
                  d.id AS id
                FROM documents d JOIN document_status s ON s.document_id=d.id
                WHERE d.org_id=?1 AND d.doc_date BETWEEN ?4 AND ?5 AND +d.doc_type IN {SALES} AND s.cancelled_ms IS NULL)
              ORDER BY day,id",
    },
    Def {
        key: "payments",
        time: Period,
        link: "payment",
        columns: &[
            DATE,
            ("number", Text, false),
            ("party", Label, false),
            ("method", Label, false),
            ("reference", Text, false),
            ("amount", Money, true),
        ],
        sql: "SELECT p.pay_date,p.number,coalesce(c.name,'walk-in'),p.method,p.reference,
                     CASE p.direction WHEN 'in' THEN p.amount_paise ELSE -p.amount_paise END,p.id
              FROM payments p JOIN payment_status s ON s.payment_id=p.id LEFT JOIN parties c ON c.id=p.party_id
              WHERE p.org_id=?1 AND p.pay_date BETWEEN ?4 AND ?5 AND s.cancelled_ms IS NULL ORDER BY p.pay_date,p.id",
    },
    Def {
        key: "dues",
        time: Now,
        link: "party",
        columns: &[
            ("customer", Label, false),
            ("phone", Text, false),
            ("days-0-30", Money, true),
            ("days-31-60", Money, true),
            ("days-61-90", Money, true),
            ("days-over-90", Money, true),
            ("due", Money, true),
            ("advance", Money, true),
        ],
        sql: "SELECT coalesce(p.name,'walk-in'),coalesce(p.phone,''),
                sum(CASE WHEN age<=30 THEN due ELSE 0 END),sum(CASE WHEN age BETWEEN 31 AND 60 THEN due ELSE 0 END),
                sum(CASE WHEN age BETWEEN 61 AND 90 THEN due ELSE 0 END),sum(CASE WHEN age>90 THEN due ELSE 0 END),
                sum(due),sum(adv),p.id
              FROM (
                SELECT d.party_id AS party,CAST(julianday(?6)-julianday(d.doc_date) AS INTEGER) AS age,
                       d.payable_paise-s.paid_paise AS due,0 AS adv
                FROM document_status s CROSS JOIN documents d ON d.id=s.document_id
                WHERE d.org_id=?1 AND s.cancelled_ms IS NULL AND d.payable_paise>s.paid_paise
                  AND d.doc_type IN ('tax_invoice','bill_of_supply','sales_debit_note','opening_due')
                UNION ALL
                SELECT d.party_id,0,0,d.payable_paise-s.paid_paise FROM documents d JOIN document_status s ON s.document_id=d.id
                WHERE d.org_id=?1 AND d.doc_type IN ('credit_note','opening_advance') AND s.cancelled_ms IS NULL
                UNION ALL
                SELECT p.party_id,0,0,p.amount_paise-s.used_paise FROM payment_status s JOIN payments p ON p.id=s.payment_id
                WHERE p.org_id=?1 AND p.direction='in' AND p.side='customer' AND s.cancelled_ms IS NULL AND p.amount_paise>s.used_paise)
              LEFT JOIN parties p ON p.id=party
              GROUP BY party HAVING sum(due)<>0 OR sum(adv)<>0 ORDER BY sum(due) DESC",
    },
];
