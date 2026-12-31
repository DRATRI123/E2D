//! A separate business with sample data for trying the app. It has its own database file, is
//! filled through the same functions as a real one, and its name says that it is a demo.
use crate::medicine::{MedicineDetails, Prescription};
use crate::{
    BatchInput, BillInput, BillLineInput, BusinessInput, Env, ExpenseInput, NoteInput, NoteLine,
    PartyInput, PaymentInput, ProductInput, PurchaseInput, PurchaseLine, ReceiptInput, Result,
    StockChange, StockReason, Store, UnitRow, VoucherInput, VoucherKind, VoucherLine,
};
use bos_documents::DocType;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering::SeqCst};

const DAY_MS: i64 = 86_400_000;
const DAYS: i64 = 30;

/// The real random numbers with a clock that starts 30 days ago.
struct PastEnv {
    real: Box<dyn Env>,
    now: Arc<AtomicI64>,
}

impl Env for PastEnv {
    fn now_ms(&self) -> i64 {
        self.now.fetch_add(1, SeqCst)
    }
    fn random(&self) -> [u8; 16] {
        self.real.random()
    }
}

/// Name, second name, tax, selling price, purchase price, opening stock, warn below.
const PRODUCTS: [(&str, &str, &str, i64, i64, i64, i64); 10] = [
    (
        "Ashwagandha Churna 100 g",
        "अश्वगंधा चूर्ण 100 ग्रा",
        "MEDICINE",
        180,
        110,
        60,
        10,
    ),
    (
        "Triphala Churna 100 g",
        "त्रिफला चूर्ण 100 ग्रा",
        "MEDICINE",
        95,
        55,
        80,
        10,
    ),
    (
        "Chyawanprash 500 g",
        "च्यवनप्राश 500 ग्रा",
        "MEDICINE",
        290,
        205,
        40,
        8,
    ),
    ("Brahmi Vati", "ब्राह्मी वटी", "MEDICINE", 140, 85, 30, 28),
    (
        "Tulsi Drops 30 ml",
        "तुलसी ड्रॉप्स 30 मिली",
        "MEDICINE",
        120,
        70,
        50,
        10,
    ),
    ("Neem Soap", "नीम साबुन", "GST5", 45, 28, 120, 20),
    (
        "Sesame Oil 200 ml",
        "तिल का तेल 200 मिली",
        "GST5",
        110,
        78,
        45,
        10,
    ),
    (
        "Copper Bottle 1 L",
        "तांबे की बोतल 1 ली",
        "GST5",
        650,
        470,
        30,
        5,
    ),
    (
        "Face Cream 50 g",
        "फेस क्रीम 50 ग्रा",
        "GST18",
        210,
        130,
        35,
        10,
    ),
    ("Honey 250 g", "शहद 250 ग्रा", "GST5", 160, 112, 40, 10),
];

const PARTIES: [(&str, &str, &str); 5] = [
    ("Demo Customer Asha", "आशा (डेमो)", "24"),
    ("Demo Customer Bharat", "भरत (डेमो)", "24"),
    ("Demo Clinic Surat", "डेमो क्लिनिक सूरत", "24"),
    ("Demo Store Mumbai", "डेमो स्टोर मुंबई", "27"),
    ("Demo Customer Lata", "लता (डेमो)", "24"),
];

