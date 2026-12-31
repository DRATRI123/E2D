//! Stock.
use super::{DATE, Def, Kind::*, Time::*};

pub(super) const DEFS: &[Def] = &[
    Def {
        key: "stock",
        time: Now,
        link: "product",
        columns: &[
            ("item", Text, false),
            ("quantity", Qty, false),
            ("unit", Text, false),
            ("reserved", Qty, false),
            ("stock-value", Money, true),
        ],
        sql: "SELECT p.name,coalesce(b.qty_e3,0),p.unit,
                (SELECT coalesce(sum(r.qty_e3),0) FROM reservations r WHERE r.product_id=p.id AND r.warehouse_id=?3),
                coalesce(b.value_paise,0),p.id
              FROM products p LEFT JOIN stock_balances b ON b.product_id=p.id AND b.warehouse_id=?3
              WHERE p.org_id=?1 AND p.track_stock=1 AND (p.archived=0 OR b.qty_e3<>0 OR b.value_paise<>0)
              ORDER BY p.name COLLATE NOCASE",
    },
    Def {
        key: "low-stock",
        time: Now,
        link: "product",
        columns: &[
            ("item", Text, false),
            ("quantity", Qty, false),
            ("low-limit", Qty, false),
            ("unit", Text, false),
        ],
        sql: "SELECT p.name,coalesce(b.qty_e3,0),p.low_stock_e3,p.unit,p.id
              FROM products p LEFT JOIN stock_balances b ON b.product_id=p.id AND b.warehouse_id=?3
              WHERE p.org_id=?1 AND p.track_stock=1 AND p.archived=0 AND coalesce(b.qty_e3,0)<=p.low_stock_e3
              ORDER BY p.name COLLATE NOCASE",
    },
    Def {
        key: "stock-movement",
        time: Period,
        link: "product",
        columns: &[
            ("item", Text, false),
            ("opening", Qty, false),
            ("stock-in", Qty, false),
            ("stock-out", Qty, false),
            ("closing", Qty, false),
            ("unit", Text, false),
        ],
        sql: "SELECT p.name,o,i,u,o+i-u,p.unit,p.id FROM (
                SELECT m.product_id AS product,
                  sum(CASE WHEN {MOVED}<?4 THEN m.qty_e3 ELSE 0 END) AS o,
                  sum(CASE WHEN {MOVED}>=?4 AND m.qty_e3>0 THEN m.qty_e3 ELSE 0 END) AS i,
                  sum(CASE WHEN {MOVED}>=?4 AND m.qty_e3<0 THEN -m.qty_e3 ELSE 0 END) AS u
                FROM inventory_movements m WHERE m.warehouse_id=?3 AND {MOVED}<=?5 GROUP BY m.product_id)
              JOIN products p ON p.id=product WHERE o<>0 OR i<>0 OR u<>0 ORDER BY p.name COLLATE NOCASE",
    },
    Def {
        key: "stock-by-batch",
        time: Now,
        link: "product",
        columns: &[
            ("item", Text, false),
            ("batch", Text, false),
            ("expiry", Date, false),
            ("quantity", Qty, false),
            ("unit", Text, false),
            ("mrp", Money, false),
            ("note", Label, false),
        ],
        sql: "SELECT p.name,b.batch_no,b.expires_on,k.qty_e3,p.unit,b.mrp_paise,
                CASE WHEN b.blocked=1 THEN 'stopped' WHEN b.expires_on<?6 THEN 'expired' ELSE '' END,p.id
              FROM batch_balances k JOIN batches b ON b.id=k.batch_id JOIN products p ON p.id=b.product_id
              WHERE k.warehouse_id=?3 AND k.qty_e3<>0 AND b.org_id=?1
              ORDER BY p.name COLLATE NOCASE,coalesce(b.expires_on,'9999'),b.batch_no",
    },
    Def {
        key: "expiry",
        time: Now,
        link: "product",
        columns: &[
            ("expiry", Date, false),
            ("days-left", Count, false),
            ("item", Text, false),
            ("batch", Text, false),
            ("quantity", Qty, false),
            ("unit", Text, false),
            ("stock-value", Money, true),
        ],
        sql: "SELECT b.expires_on,CAST(julianday(b.expires_on)-julianday(?6) AS INTEGER),p.name,b.batch_no,k.qty_e3,p.unit,
                coalesce(CASE WHEN s.qty_e3>0 THEN s.value_paise*k.qty_e3/s.qty_e3 END,0),p.id
              FROM batch_balances k JOIN batches b ON b.id=k.batch_id JOIN products p ON p.id=b.product_id
              LEFT JOIN stock_balances s ON s.product_id=p.id AND s.warehouse_id=k.warehouse_id
              WHERE k.warehouse_id=?3 AND k.qty_e3>0 AND b.org_id=?1 AND b.expires_on<=date(?6,'+90 days')
              ORDER BY b.expires_on,p.name COLLATE NOCASE",
    },
    Def {
        key: "reorder",
        time: Now,
        link: "product",
        columns: &[
            ("item", Text, false),
            ("quantity", Qty, false),
            ("reserved", Qty, false),
            ("incoming", Qty, false),
            ("low-limit", Qty, false),
            ("to-order", Qty, false),
            ("unit", Text, false),
            ("supplier", Text, false),
        ],
        // Orders and purchases are read once, not again for each product.
        sql: "WITH ordered AS MATERIALIZED (
                SELECT i.product_id AS product,sum((i.qty_e3+i.free_qty_e3-(SELECT coalesce(sum(l.qty_e3),0) FROM document_links l
                    JOIN document_items t ON t.id=l.to_item_id JOIN document_status ts ON ts.document_id=t.document_id
                    WHERE l.from_item_id=i.id AND l.relation='converted' AND ts.cancelled_ms IS NULL))*i.unit_base_e3/1000) AS qty
                FROM documents d JOIN document_status s ON s.document_id=d.id JOIN document_items i ON i.document_id=d.id
                WHERE d.org_id=?1 AND d.doc_type='purchase_order' AND d.branch_id=?2 AND s.cancelled_ms IS NULL AND s.closed_ms IS NULL
                GROUP BY 1),
              bought AS MATERIALIZED (
                SELECT i.product_id AS product,max(d.id),d.buyer_name AS supplier
                FROM documents d JOIN document_items i ON i.document_id=d.id
                WHERE d.org_id=?1 AND d.doc_type='purchase_invoice' GROUP BY 1)
              SELECT name,have,held,coming,least,max(coalesce(most,least*2)-(have-held+coming),1000),unit,
                coalesce((SELECT supplier FROM bought WHERE bought.product=x.product),''),product FROM (
                SELECT p.id AS product,p.name AS name,p.unit AS unit,coalesce(b.qty_e3,0) AS have,
                  (SELECT coalesce(sum(r.qty_e3),0) FROM reservations r WHERE r.product_id=p.id AND r.warehouse_id=?3) AS held,
                  coalesce((SELECT qty FROM ordered WHERE ordered.product=p.id),0) AS coming,
                  coalesce(nullif(k.min_e3,0),p.low_stock_e3) AS least,k.max_e3 AS most
                FROM products p LEFT JOIN stock_balances b ON b.product_id=p.id AND b.warehouse_id=?3
                LEFT JOIN stock_levels k ON k.product_id=p.id AND k.warehouse_id=?3
                WHERE p.org_id=?1 AND p.track_stock=1 AND p.archived=0) x
              WHERE have-held+coming<=least ORDER BY name COLLATE NOCASE",
    },
    Def {
        key: "stock-speed",
        time: Period,
        link: "product",
        columns: &[
            ("item", Text, false),
            ("sold", Qty, false),
            ("quantity", Qty, false),
            ("unit", Text, false),
            ("days-of-stock", Count, false),
        ],
        sql: "SELECT p.name,coalesce(sold,0),coalesce(b.qty_e3,0),p.unit,
                CASE WHEN sold>0 THEN max(coalesce(b.qty_e3,0),0)*(CAST(julianday(?5)-julianday(?4) AS INTEGER)+1)/sold END,p.id
              FROM products p LEFT JOIN stock_balances b ON b.product_id=p.id AND b.warehouse_id=?3
              LEFT JOIN (SELECT m.product_id AS product,-sum(m.qty_e3) AS sold FROM inventory_movements m
                WHERE m.warehouse_id=?3 AND {MOVED} BETWEEN ?4 AND ?5
                  AND m.kind IN ('sale','sale_cancel','sales_return','return_cancel','challan_out','challan_cancel','challan_back')
                GROUP BY m.product_id) ON product=p.id
              WHERE p.org_id=?1 AND p.track_stock=1 AND p.archived=0 ORDER BY 2 DESC,p.name COLLATE NOCASE",
    },
    Def {
        key: "dead-stock",
        time: Now,
        link: "product",
        columns: &[
            ("item", Text, false),
            ("quantity", Qty, false),
            ("unit", Text, false),
            ("stock-value", Money, true),
            ("last-sale", Date, false),
        ],
        sql: "SELECT name,have,unit,worth,last,product FROM (
                SELECT p.name AS name,b.qty_e3 AS have,p.unit AS unit,b.value_paise AS worth,p.id AS product,
                  (SELECT max({MOVED}) FROM inventory_movements m WHERE m.product_id=p.id AND m.kind IN ('sale','challan_out')) AS last,
                  (SELECT min({MOVED}) FROM inventory_movements m WHERE m.product_id=p.id) AS first
                FROM stock_balances b JOIN products p ON p.id=b.product_id
                WHERE b.warehouse_id=?3 AND b.qty_e3>0 AND p.org_id=?1)
              WHERE coalesce(last,first)<date(?6,'-90 days') ORDER BY worth DESC",
    },
    Def {
        key: "stock-by-place",
        time: Now,
        link: "product",
        columns: &[
            ("item", Text, false),
            ("place", Text, false),
            ("quantity", Qty, false),
            ("unit", Text, false),
            ("stock-value", Money, true),
        ],
        sql: "SELECT p.name,r.name||' / '||w.name,b.qty_e3,p.unit,b.value_paise,p.id
              FROM stock_balances b JOIN products p ON p.id=b.product_id JOIN warehouses w ON w.id=b.warehouse_id
              JOIN branches r ON r.id=w.branch_id
              WHERE p.org_id=?1 AND (b.qty_e3<>0 OR b.value_paise<>0) ORDER BY p.name COLLATE NOCASE,2",
    },
    Def {
        key: "stock-loss",
        time: Period,
        link: "product",
        columns: &[
            DATE,
            ("item", Text, false),
            ("cause", Label, false),
            ("quantity", Qty, false),
            ("unit", Text, false),
            ("stock-value", Money, true),
            ("reason", Text, false),
        ],
        sql: "SELECT {MOVED},p.name,'stock-'||replace(m.kind,'_','-'),m.qty_e3,p.unit,m.value_paise,m.reason,p.id
              FROM inventory_movements m JOIN products p ON p.id=m.product_id
              WHERE m.warehouse_id=?3 AND {MOVED} BETWEEN ?4 AND ?5
                AND m.kind IN ('adjustment','count','damage','expiry','sample','own_use','drying') ORDER BY m.id",
    },
];
