//! Scenario 12 of the spec for a whole shop: buying, batches, serials, store rooms, counting, sales and own entries.
//! After thousands of random actions the books, the stock and the reports still agree.
mod common;
use bos_documents::DocType;
use bos_domain::{Discount, RateBp};
use bos_storage_sqlite::*;
use common::*;
use std::collections::BTreeMap;

struct World {
    x: Shop,
    seed: u64,
    products: Vec<String>,
    customers: Vec<String>,
    suppliers: Vec<String>,
    rooms: Vec<String>,
    papers: Vec<String>,
    moneys: Vec<String>,
    vouchers: Vec<String>,
    serial: i64,
}

impl World {
    fn new(seed: u64, costing: Costing) -> Self {
        let mut x = shop("regular");
        x.s.set_costing(costing).unwrap();
        let mut products = vec![];
        for (i, tracking) in ["none", "none", "batch", "expiry", "expiry", "serial"]
            .into_iter()
            .enumerate()
        {
            let tax = ["GST5", "GST18", "EXEMPT"][i % 3];
            let p = x.product(&format!("P{i}"), 60 + i as i64 * 37, 0, 0, tax);
            x.change(&p, |p| p.tracking = tracking.into()).unwrap();
            products.push(p);
        }
        let customers = vec![x.party("C1", Some("24")), x.party("C2", Some("27"))];
        let suppliers = vec![
            x.supplier("S1", "24AAACC1206D1ZM", None),
            x.supplier("S2", "27AAPFU0939F1ZV", None),
            x.supplier("S3", "", Some("24")),
        ];
        let godown = x.s.new_id();
        x.s.save_warehouse(&godown, "Godown").unwrap();
        let rooms =
            x.s.warehouses()
                .unwrap()
                .into_iter()
                .map(|w| w.id)
                .collect();
        Self {
            x,
            seed,
            products,
            customers,
            suppliers,
            rooms,
            papers: vec![],
            moneys: vec![],
            vouchers: vec![],
            serial: 0,
        }
    }

