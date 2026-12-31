use bos_documents::*;
use bos_domain::Qty;
use bos_render::{
    Language, Pictures, bill_pdf, packing_list_pdf, receipt_pdf, report_pdf, share_text, upi_link,
};
use bos_reports::{Cell, Column, Kind, Report, Row};

fn sample(lines: usize) -> PrintBill {
    let line = PrintLine {
        name: "Ashwagandha Churna 100 g".into(),
        name_alt: "अश्वगंधा चूर्ण १०० ग्राम".into(),
        hsn: "30049011".into(),
        qty: Qty::whole(3),
        free_qty: Qty(0),
        unit: "PCS".into(),
        unit_price: 1_990_000,
        discount: 5_970,
        rate_bp: 500,
        taxable: 53_730,
        total: 56_416,
        details: vec![
            ("batch".into(), "A12".into()),
            ("expiry".into(), "05/2028".into()),
            ("mrp".into(), "210.00".into()),
        ],
    };
    let n = lines as i64;
    PrintBill {
        doc_type: DocType::TaxInvoice,
        composition: false,
        number: "A1/26-27/00042".into(),
        date: "2026-12-30".parse().unwrap(),
        seller: Contact {
            name: "Asha Ayurved Bhandar".into(),
            name_alt: "आशा आयुर्वेद भंडार".into(),
            address: "12 Station Road\nAhmedabad 380001".into(),
            phone: "9800000000".into(),
            gstin: "24AAPFU0939F1ZV".into(),
            state_code: "24".into(),
            ..Default::default()
        },
        buyer: Contact {
            name: "Ramesh Kumar".into(),
            name_alt: "रमेश कुमार".into(),
            address: "क्षत्रिय मोहल्ला, प्रयागराज".into(),
            state_code: "24".into(),
            ..Default::default()
        },
        place_of_supply: "24".into(),
        inter_state: false,
        lines: vec![line; lines],
        tax_rows: vec![PrintTax {
            hsn: "30049011".into(),
            rate_bp: 500,
            taxable: 53_730 * n,
            cgst: 1_343 * n,
            sgst: 1_343 * n,
            igst: 0,
        }],
        discount_total: 5_970 * n,
        taxable: 53_730 * n,
        cgst: 1_343 * n,
        sgst: 1_343 * n,
        igst: 0,
        round_off: -16 * n,
        payable: 56_400 * n,
        zero_rated: String::new(),
        due_date: Some("2027-01-14".parse().unwrap()),
        against: None,
        charges: vec![],
        notes: "घर पर डिलीवरी / Home delivery".into(),
        terms: "Goods once sold are returned within 7 days with this bill.\nSubject to Ahmedabad jurisdiction."
            .into(),
        extras: Extras {
            bank: "State Bank of India\nA/c 00000012345678\nIFSC SBIN0000000".into(),
            upi_id: "asha@okaxis".into(),
            earlier_due: Some(100_000),
            paid: 10_000,
            ..Default::default()
        },
        left: 56_400 * n - 10_000,
        cancelled: false,
        details: vec![("vehicle".into(), "GJ05AB1234".into())],
        irn: vec![],
        signed_qr: String::new(),
    }
}

const LANGUAGES: [(Language, &str); 3] = [
    (Language::English, "en"),
    (Language::HINDI, "hi"),
    (Language::BOTH, "both"),
];
const PAPERS: [(Paper, &str); 4] = [
    (Paper::A4, "a4"),
    (Paper::A5, "a5"),
    (Paper::Mm80, "80"),
    (Paper::Mm58, "58"),
];

fn options(paper: Paper) -> PrintOptions {
    PrintOptions {
        paper,
        ..Default::default()
    }
}

/// A small real PNG: 4 x 2 dots, dark and green.
fn png() -> Vec<u8> {
    let hex = "89504e470d0a1a0a0000000d4948445200000004000000020802000000f0caea34000000134944415478da6310a90880a00f2734189039006ae608e98819c1310000000049454e44ae426082";
    (0..hex.len() / 2)
        .map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap())
        .collect()
}

/// Set BOS_PDF_DIR to look at the files.
fn keep(name: &str, pdf: &[u8]) {
    if let Ok(dir) = std::env::var("BOS_PDF_DIR") {
        std::fs::write(format!("{dir}/{name}.pdf"), pdf).unwrap();
    }
}