/// Fills a new database. Does nothing when it already holds a business.
pub fn create_demo(path: &Path, key: &[u8; 32], env: Box<dyn Env>) -> Result<()> {
    let end = env.now_ms();
    let now = Arc::new(AtomicI64::new(end - DAYS * DAY_MS));
    let mut s = Store::open(
        path,
        key,
        Box::new(PastEnv {
            real: env,
            now: now.clone(),
        }),
    )?;
    if s.business()?.is_some() {
        return Ok(());
    }
    s.setup_business(&BusinessInput {
        name: "DEMO Ayurved Store".into(),
        name_alt: "डेमो आयुर्वेद स्टोर".into(),
        business_type: "pharmacy".into(),
        address: "Sample address, not a real shop".into(),
        city: "Surat".into(),
        pin: "395001".into(),
        gstin: demo_gstin("24BBBBB0000B1Z"),
        registration: "regular".into(),
        state_code: Some("24".into()),
        ..Default::default()
    })?;
    let mut products = vec![];
    for (name, alt, tax, price, cost, stock, low) in PRODUCTS {
        let id = s.new_id();
        s.save_product(&ProductInput {
            id: id.clone(),
            name: name.into(),
            name_alt: alt.into(),
            unit: "pcs".into(),
            hsn: hsn(name).into(),
            tax_category: tax.into(),
            track_stock: true,
            selling_price_e4: price * 10_000,
            price_includes_tax: true,
            purchase_price_e4: cost * 10_000,
            low_stock_e3: low * 1000,
            opening_qty_e3: stock * 1000,
            ..Default::default()
        })?;
        products.push((id, price));
    }
    let mut parties = vec![];
    for (name, alt, state) in PARTIES {
        let id = s.new_id();
        s.save_party(&PartyInput {
            id: id.clone(),
            name: name.into(),
            name_alt: alt.into(),
            state_code: Some(state.into()),
            ..Default::default()
        })?;
        parties.push(id);
    }

    let bill = |s: &Store, n: usize, t: DocType| BillInput {
        id: s.new_id(),
        doc_type: t,
        party_id: (!n.is_multiple_of(3) || t != DocType::TaxInvoice)
            .then(|| parties[n % 5].clone()),
        lines: (0..1 + n % 3)
            .map(|i| {
                let (product, price) = &products[(n * 3 + i * 4) % 10];
                BillLineInput {
                    product_id: product.clone(),
                    qty_e3: 1000 * (1 + ((n + i) % 2) as i64),
                    unit_price_e4: price * 10_000,
                    price_includes_tax: true,
                    ..Default::default()
                }
            })
            .collect(),
        ..Default::default()
    };
    let pay = |s: &Store, method: &str, amount: i64| PaymentInput {
        id: s.new_id(),
        method: method.into(),
        amount_paise: amount,
        ..Default::default()
    };
    let mut returned = None;
    for n in 0..45usize {
        // Three bills on two days, up to a few minutes ago.
        now.store(
            end - (DAYS * DAY_MS) * (44 - n as i64) / 46 - 600_000,
            SeqCst,
        );
        let mut b = bill(&s, n, DocType::TaxInvoice);
        let payable = s.preview_bill(&b)?.calc.payable;
        let method = ["cash", "upi", "cash", "card"][n % 4];
        b.payments = match n % 6 {
            // Some customers pay later or only a part.
            1 if b.party_id.is_some() => vec![],
            4 if b.party_id.is_some() => vec![pay(&s, method, payable / 200 * 100)],
            _ => vec![pay(&s, method, payable)],
        };
        s.finalize_bill(&b)?;
        if n == 31 {
            returned = Some(b.id);
        }
        if n % 9 == 0 {
            s.save_expense(&ExpenseInput {
                payment: pay(&s, "cash", [120_000, 45_000, 30_000, 80_000, 25_000][n / 9]),
                head: ["6010", "6020", "6040", "6050", "6010"][n / 9].into(),
                paid_to: "Demo".into(),
                ..Default::default()
            })?;
        }
    }
    if let Some(id) = returned {
        let lines = s
            .returnable(&id)?
            .iter()
            .take(1)
            .map(|l| NoteLine {
                item_id: l.item_id.clone(),
                qty_e3: 1000,
                restock: true,
                ..Default::default()
            })
            .collect();
        s.save_note(&NoteInput {
            id: s.new_id(),
            bill_id: id,
            lines,
            reason: "Demo return".into(),
            ..Default::default()
        })?;
    }
    s.receive_payment(&ReceiptInput {
        payment: pay(&s, "upi", 50_000),
        party_id: parties[2].clone(),
        oldest_first: true,
        ..Default::default()
    })?;
    for (n, t) in [
        (3, DocType::Quotation),
        (7, DocType::SalesOrder),
        (8, DocType::DeliveryChallan),
    ] {
        let b = bill(&s, n, t);
        s.finalize_bill(&b)?;
    }
    demo_medicine(&mut s, &products[0].0)?;
    demo_purchases(&mut s, &products[0].0)
}

