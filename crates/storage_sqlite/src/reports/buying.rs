//! Purchases and suppliers.
use super::{DATE, Def, Kind::*, Time::*};

pub(super) const DEFS: &[Def] = &[
    Def {
        key: "purchase-register",
        time: Period,
        link: "bill",
        columns: &[
            DATE,
            ("number", Text, false),
            ("supplier-bill", Text, false),
            ("supplier-date", Date, false),
            ("document", Label, false),
            ("supplier", Text, false),
            ("gstin", Text, false),
            ("taxable", Money, true),
            ("cgst", Money, true),
            ("sgst", Money, true),
            ("igst", Money, true),
            ("total", Money, true),
        ],
        sql: "SELECT d.doc_date,d.number,d.ref_number,d.ref_date,replace(d.doc_type,'_','-'),d.buyer_name,d.buyer_gstin,
                     d.taxable_paise*{BACK},d.cgst_paise*{BACK},d.sgst_paise*{BACK},d.igst_paise*{BACK},d.payable_paise*{BACK},d.id
              FROM documents d JOIN document_status s ON s.document_id=d.id
              WHERE d.org_id=?1 AND d.branch_id=?2 AND d.doc_date BETWEEN ?4 AND ?5 AND +d.doc_type IN {BOUGHT}
                AND s.cancelled_ms IS NULL ORDER BY d.doc_date,d.id",
    },
    Def {
        key: "purchases-by-supplier",
        time: Period,
        link: "party",
        columns: &[
            ("supplier", Text, false),
            ("bills", Count, true),
            ("taxable", Money, true),
            ("total", Money, true),
        ],
        sql: "SELECT p.name,sum(d.doc_type='purchase_invoice'),sum(d.taxable_paise*{BACK}),sum(d.payable_paise*{BACK}),p.id
              FROM documents d JOIN document_status s ON s.document_id=d.id JOIN parties p ON p.id=d.party_id
              WHERE d.org_id=?1 AND d.doc_date BETWEEN ?4 AND ?5 AND +d.doc_type IN {BOUGHT} AND s.cancelled_ms IS NULL
              GROUP BY p.id ORDER BY 4 DESC",
    },
    Def {
        key: "purchases-by-product",
        time: Period,
        link: "product",
        columns: &[
            ("item", Text, false),
            ("quantity", Qty, false),
            ("free-quantity", Qty, false),
            ("unit", Text, false),
            ("taxable", Money, true),
        ],
        sql: "SELECT p.name,sum(i.qty_e3*i.unit_base_e3/1000*{BACK}),sum(i.free_qty_e3*i.unit_base_e3/1000*{BACK}),p.unit,
                     sum(i.taxable_paise*{BACK}),p.id
              FROM documents d JOIN document_status s ON s.document_id=d.id JOIN document_items i ON i.document_id=d.id
              JOIN products p ON p.id=i.product_id
              WHERE d.org_id=?1 AND d.doc_date BETWEEN ?4 AND ?5 AND +d.doc_type IN {BOUGHT} AND s.cancelled_ms IS NULL
              GROUP BY p.id ORDER BY 5 DESC",
    },
    Def {
        key: "price-history",
        time: Period,
        link: "product",
        columns: &[
            ("item", Text, false),
            DATE,
            ("supplier", Text, false),
            ("quantity", Qty, false),
            ("unit", Text, false),
            ("rate", Money, false),
        ],
        sql: "SELECT i.name,d.doc_date,d.buyer_name,i.qty_e3,i.unit,(i.unit_price_e4+50)/100,i.product_id
              FROM documents d JOIN document_status s ON s.document_id=d.id JOIN document_items i ON i.document_id=d.id
              WHERE d.org_id=?1 AND d.doc_date BETWEEN ?4 AND ?5 AND +d.doc_type='purchase_invoice' AND s.cancelled_ms IS NULL
              ORDER BY i.name COLLATE NOCASE,d.doc_date DESC,d.id DESC",
    },
    Def {
        key: "supplier-dues",
        time: Now,
        link: "party",
        columns: &[
            ("supplier", Text, false),
            ("phone", Text, false),
            ("days-0-30", Money, true),
            ("days-31-60", Money, true),
            ("days-61-90", Money, true),
            ("days-over-90", Money, true),
            ("to-pay", Money, true),
            ("paid-ahead", Money, true),
        ],
        sql: "SELECT p.name,p.phone,
                sum(CASE WHEN age<=30 THEN due ELSE 0 END),sum(CASE WHEN age BETWEEN 31 AND 60 THEN due ELSE 0 END),
                sum(CASE WHEN age BETWEEN 61 AND 90 THEN due ELSE 0 END),sum(CASE WHEN age>90 THEN due ELSE 0 END),
                sum(due),sum(adv),p.id
              FROM (
                SELECT d.party_id AS party,CAST(julianday(?6)-julianday(coalesce(d.ref_date,d.doc_date)) AS INTEGER) AS age,
                       d.payable_paise-s.paid_paise AS due,0 AS adv
                FROM documents d JOIN document_status s ON s.document_id=d.id
                WHERE d.org_id=?1 AND s.cancelled_ms IS NULL AND d.payable_paise>s.paid_paise
                  AND d.doc_type IN ('purchase_invoice','opening_payable')
                UNION ALL
                SELECT d.party_id,0,0,d.payable_paise-s.paid_paise FROM documents d JOIN document_status s ON s.document_id=d.id
                WHERE d.org_id=?1 AND d.doc_type IN ('purchase_return','opening_paid_ahead') AND s.cancelled_ms IS NULL
                UNION ALL
                SELECT p.party_id,0,0,p.amount_paise-s.used_paise FROM payment_status s JOIN payments p ON p.id=s.payment_id
                WHERE p.org_id=?1 AND p.direction='out' AND p.side='supplier' AND s.cancelled_ms IS NULL AND p.amount_paise>s.used_paise)
              JOIN parties p ON p.id=party
              GROUP BY party HAVING sum(due)<>0 OR sum(adv)<>0 ORDER BY sum(due) DESC",
    },
    Def {
        key: "open-orders",
        time: Now,
        link: "bill",
        columns: &[
            DATE,
            ("number", Text, false),
            ("supplier", Text, false),
            ("item", Text, false),
            ("ordered", Qty, false),
            ("received", Qty, false),
            ("left", Qty, false),
            ("unit", Text, false),
        ],
        sql: "SELECT day,number,name,item,q,got,q-got,unit,id FROM (
                SELECT d.doc_date AS day,d.number AS number,d.buyer_name AS name,i.name AS item,i.qty_e3+i.free_qty_e3 AS q,
                  (SELECT coalesce(sum(l.qty_e3),0) FROM document_links l JOIN document_items t ON t.id=l.to_item_id
                   JOIN document_status ts ON ts.document_id=t.document_id
                   WHERE l.from_item_id=i.id AND l.relation='converted' AND ts.cancelled_ms IS NULL) AS got,i.unit AS unit,d.id AS id
                FROM documents d JOIN document_status s ON s.document_id=d.id JOIN document_items i ON i.document_id=d.id
                WHERE d.org_id=?1 AND d.doc_type='purchase_order' AND s.cancelled_ms IS NULL AND s.closed_ms IS NULL)
              WHERE q>got ORDER BY day,id",
    },
    Def {
        key: "supplier-delivery",
        time: Period,
        link: "party",
        columns: &[
            ("supplier", Text, false),
            ("receipts", Count, true),
            ("days-to-arrive", Count, false),
            ("received", Qty, false),
            ("short", Qty, false),
            ("damaged", Qty, false),
        ],
        sql: "SELECT p.name,count(DISTINCT d.id),
                CAST(avg((SELECT julianday(d.doc_date)-julianday(o.doc_date) FROM documents o WHERE o.id=d.source_document_id))+0.5 AS INTEGER),
                sum(i.qty_e3+i.free_qty_e3),coalesce(sum(f.short_e3),0),coalesce(sum(f.damaged_e3),0),p.id
              FROM documents d JOIN document_status s ON s.document_id=d.id JOIN document_items i ON i.document_id=d.id
              LEFT JOIN receipt_faults f ON f.item_id=i.id JOIN parties p ON p.id=d.party_id
              WHERE d.org_id=?1 AND d.doc_date BETWEEN ?4 AND ?5 AND +d.doc_type='goods_receipt' AND s.cancelled_ms IS NULL
              GROUP BY p.id ORDER BY p.name COLLATE NOCASE",
    },
];