#[test]
fn same_bill_gives_the_same_file() {
    let pictures = Pictures {
        logo: Some(png()),
        signature: Some(png()),
    };
    for (paper, size) in PAPERS {
        for (lang, name) in LANGUAGES {
            let make =
                |lines| bill_pdf(&sample(lines), lang, &options(paper), &pictures, 1).unwrap();
            let pdf = make(3);
            assert!(pdf.starts_with(b"%PDF"));
            assert_eq!(pdf, make(3));
            assert!(pdf.len() < 200_000, "{} bytes", pdf.len());
            keep(&format!("bill-{size}-{name}"), &pdf);
            keep(&format!("long-{size}-{name}"), &make(45));
        }
    }
}

#[test]
fn every_document_prints_on_every_paper() {
    use DocType::*;
    let mut b = sample(2);
    b.lines[0].free_qty = Qty::whole(1);
    b.charges = vec![PrintCharge {
        name: "Packing".into(),
        rate_bp: 500,
        taxable: 5_000,
        total: 5_250,
    }];
    b.zero_rated = "export_without_tax".into();
    for t in [
        TaxInvoice,
        BillOfSupply,
        Quotation,
        Estimate,
        ProForma,
        SalesOrder,
        DeliveryChallan,
        CreditNote,
        SalesDebitNote,
    ] {
        b.doc_type = t;
        b.against = (t == CreditNote).then(|| ("A1/26-27/00001".into(), b.date));
        for (paper, size) in PAPERS {
            let pdf =
                bill_pdf(&b, Language::BOTH, &options(paper), &Pictures::default(), 3).unwrap();
            keep(&format!("doc-{}-{size}", t.as_str()), &pdf);
        }
    }
}

#[test]
fn odd_bills_still_print() {
    let mut b = sample(200);
    b.lines[0].name = "x".repeat(400);
    b.seller.address = "बहुत लंबा पता ".repeat(60);
    b.terms = "शर्त ".repeat(2_000);
    b.buyer = Contact::default();
    b.cancelled = true;
    b.payable = 9_999_999_999_900;
    // A damaged logo is left out, also when only its content is damaged.
    let pictures = Pictures {
        logo: Some(b"\x89PNG broken".to_vec()),
        signature: Some({
            let mut p = png();
            let n = p.len();
            p[n - 20] ^= 1;
            p
        }),
    };
    for (paper, size) in PAPERS {
        let o = PrintOptions {
            color: "nonsense".into(),
            ..options(paper)
        };
        keep(
            &format!("odd-{size}"),
            &bill_pdf(&b, Language::BOTH, &o, &pictures, 9).unwrap(),
        );
        let plain = PrintOptions {
            paper,
            color: "ffffff".into(),
            logo: false,
            hsn: false,
            tax_summary: false,
            bank: false,
            upi_qr: false,
            signature: false,
            terms: false,
        };
        let mut small = sample(1);
        small.doc_type = DocType::BillOfSupply;
        small.composition = true;
        (small.cgst, small.sgst) = (0, 0);
        bill_pdf(&small, Language::HINDI, &plain, &pictures, 0).unwrap();
    }
}

#[test]
fn upi_link_has_the_amount_due() {
    let mut b = sample(1);
    assert_eq!(
        upi_link(&b).unwrap(),
        "upi://pay?pa=asha@okaxis&pn=Asha%20Ayurved%20Bhandar&am=464.00&cu=INR&tn=A1%2F26-27%2F00042"
    );
    assert_eq!(
        share_text(&b, Language::English),
        "Asha Ayurved Bhandar\nTax Invoice A1/26-27/00042\nDate: 30-12-2026\nTotal: ₹564.00\nBalance due: ₹464.00\nUPI: asha@okaxis"
    );
    b.left = 1_050;
    assert!(upi_link(&b).unwrap().contains("&am=10.50&"));
    b.left = 0;
    assert_eq!(upi_link(&b), None);
}

#[test]
fn receipts_and_reports() {
    let mut r = PrintReceipt {
        refund: false,
        number: "A1R/26-27/00001".into(),
        date: "2026-12-30".parse().unwrap(),
        seller: sample(1).seller,
        party: "Ramesh".into(),
        party_alt: "रमेश".into(),
        amount: 150_000,
        method: "upi".into(),
        reference: "UTR 1234".into(),
        used_for: vec![("A1/26-27/00042".into(), 46_400)],
        cancelled: false,
    };
    keep(
        "receipt",
        &receipt_pdf(&r, Language::BOTH, Paper::Mm80).unwrap(),
    );
    (r.refund, r.cancelled) = (true, true);
    receipt_pdf(&r, Language::HINDI, Paper::Mm58).unwrap();

    let seller = sample(1).seller;
    keep(
        "report",
        &report_pdf(&report(60), &seller, "30-12-2026 12:00", Language::HINDI).unwrap(),
    );
    report_pdf(&report(0), &seller, "", Language::English).unwrap();
}