/// A supplier, an order that came in part, batches, and money that went out.
fn demo_purchases(s: &mut Store, known: &str) -> Result<()> {
    let today = s.today();
    let supplier = s.new_id();
    s.save_party(&PartyInput {
        id: supplier.clone(),
        name: "Demo Supplier Ahmedabad".into(),
        name_alt: "डेमो सप्लायर अहमदाबाद".into(),
        gstin: demo_gstin("24AAAAA0000A1Z"),
        state_code: Some("24".into()),
        is_supplier: true,
        ..Default::default()
    })?;
    let tablets = s.new_id();
    s.save_product(&ProductInput {
        id: tablets.clone(),
        name: "Giloy Tablets".into(),
        name_alt: "गिलोय टैबलेट".into(),
        unit: "tab".into(),
        tax_category: "MEDICINE".into(),
        track_stock: true,
        tracking: "expiry".into(),
        selling_price_e4: 30_000,
        price_includes_tax: true,
        purchase_price_e4: 18_000,
        mrp_paise: Some(3_000),
        pack_base_e3: 10_000,
        low_stock_e3: 50_000,
        units: vec![UnitRow {
            unit: "strip".into(),
            base_qty_e3: 10_000,
            ..Default::default()
        }],
        ..Default::default()
    })?;
    let line = |product: &str, unit: &str, qty: i64, price: i64| PurchaseLine {
        product_id: product.into(),
        unit: unit.into(),
        qty_e3: qty * 1000,
        unit_price_e4: price * 10_000,
        ..Default::default()
    };
    let buy = |s: &Store, doc_type, lines| PurchaseInput {
        id: s.new_id(),
        doc_type,
        party_id: supplier.clone(),
        lines,
        ..Default::default()
    };
    let order = buy(
        s,
        DocType::PurchaseOrder,
        vec![line(&tablets, "strip", 40, 18), line(known, "", 20, 100)],
    );
    s.save_purchase(&order)?;
    let mut part = s.convert_purchase(&order.id, Some(DocType::GoodsReceipt))?;
    part.id = s.new_id();
    part.lines.truncate(1);
    part.lines[0].qty_e3 = 30_000;
    part.lines[0].damaged_e3 = 1_000;
    part.lines[0].batch = BatchInput {
        batch_no: "DEMO-1".into(),
        expires_on: Some(today.add_days(45)),
        ..Default::default()
    };
    s.save_purchase(&part)?;
    let mut bill = s.convert_purchase(&part.id, Some(DocType::PurchaseInvoice))?;
    bill.id = s.new_id();
    bill.ref_number = "DEMO/101".into();
    bill.payments = vec![PaymentInput {
        id: s.new_id(),
        method: "bank".into(),
        amount_paise: 30_000,
        ..Default::default()
    }];
    s.save_purchase(&bill)?;
    s.change_stock(&StockChange {
        product_id: tablets,
        change_e3: -10_000,
        why: StockReason::Damage,
        reason: "Demo".into(),
        ..Default::default()
    })?;
    let accounts = s.accounts()?;
    let id = |code: &str| {
        accounts
            .iter()
            .find(|a| a.code == code)
            .map(|a| a.id.clone())
    };
    let lines = [("1010", 200_000), ("1000", -200_000)]
        .into_iter()
        .filter_map(|(code, amount_paise)| {
            id(code).map(|account_id| VoucherLine {
                account_id,
                amount_paise,
            })
        })
        .collect();
    s.save_voucher(&VoucherInput {
        id: s.new_id(),
        kind: VoucherKind::Contra,
        lines,
        notes: "Demo".into(),
        ..Default::default()
    })
}

/// HSN codes by the first word of the sample products.
fn hsn(name: &str) -> &'static str {
    match name.split(' ').next() {
        Some("Neem") => "3401",
        Some("Sesame") => "1515",
        Some("Copper") => "7418",
        Some("Face") => "3304",
        Some("Honey") => "0409",
        _ => "3004",
    }
}

/// A medicine that needs a prescription, one sale of it, and the facts of a classical medicine.
fn demo_medicine(s: &mut Store, churna: &str) -> Result<()> {
    let id = s.new_id();
    s.save_product(&ProductInput {
        id: id.clone(),
        name: "Demo Antibiotic 200 mg".into(),
        name_alt: "डेमो एंटीबायोटिक 200 मिग्रा".into(),
        unit: "tab".into(),
        hsn: "3004".into(),
        tax_category: "MEDICINE".into(),
        track_stock: true,
        tracking: "expiry".into(),
        manufacturer: "Demo Pharma".into(),
        selling_price_e4: 120_000,
        price_includes_tax: true,
        purchase_price_e4: 80_000,
        opening_qty_e3: 100_000,
        opening_batch: BatchInput {
            batch_no: "DEMO-7".into(),
            expires_on: Some(s.today().add_days(300)),
            ..Default::default()
        },
        ..Default::default()
    })?;
    s.save_medicine(
        &id,
        &MedicineDetails {
            salt: "Demo substance 200 mg".into(),
            schedule: "H1".into(),
            dose_form: "Tablet".into(),
            pack_size: "10 tablets".into(),
            ..Default::default()
        },
    )?;
    s.save_medicine(
        churna,
        &MedicineDetails {
            dose_form: "Churna".into(),
            pack_size: "100 g".into(),
            ayurveda_kind: "classical".into(),
            ingredients: "Withania somnifera, root".into(),
            ..Default::default()
        },
    )?;
    s.finalize_bill(&BillInput {
        id: s.new_id(),
        lines: vec![BillLineInput {
            product_id: id,
            qty_e3: 10_000,
            unit_price_e4: 120_000,
            price_includes_tax: true,
            ..Default::default()
        }],
        payments: vec![PaymentInput {
            id: s.new_id(),
            method: "cash".into(),
            amount_paise: 12_000,
            ..Default::default()
        }],
        prescription: Some(Prescription {
            patient: "Demo Patient".into(),
            prescriber: "Demo Doctor".into(),
            prescriber_reg_no: "DEMO-1".into(),
            prescriber_address: "Sample address".into(),
            ..Default::default()
        }),
        ..Default::default()
    })?;
    Ok(())
}

/// A number with the right check digit that no real business can have.
fn demo_gstin(first: &str) -> String {
    ("0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ".chars())
        .map(|c| format!("{first}{c}"))
        .find(|g| bos_compliance_in::check_gstin(g).is_ok())
        .unwrap_or_default()
}
