use bos_documents::*;
use bos_domain::Qty;
use bos_render::{Language, bill_pdf};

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
        cancelled: false,
    }
}

#[test]
fn same_bill_gives_the_same_file() {
    for (lang, name) in [
        (Language::English, "en"),
        (Language::Hindi, "hi"),
        (Language::Both, "both"),
    ] {
        let pdf = bill_pdf(&sample(3), lang).unwrap();
        assert!(pdf.starts_with(b"%PDF"));
        assert_eq!(pdf, bill_pdf(&sample(3), lang).unwrap());
        assert!(pdf.len() < 200_000, "{} bytes", pdf.len());
        // Set BOS_PDF_DIR to look at the files.
        if let Ok(dir) = std::env::var("BOS_PDF_DIR") {
            std::fs::write(format!("{dir}/bill-{name}.pdf"), pdf).unwrap();
            std::fs::write(
                format!("{dir}/long-{name}.pdf"),
                bill_pdf(&sample(45), lang).unwrap(),
            )
            .unwrap();
        }
    }
}

#[test]
fn odd_bills_still_print() {
    let mut b = sample(200);
    b.lines[0].name = "x".repeat(400);
    b.seller.address = "बहुत लंबा पता ".repeat(60);
    b.buyer = Contact::default();
    b.cancelled = true;
    b.payable = 9_999_999_999_900;
    bill_pdf(&b, Language::Both).unwrap();
    b.doc_type = DocType::BillOfSupply;
    b.composition = true;
    b.lines.truncate(1);
    bill_pdf(&b, Language::Hindi).unwrap();
}
