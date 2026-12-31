//! GST.
use super::{Def, Kind::*, Time::*};

pub(super) const DEFS: &[Def] = &[
    Def {
        key: "gst-rates",
        time: Period,
        link: "",
        columns: &[
            ("tax-rate", Rate, false),
            ("taxable", Money, true),
            ("cgst", Money, true),
            ("sgst", Money, true),
            ("igst", Money, true),
            ("tax", Money, true),
        ],
        sql: "SELECT r,sum(t),sum(c),sum(g),sum(i),sum(c+g+i),NULL FROM (
                SELECT x.rate_bp AS r,x.taxable_paise*{SIGN} AS t,x.cgst_paise*{SIGN} AS c,x.sgst_paise*{SIGN} AS g,
                       x.igst_paise*{SIGN} AS i
                FROM documents d JOIN document_status s ON s.document_id=d.id JOIN document_items x ON x.document_id=d.id
                WHERE d.org_id=?1 AND d.branch_id=?2 AND d.doc_date BETWEEN ?4 AND ?5 AND +d.doc_type IN {SALES}
                  AND s.cancelled_ms IS NULL
                UNION ALL
                SELECT x.rate_bp,x.taxable_paise*{SIGN},x.cgst_paise*{SIGN},x.sgst_paise*{SIGN},x.igst_paise*{SIGN}
                FROM documents d JOIN document_status s ON s.document_id=d.id JOIN document_charges x ON x.document_id=d.id
                WHERE d.org_id=?1 AND d.branch_id=?2 AND d.doc_date BETWEEN ?4 AND ?5 AND +d.doc_type IN {SALES}
                  AND s.cancelled_ms IS NULL)
              GROUP BY r ORDER BY r",
    },
    Def {
        // Under reverse charge the supplier's bill has no tax; the own paper beside it has.
        key: "gst-inward",
        time: Period,
        link: "",
        columns: &[
            ("tax-rate", Rate, false),
            ("taxable", Money, true),
            ("cgst", Money, true),
            ("sgst", Money, true),
            ("igst", Money, true),
            ("tax", Money, true),
            ("credit", Money, true),
        ],
        sql: "SELECT r,sum(n*t),sum(n*c),sum(n*g),sum(n*i),sum(n*(c+g+i)),sum(n*k*(c+g+i)),NULL FROM (
                SELECT x.rate_bp AS r,CASE d.doc_type WHEN 'purchase_return' THEN -1 ELSE 1 END AS n,d.credit_claimed AS k,
                       x.taxable_paise AS t,x.cgst_paise AS c,x.sgst_paise AS g,x.igst_paise AS i
                FROM documents d JOIN document_status s ON s.document_id=d.id
                JOIN (SELECT document_id,rate_bp,taxable_paise,cgst_paise,sgst_paise,igst_paise FROM document_items
                      UNION ALL SELECT document_id,rate_bp,taxable_paise,cgst_paise,sgst_paise,igst_paise FROM document_charges) x
                  ON x.document_id=d.id
                WHERE d.org_id=?1 AND d.branch_id=?2 AND d.doc_date BETWEEN ?4 AND ?5 AND s.cancelled_ms IS NULL
                  AND (d.doc_type IN ('self_invoice','reverse_charge')
                       OR (d.reverse_charge=0 AND d.doc_type IN ('purchase_invoice','purchase_return'))))
              GROUP BY r ORDER BY r",
    },
    Def {
        key: "hsn",
        time: Period,
        link: "",
        columns: &[
            ("hsn", Text, false),
            ("unit", Text, false),
            ("tax-rate", Rate, false),
            ("quantity", Qty, false),
            ("taxable", Money, true),
            ("cgst", Money, true),
            ("sgst", Money, true),
            ("igst", Money, true),
        ],
        sql: "SELECT i.hsn,i.unit,i.rate_bp,
                sum(CASE WHEN d.doc_type IN ('tax_invoice','bill_of_supply') THEN i.qty_e3
                    WHEN d.doc_type='credit_note' AND EXISTS (SELECT 1 FROM document_links l
                      WHERE l.to_item_id=i.id AND l.relation='returned') THEN -i.qty_e3 ELSE 0 END),
                sum(i.taxable_paise*{SIGN}),sum(i.cgst_paise*{SIGN}),sum(i.sgst_paise*{SIGN}),sum(i.igst_paise*{SIGN}),NULL
              FROM documents d JOIN document_status s ON s.document_id=d.id JOIN document_items i ON i.document_id=d.id
              WHERE d.org_id=?1 AND d.branch_id=?2 AND d.doc_date BETWEEN ?4 AND ?5 AND +d.doc_type IN {SALES}
                AND s.cancelled_ms IS NULL GROUP BY 1,2,3 ORDER BY 1,2,3",
    },
];