    fn r(&mut self, n: i64) -> i64 {
        self.seed = self
            .seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.seed >> 33) as i64) % n
    }

    fn any(&mut self, of: fn(&Self) -> &Vec<String>) -> Option<String> {
        let n = of(self).len() as i64;
        if n == 0 {
            return None;
        }
        let i = self.r(n) as usize;
        Some(of(self)[i].clone())
    }

    fn pay(&mut self, paise: i64) -> PaymentInput {
        PaymentInput {
            method: ["cash", "upi", "bank", "cheque"][self.r(4) as usize].into(),
            amount_paise: paise,
            ..cash(&self.x.s, 0)
        }
    }

    fn new_batch(&mut self, product: usize) -> BatchInput {
        let n = self.r(6);
        BatchInput {
            batch_no: if (2..5).contains(&product) {
                format!("B{n}")
            } else {
                String::new()
            },
            // Some are too old to sell already.
            expires_on: (3..5)
                .contains(&product)
                .then(|| day(&format!("20{}-01-31", 26 + n))),
            ..Default::default()
        }
    }

    fn new_serials(&mut self, product: usize, qty: i64) -> Vec<String> {
        if product != 5 {
            return vec![];
        }
        (0..qty)
            .map(|_| {
                self.serial += 1;
                format!("SN{}", self.serial)
            })
            .collect()
    }

    /// Serial numbers that are in stock, or none if there are too few.
    fn own_serials(&mut self, product: usize, qty: i64) -> Vec<String> {
        if product != 5 {
            return vec![];
        }
        let all = self.x.s.serials(&self.products[5]).unwrap();
        all.into_iter().take(qty as usize).collect()
    }

    fn buy(&mut self) -> Result<()> {
        let sup = self.any(|w| &w.suppliers).unwrap();
        let number = format!("N{}", self.r(1 << 30));
        let mut b = self.x.buy(&sup, &number, &[]);
        b.doc_type = [
            DocType::PurchaseOrder,
            DocType::GoodsReceipt,
            DocType::PurchaseInvoice,
            DocType::PurchaseInvoice,
        ][self.r(4) as usize];
        for _ in 0..1 + self.r(3) {
            let p = self.r(6) as usize;
            let qty = 1 + self.r(12);
            b.lines.push(PurchaseLine {
                product_id: self.products[p].clone(),
                qty_e3: qty * 1000,
                unit_price_e4: 1 + self.r(900_000),
                discount: Discount::Percent(RateBp(self.r(3) * 500)),
                batch: self.new_batch(p),
                serials: self.new_serials(p, qty),
                ..Default::default()
            });
        }
        if self.r(3) == 0 {
            b.charges.push(ChargeLine {
                name: "Freight".into(),
                amount_paise: 1 + self.r(20_000),
                ..Default::default()
            });
        }
        b.without_tax = self.r(8) == 0;
        b.claim_credit = self.r(4) > 0;
        b.reverse_charge = self.r(8) == 0;
        if b.doc_type == DocType::PurchaseInvoice && self.r(3) == 0 {
            let paise = 1 + self.r(50_000);
            b.payments = vec![self.pay(paise)];
        }
        let id = b.id.clone();
        self.x.s.save_purchase(&b)?;
        self.papers.push(id);
        Ok(())
    }

    fn sell(&mut self) -> Result<()> {
        let customer = self.any(|w| &w.customers).filter(|_| true);
        let mut b = self.x.bill(customer.as_deref(), &[]);
        b.doc_type = [
            DocType::TaxInvoice,
            DocType::TaxInvoice,
            DocType::DeliveryChallan,
        ][self.r(3) as usize];
        for _ in 0..1 + self.r(2) {
            let p = self.r(6) as usize;
            let qty = 1 + self.r(5);
            let price = 1 + self.r(200);
            let product = self.products[p].clone();
            let mut l = self
                .x
                .bill(None, &[(product.as_str(), qty, price)])
                .lines
                .remove(0);
            l.serials = self.own_serials(p, qty);
            b.lines.push(l);
        }
        let id = b.id.clone();
        self.x.s.finalize_bill(&b)?;
        self.papers.push(id);
        Ok(())
    }

    fn give_back(&mut self) -> Result<()> {
        let Some(bill) = self.any(|w| &w.papers) else {
            return Ok(());
        };
        let lines = self.x.s.returnable(&bill)?;
        let l = &lines[self.r(lines.len() as i64) as usize];
        let kind = [NoteKind::Return, NoteKind::Return, NoteKind::PriceCut][self.r(3) as usize];
        let n = NoteInput {
            id: self.x.s.new_id(),
            bill_id: bill,
            kind,
            lines: vec![NoteLine {
                item_id: l.item_id.clone(),
                qty_e3: (1 + self.r(l.qty_left_e3.max(1_000) / 1_000)) * 1_000,
                change_e4: 1 + self.r(50_000),
                restock: self.r(4) > 0,
                ..Default::default()
            }],
            reason: "random".into(),
            ..Default::default()
        };
        let id = n.id.clone();
        self.x.s.save_note(&n)?;
        self.papers.push(id);
        Ok(())
    }

    fn money(&mut self) -> Result<()> {
        let paise = 1 + self.r(80_000);
        let payment = self.pay(paise);
        let id = payment.id.clone();
        let side = if self.r(3) == 0 {
            Side::Customer
        } else {
            Side::Supplier
        };
        let party = match side {
            Side::Customer => self.any(|w| &w.customers),
            Side::Supplier => self.any(|w| &w.suppliers),
        }
        .unwrap();
        if self.r(4) == 0 {
            self.x.s.refund(side, &party, &payment, "")?;
        } else {
            let oldest_first = self.r(3) > 0;
            self.x.s.receive_payment(&ReceiptInput {
                side,
                payment,
                party_id: party,
                oldest_first,
                ..Default::default()
            })?;
        }
        self.moneys.push(id);
        Ok(())
    }

    fn shelf(&mut self) -> Result<()> {
        let p = self.r(6) as usize;
        let product = self.products[p].clone();
        let qty = 1 + self.r(4);
        match self.r(5) {
            0 => {
                let add = self.r(3) == 0;
                let c = StockChange {
                    product_id: product,
                    change_e3: if add { qty } else { -qty } * 1000,
                    why: if add {
                        StockReason::Correction
                    } else {
                        [
                            StockReason::Damage,
                            StockReason::Expiry,
                            StockReason::OwnUse,
                        ][self.r(3) as usize]
                    },
                    reason: "random".into(),
                    batch: if add {
                        self.new_batch(p)
                    } else {
                        BatchInput::default()
                    },
                    serials: if add {
                        self.new_serials(p, qty)
                    } else {
                        self.own_serials(p, qty)
                    },
                    ..Default::default()
                };
                self.x.s.change_stock(&c)
            }
            1 => {
                let to = self.any(|w| &w.rooms).unwrap();
                let id = self.x.s.new_id();
                let line = TransferLine {
                    product_id: product,
                    batch_id: None,
                    qty_e3: qty * 1000,
                    serials: self.own_serials(p, qty),
                };
                let arrived = self.r(2) == 0;
                self.x.s.transfer(&id, &to, &[line], "", arrived)
            }
            2 => {
                let ways = self.x.s.transfers(50)?;
                match ways.iter().find(|t| !t.received) {
                    Some(t) => self.x.s.receive_transfer(&t.id),
                    None => Ok(()),
                }
            }
            3 => {
                let room = self.any(|w| &w.rooms).unwrap();
                self.x.s.switch_warehouse(&room)
            }
            _ => {
                let id = self.x.s.new_id();
                self.x.s.start_count(&id, "random")?;
                for l in self.x.s.count_lines(&id)? {
                    // Machines with serial numbers are not counted by quantity.
                    if self.r(3) == 0 && l.product_id != self.products[5] {
                        let counted = (l.expected_e3 + (self.r(5) - 2) * 1000).max(0);
                        self.x
                            .s
                            .count_item(&id, &l.product_id, &l.batch_id, counted, false)?;
                    }
                }
                self.x.s.finish_count(&id)
            }
        }
    }

    fn own_entry(&mut self) -> Result<()> {
        if self.r(4) == 0 {
            return match self.any(|w| &w.vouchers) {
                Some(id) => self.x.s.cancel_voucher(&id, "random"),
                None => Ok(()),
            };
        }
        let accounts = self.x.s.accounts()?;
        let (a, b) = (
            self.r(accounts.len() as i64) as usize,
            self.r(accounts.len() as i64) as usize,
        );
        let paise = 1 + self.r(100_000);
        let line = |i: usize, amount_paise| VoucherLine {
            account_id: accounts[i].id.clone(),
            amount_paise,
        };
        let v = VoucherInput {
            id: self.x.s.new_id(),
            lines: vec![line(a, paise), line(b, -paise)],
            notes: "random".into(),
            ..Default::default()
        };
        self.x.s.save_voucher(&v)?;
        self.vouchers.push(v.id);
        Ok(())
    }

    fn step(&mut self) -> Result<()> {
        match self.r(20) {
            0..=5 => self.buy(),
            6..=9 => self.sell(),
            10 | 11 => self.give_back(),
            12 | 13 => self.money(),
            14 | 15 => self.shelf(),
            16 => self.own_entry(),
            17 => match self.any(|w| &w.moneys) {
                Some(id) => self.x.s.cancel_payment(&id, "random"),
                None => Ok(()),
            },
            18 => match self.any(|w| &w.papers) {
                Some(id) => {
                    let to = [
                        None,
                        Some(DocType::GoodsReceipt),
                        Some(DocType::PurchaseInvoice),
                    ][self.r(3) as usize];
                    let mut b = self.x.s.convert_purchase(&id, to)?;
                    b.ref_number = format!("N{}", self.r(1 << 30));
                    for l in &mut b.lines {
                        if let Some(p) = self.products.iter().position(|p| *p == l.product_id)
                            && l.batch.batch_no.is_empty()
                        {
                            l.batch = self.new_batch(p);
                            l.serials = self.new_serials(p, l.qty_e3 / 1000);
                        }
                    }
                    let id = b.id.clone();
                    self.x.s.save_purchase(&b)?;
                    self.papers.push(id);
                    Ok(())
                }
                None => Ok(()),
            },
            _ => match self.any(|w| &w.papers) {
                Some(id) => self.x.s.cancel_bill(&id, "random", None),
                None => Ok(()),
            },
        }
    }
}

