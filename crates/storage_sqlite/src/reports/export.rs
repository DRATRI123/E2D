//! Further tables that are only part of "Export my data".
use super::{DATE, Def, Kind::*, Time::*};

pub(super) const DEFS: &[Def] = &[
    Def {
        key: "products",
        time: Now,
        link: "",
        columns: &[
            ("item", Text, false),
            ("name-alt", Text, false),
            ("barcode", Text, false),
            ("hsn", Text, false),
            ("unit", Text, false),
            ("price", Money, false),
            ("mrp", Money, false),
            ("purchase-price", Money, false),
            ("tax-category", Text, false),
            ("quantity", Qty, false),
        ],
        sql: "SELECT p.name,p.name_alt,p.barcode,p.hsn,p.unit,p.selling_price_e4/100,p.mrp_paise,p.purchase_price_e4/100,
                     p.tax_category_code,coalesce(b.qty_e3,0),NULL
              FROM products p LEFT JOIN stock_balances b ON b.product_id=p.id AND b.warehouse_id=?3
              WHERE p.org_id=?1 AND p.archived=0 ORDER BY p.name COLLATE NOCASE",
    },
    Def {
        key: "customers",
        time: Now,
        link: "",
        columns: &[
            ("customer", Text, false),
            ("name-alt", Text, false),
            ("phone", Text, false),
            ("gstin", Text, false),
            ("state", Text, false),
            ("address", Text, false),
        ],
        sql: "SELECT name,name_alt,phone,gstin,coalesce(state_code,''),address,NULL FROM parties
              WHERE org_id=?1 AND archived=0 ORDER BY name COLLATE NOCASE",
    },
    Def {
        key: "documents",
        time: Period,
        link: "",
        columns: &[
            DATE,
            ("number", Text, false),
            ("document", Label, false),
            ("customer", Text, false),
            ("taxable", Money, false),
            ("cgst", Money, false),
            ("sgst", Money, false),
            ("igst", Money, false),
            ("total", Money, false),
            ("paid", Money, false),
            ("cancelled", Label, false),
        ],
        sql: "SELECT d.doc_date,d.number,replace(d.doc_type,'_','-'),d.buyer_name,d.taxable_paise,d.cgst_paise,d.sgst_paise,
                     d.igst_paise,d.payable_paise,s.paid_paise,CASE WHEN s.cancelled_ms IS NULL THEN '' ELSE 'cancelled' END,NULL
              FROM documents d JOIN document_status s ON s.document_id=d.id
              WHERE d.org_id=?1 AND d.doc_date BETWEEN ?4 AND ?5 ORDER BY d.doc_date,d.id",
    },
    Def {
        key: "document-items",
        time: Period,
        link: "",
        columns: &[
            ("number", Text, false),
            ("item", Text, false),
            ("hsn", Text, false),
            ("quantity", Qty, false),
            ("free-quantity", Qty, false),
            ("unit", Text, false),
            ("rate", Money, false),
            ("tax-rate", Rate, false),
            ("taxable", Money, false),
            ("cost", Money, false),
        ],
        sql: "SELECT d.number,i.name,i.hsn,i.qty_e3,i.free_qty_e3,i.unit,i.unit_price_e4/100,i.rate_bp,i.taxable_paise,
                     i.cost_paise,NULL
              FROM documents d JOIN document_items i ON i.document_id=d.id
              WHERE d.org_id=?1 AND d.doc_date BETWEEN ?4 AND ?5 ORDER BY d.doc_date,d.id,i.line_no",
    },
    Def {
        key: "ledger",
        time: Period,
        link: "",
        columns: &[
            DATE,
            ("account", Label, false),
            ("customer", Text, false),
            ("debit", Money, true),
            ("credit", Money, true),
        ],
        sql: "SELECT e.entry_date,{ACCOUNT},coalesce(p.name,''),
                     l.debit_paise,l.credit_paise,NULL
              FROM journal_entries e JOIN journal_lines l ON l.entry_id=e.id JOIN accounts a ON a.id=l.account_id
              LEFT JOIN parties p ON p.id=l.party_id
              WHERE e.org_id=?1 AND e.entry_date BETWEEN ?4 AND ?5 ORDER BY e.entry_date,e.id,l.line_no",
    },
];
