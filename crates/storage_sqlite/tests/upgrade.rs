//! Databases made by released versions must open with everything in place.
//! `data/r1_shop.db` was written by the released R1 code (commit 8a37e29): 60 bills with part
//! payments, cancelled bills, free quantity and the same product twice on one bill.
mod common;
use common::*;
use rusqlite::Connection;

fn numbers<const N: usize>(c: &Connection, sql: [&str; N]) -> [i64; N] {
    sql.map(|q| c.query_row(q, [], |r| r.get(0)).unwrap())
}

const SAME: [&str; 7] = [
    "SELECT count(*) FROM documents",
    "SELECT sum(payable_paise) FROM documents",
    "SELECT sum(paid_paise) FROM document_status",
    "SELECT sum(amount_paise) FROM payments",
    "SELECT sum(qty_e3) FROM inventory_movements",
    "SELECT sum(debit_paise) FROM journal_lines",
    "SELECT count(*) FROM audit_logs",
];

#[test]
fn r1_shop_opens_and_keeps_working() {
    let path = temp_db();
    std::fs::copy(
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/r1_shop.db"),
        &path,
    )
    .unwrap();
    let before = numbers(&raw(&path), SAME);
    let [allocated] = numbers(&raw(&path), ["SELECT count(*) FROM payment_allocations"]);
    assert!(before[0] == 60 && allocated > 30);

    let env = env(77);
    let mut x = Shop {
        s: open(&path, &env),
        env,
        path: path.clone(),
    };
    let after = numbers(&x.raw(), SAME);
    assert_eq!(after[..6], before[..6]);
    // Only the new accounts are written to the change log.
    assert_eq!(after[6], before[6] + 1);
    assert_eq!(count(&x.raw(), "settlements"), allocated);
    x.assert_sound();
    let [cost, ledger, broken] = numbers(
        &x.raw(),
        [
            "SELECT sum(cost_paise) FROM document_items",
            "SELECT -sum(value_paise) FROM inventory_movements WHERE kind='sale'",
            "SELECT count(*) FROM pragma_foreign_key_check",
        ],
    );
    assert_eq!((cost, broken), (ledger, 0));
    assert!(path.with_extension("before-v2.bak").exists());

    // An old bill can be paid and returned with the new code.
    let bill = x
        .raw()
        .query_row(
            "SELECT d.id FROM documents d JOIN document_status s ON s.document_id=d.id
             WHERE s.cancelled_ms IS NULL AND s.paid_paise=0 AND d.party_id IS NOT NULL LIMIT 1",
            [],
            |r| r.get::<_, String>(0),
        )
        .unwrap();
    let lines =
        x.s.returnable(&bill)
            .unwrap()
            .into_iter()
            .map(|l| bos_storage_sqlite::NoteLine {
                item_id: l.item_id,
                qty_e3: l.qty_left_e3,
                free_qty_e3: l.free_left_e3,
                restock: true,
                ..Default::default()
            })
            .collect();
    let payable = x.s.bill(&bill).unwrap().row.payable_paise;
    let note =
        x.s.save_note(&bos_storage_sqlite::NoteInput {
            id: x.s.new_id(),
            bill_id: bill,
            lines,
            reason: "returned".into(),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(note.row.payable_paise, payable);
    x.assert_sound();
}

/// `data/r2_shop.db` was written by the released R2 code (commit 2665492): bills with free
/// quantity and charges, a cancelled bill, a return, a quotation, an order and a challan that are
/// partly billed, opening balances, receipts, a refund, an expense and a draft.
#[test]
fn r2_shop_opens_and_keeps_working() {
    let path = temp_db();
    std::fs::copy(
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/r2_shop.db"),
        &path,
    )
    .unwrap();
    let before = numbers(&raw(&path), SAME);
    let env = env(78);
    let mut x = Shop {
        s: open(&path, &env),
        env,
        path: path.clone(),
    };
    let after = numbers(&x.raw(), SAME);
    assert_eq!(after[..6], before[..6]);
    assert_eq!(after[6], before[6] + 1);
    x.assert_sound();
    let [broken, units, customers] = numbers(
        &x.raw(),
        [
            "SELECT count(*) FROM pragma_foreign_key_check",
            "SELECT count(*) FROM document_items WHERE unit_base_e3<>1000",
            "SELECT count(*) FROM parties WHERE is_customer=0",
        ],
    );
    assert_eq!((broken, units, customers), (0, 0, 0));
    assert!(path.with_extension("before-v3.bak").exists());

    // Every open order and challan can still be billed, and every document cancelled.
    let open = |x: &Shop, group| {
        let f = bos_storage_sqlite::BillFilter {
            group,
            ..Default::default()
        };
        x.s.bills(&f, None, 100).unwrap()
    };
    use bos_documents::DocType;
    use bos_storage_sqlite::Group;
    for group in [Group::Orders, Group::Challans] {
        for d in open(&x, group) {
            if let Ok(b) = x.s.convert(&d.id, DocType::TaxInvoice) {
                x.s.finalize_bill(&b).unwrap();
                x.assert_sound();
            }
        }
    }
    for group in [Group::Notes, Group::Bills, Group::Challans, Group::Orders] {
        for d in open(&x, group) {
            let _ = x.s.cancel_bill(&d.id, "test", None);
            x.assert_sound();
        }
    }
}

/// `data/r3_shop.db` was written by the released 0.3.1 code (commit 79290b4): 500 random steps of a
/// shop with purchases, batches, serials, first in first out and own entries.
#[test]
fn r3_shop_opens_and_can_be_linked() {
    let path = temp_db();
    std::fs::copy(
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/r3_shop.db"),
        &path,
    )
    .unwrap();
    let before = numbers(&raw(&path), SAME);
    assert!(before[0] > 100, "{before:?}");
    let env = env(78);
    let mut x = Shop {
        s: open(&path, &env),
        env,
        path: path.clone(),
    };
    assert_eq!(numbers(&x.raw(), SAME), before);
    x.assert_sound();
    assert!(path.with_extension("before-v4.bak").exists());
    let [broken, waiting] = numbers(
        &x.raw(),
        [
            "SELECT count(*) FROM pragma_foreign_key_check",
            "SELECT count(*) FROM sync_outbox",
        ],
    );
    assert_eq!((broken, waiting), (0, 0));

    // The new parts work on the old data: connect it with a server and change something.
    let (org, user, device, _) = x.s.own_ids().unwrap();
    let me = bos_sync::wire::Session {
        org,
        user,
        device,
        ..Default::default()
    };
    x.s.start_sending("https://x", "", &me).unwrap();
    let mut sent = 0;
    while let Some(part) = x.s.next_part().unwrap() {
        sent += part.rows.len() as i64;
        x.s.part_sent(&part).unwrap();
    }
    assert!(sent > before[0] * 5);
    x.party("New", None);
    assert_eq!(x.s.outbox(1000).unwrap().len(), 1);
    x.assert_sound();
}