#[test]
fn packing_list_and_einvoice() {
    let mut b = sample(3);
    b.irn = vec![
        ("irn".into(), "a1".repeat(32)),
        ("irn-ack".into(), "112210000012345  30-12-2026".into()),
    ];
    // A signed code of the portal has about this length.
    b.signed_qr = "eyJhbGciOiJSUzI1NiIsImtpZCI6".repeat(38);
    for paper in [Paper::A4, Paper::A5, Paper::Mm80, Paper::Mm58] {
        let o = options(paper);
        let plain = bill_pdf(&sample(3), Language::BOTH, &o, &Pictures::default(), 1).unwrap();
        let signed = bill_pdf(&b, Language::BOTH, &o, &Pictures::default(), 1).unwrap();
        assert!(signed.len() > plain.len());
        let list = packing_list_pdf(&b, Language::BOTH, &o).unwrap();
        if let Ok(dir) = std::env::var("BOS_PDF_DIR") {
            std::fs::write(format!("{dir}/signed-{paper:?}.pdf"), signed).unwrap();
            std::fs::write(format!("{dir}/packing-{paper:?}.pdf"), list).unwrap();
        }
    }
}

#[test]
fn labels_with_barcodes() {
    let label = |name: &str, code: &str, mrp| bos_documents::PriceLabel {
        shop: "Shree Ayurved Store".into(),
        name: name.into(),
        name_alt: "अश्वगंधा चूर्ण".into(),
        code: code.into(),
        mrp,
        price: Some(9_500),
    };
    let all = [
        label("Ashwagandha Churna 100 g", "8901234567894", Some(12_000)),
        label(
            "Neem Soap with a very long name that cannot fit",
            "27461835",
            None,
        ),
        label("Loose", "KK-2041/b", Some(1_234_567_800)),
        label("Odd", "1234567", Some(100)),
    ];
    use bos_render::{LabelPaper::*, stickers_pdf};
    for paper in [Sheet65, Sheet40, Sheet24, Roll50, Roll38] {
        for lang in [Language::English, Language::HINDI, Language::parse("ta")] {
            let pdf = stickers_pdf(&all, lang, paper, 3).unwrap();
            assert!(pdf.starts_with(b"%PDF"));
            keep(&format!("labels-{paper:?}-{lang:?}"), &pdf);
        }
    }
}

#[test]
fn every_language_prints_on_every_paper() {
    let seller = sample(1).seller;
    for t in bos_render::Tongue::ALL {
        for code in [t.code().to_string(), format!("{}+en", t.code())] {
            let lang = Language::parse(&code);
            for (paper, size) in PAPERS {
                let pdf = bill_pdf(&sample(4), lang, &options(paper), &Pictures::default(), 1);
                keep(&format!("lang-{size}-{code}"), &pdf.unwrap());
            }
            let pdf = report_pdf(&report(20), &seller, "30-12-2026 12:00", lang).unwrap();
            keep(&format!("lang-report-{code}"), &pdf);
        }
    }
}

fn report(rows: usize) -> Report {
    let column = |key, kind| Column { key, kind };
    Report {
        key: "sales-register",
        heading: vec![],
        period: Some(("2026-12-01".parse().unwrap(), "2026-12-30".parse().unwrap())),
        columns: vec![
            column("date", Kind::Date),
            column("number", Kind::Text),
            column("document", Kind::Label),
            column("customer", Kind::Text),
            column("gstin", Kind::Text),
            column("taxable", Kind::Money),
            column("cgst", Kind::Money),
            column("sgst", Kind::Money),
            column("igst", Kind::Money),
            column("total", Kind::Money),
        ],
        rows: (0..rows)
            .map(|i| Row {
                cells: vec![
                    Cell::Date("2026-12-30".parse().unwrap()),
                    Cell::Text(format!("A1/26-27/{i:05}")),
                    Cell::Label("tax-invoice".into()),
                    Cell::Text("क्षत्रिय मेडिकल एंड जनरल स्टोर, Ahmedabad (West)".into()),
                    Cell::Text("24AAPFU0939F1ZV".into()),
                    Cell::Money(12_345_678_900),
                    Cell::Money(308_641_972),
                    Cell::Money(308_641_972),
                    Cell::Money(0),
                    Cell::Money(12_962_962_844),
                ],
                id: None,
            })
            .collect(),
        totals: vec![],
        previous: vec![],
        link: "",
    }
}
