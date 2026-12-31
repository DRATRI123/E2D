//! Medicine shops. The register holds health data: every opening is written down.
use super::{Def, Kind::*, Time::*};

pub(super) const REGISTER: &str = "h1-register";

pub(super) const DEFS: &[Def] = &[
    Def {
        // Drugs Rules, rule 65: kept apart, at the time of the supply.
        key: REGISTER,
        time: Period,
        link: "document",
        columns: &[
            super::DATE,
            ("number", Text, false),
            ("patient", Text, false),
            ("doctor", Text, false),
            ("doctor-address", Text, false),
            ("item", Text, false),
            ("batch", Text, false),
            ("quantity", Qty, false),
            ("unit", Text, false),
        ],
        // The schedule is read from the product as it is now, like the rest of the pack.
        sql: "SELECT d.doc_date,d.number,r.patient,r.prescriber||CASE r.prescriber_reg_no WHEN '' THEN '' ELSE ' ('||r.prescriber_reg_no||')' END,
                replace(r.prescriber_address,char(10),', '),i.name,
                coalesce((SELECT group_concat(batch_no,', ') FROM item_batches b WHERE b.item_id=i.id),''),
                i.qty_e3+i.free_qty_e3-coalesce((SELECT sum(l.qty_e3) FROM document_links l JOIN document_items x ON x.id=l.to_item_id
                  JOIN document_status z ON z.document_id=x.document_id
                  WHERE l.from_item_id=i.id AND l.relation='returned' AND z.cancelled_ms IS NULL),0),i.unit,d.id
              FROM prescriptions r JOIN documents d ON d.id=r.document_id JOIN document_status s ON s.document_id=d.id
              JOIN document_items i ON i.document_id=d.id JOIN medicine_details m ON m.product_id=i.product_id AND m.schedule='H1'
              WHERE d.org_id=?1 AND d.branch_id=?2 AND d.doc_date BETWEEN ?4 AND ?5 AND s.cancelled_ms IS NULL
              ORDER BY d.doc_date,d.id,i.line_no",
    },
    Def {
        key: "expiry-return",
        time: Now,
        link: "document",
        columns: &[
            ("supplier", Text, false),
            ("supplier-bill", Text, false),
            ("item", Text, false),
            ("batch", Text, false),
            ("expiry", Date, false),
            ("quantity", Qty, false),
            ("unit", Text, false),
        ],
        // Goods of the next 90 days and expired ones, with the bill they came on.
        sql: "SELECT coalesce(d.buyer_name,''),coalesce(d.ref_number,''),p.name,b.batch_no,b.expires_on,k.qty_e3,p.unit,d.id
              FROM batch_balances k JOIN batches b ON b.id=k.batch_id JOIN products p ON p.id=b.product_id
              LEFT JOIN documents d ON d.id=(SELECT x.document_id FROM item_batches t JOIN document_items x ON x.id=t.item_id
                JOIN documents o ON o.id=x.document_id JOIN document_status s ON s.document_id=o.id
                WHERE t.batch_id=b.id AND o.doc_type='purchase_invoice' AND s.cancelled_ms IS NULL ORDER BY o.doc_date DESC,o.id DESC LIMIT 1)
              WHERE k.warehouse_id=?3 AND k.qty_e3>0 AND b.org_id=?1 AND b.expires_on<=date(?6,'+90 days')
              ORDER BY 1 COLLATE NOCASE,b.expires_on,p.name COLLATE NOCASE",
    },
];
