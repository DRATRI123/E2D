//! The planned R3 and R4 tables must fit on top of a real database that already holds bills.
mod common;
use common::*;

#[test]
fn planned_tables_fit_on_a_used_database() {
    let mut x = shop("regular");
    let p = x.product("Neem", 50, 30, 5, "GST5");
    let mut b = x.bill(None, &[(&p, 1, 50)]);
    b.payments = vec![cash(&x.s, 50)];
    x.s.finalize_bill(&b).unwrap();
    let c = x.raw();
    c.execute_batch(include_str!("../../../docs/db/design_r3_r4.sql"))
        .unwrap();
    let broken: i64 = c
        .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(broken, 0);
}