fn play(seed: u64, costing: Costing) {
    let mut w = World::new(seed, costing);
    let (mut done, mut refused) = (0, BTreeMap::<&str, i32>::new());
    for step in 0..5_000 {
        match w.step() {
            Ok(()) => done += 1,
            Err(e) => {
                assert_ne!(e.code().0, "internal", "step {step}: {e}");
                *refused.entry(e.code().0).or_default() += 1;
            }
        }
        if step % 500 == 499 {
            assert_eq!(w.x.s.check_data().unwrap(), [], "after step {step}");
        }
    }
    println!("{done} done, refused: {refused:?}");
    assert!(done > 2_500, "{done} done, refused: {refused:?}");
    let raw = w.x.raw();
    let one = |sql: &str| raw.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(
        one("SELECT sum(debit_paise-credit_paise) FROM journal_lines"),
        0
    );
    assert_eq!(one("SELECT count(*) FROM stock_balances WHERE qty_e3<0"), 0);
    // Every report runs on this shop.
    let today = w.x.s.today();
    for r in report_list() {
        w.x.s
            .report(r.key, today.add_days(-30), today, true)
            .unwrap();
    }
    account_reports_equal_entries(&w.x);
    // The statements of the parties say what the ledger says.
    let mut owed = 0;
    for p in &w.suppliers {
        let m = w.x.s.party(p).unwrap();
        owed += m.payable_paise - m.paid_ahead_paise;
    }
    assert_eq!(owed, -one(
        "SELECT coalesce(sum(debit_paise-credit_paise),0) FROM journal_lines l JOIN accounts a ON a.id=l.account_id
         WHERE a.code IN ('2010','1300') AND l.party_id IS NOT NULL",
    ));
}

#[test]
fn scenario_12_whole_shop_with_average_cost() {
    play(11, Costing::Average);
}

#[test]
fn scenario_12_whole_shop_first_in_first_out() {
    play(29, Costing::Fifo);
}
