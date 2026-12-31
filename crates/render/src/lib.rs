//! Bills, receipts and reports as PDF. The same bill with the same options always gives the
//! same bytes.
mod barcode;
mod canvas;
mod labels;
mod page;
mod parts;
mod receipt;
mod stickers;
mod table;
mod text;

pub use bos_documents::CopyMark;
pub use labels::{Language, Tongue};
pub use parts::{share_text, upi_link};
pub use stickers::{LabelPaper, stickers_pdf};
pub use table::report_pdf;

use bos_documents::{DocType, Paper, PrintBill, PrintOptions, PrintReceipt};
use bos_domain::format::money;
use bos_domain::words;
use canvas::{BLACK, Canvas, Style, finish};
use receipt::Receipt;

#[derive(Debug, thiserror::Error)]
#[error("the PDF could not be made: {0}")]
pub struct RenderError(String);

/// PNG or JPEG files of the business.
#[derive(Debug, Clone, Default)]
pub struct Pictures {
    pub logo: Option<Vec<u8>>,
    pub signature: Option<Vec<u8>>,
}

/// `copies` is 1 to 3: original, duplicate and triplicate in one file.
pub fn bill_pdf(
    b: &PrintBill,
    lang: Language,
    o: &PrintOptions,
    pictures: &Pictures,
    copies: u8,
) -> Result<Vec<u8>, RenderError> {
    let marks = [
        CopyMark::Original,
        CopyMark::Duplicate,
        CopyMark::Triplicate,
    ];
    let marked = b.doc_type.is_bill() || b.doc_type == DocType::DeliveryChallan;
    let pages: Vec<Canvas> = marks[..copies.clamp(1, 3) as usize]
        .iter()
        .map(|m| {
            let mark = marked.then_some(*m);
            match o.paper {
                Paper::A4 | Paper::A5 => page::layout(b, lang, o, pictures, mark, false),
                Paper::Mm80 | Paper::Mm58 => receipt::layout(b, lang, o, pictures, mark),
            }
        })
        .collect();
    let footer =
        |n: usize, count: usize| format!("{}  ·  {} {n}/{count}", b.number, lang.text("page"));
    let pdf = finish(&pages, &b.number, &footer);
    // The content of a picture is only read here. A bill without a logo is better than no bill.
    if pdf.is_err() && (pictures.logo.is_some() || pictures.signature.is_some()) {
        return bill_pdf(b, lang, o, &Pictures::default(), copies);
    }
    pdf
}

/// Items and quantities without prices, for packing the goods. Always a page, never a receipt.
pub fn packing_list_pdf(
    b: &PrintBill,
    lang: Language,
    o: &PrintOptions,
) -> Result<Vec<u8>, RenderError> {
    let paper = if o.paper == Paper::A4 {
        Paper::A4
    } else {
        Paper::A5
    };
    let o = PrintOptions { paper, ..o.clone() };
    let page = page::layout(b, lang, &o, &Pictures::default(), None, true);
    let footer = |n: usize, count: usize| format!("{}  ·  {n}/{count}", b.number);
    finish(&[page], &b.number, &footer)
}

/// Receipt for money received or given back, on receipt paper or a page of A5.
pub fn receipt_pdf(r: &PrintReceipt, lang: Language, paper: Paper) -> Result<Vec<u8>, RenderError> {
    let t = |key: &str| lang.text(key);
    let mut out = Receipt::new(if paper == Paper::Mm58 {
        Paper::Mm58
    } else {
        Paper::Mm80
    });
    let text = Style::new(8.0, false, BLACK);
    let bold = Style::new(8.0, true, BLACK);
    let (name, alt) = parts::both_names(&r.seller.name, &r.seller.name_alt, lang);
    out.middle(Style::new(12.0, true, BLACK), &name);
    out.middle(Style::new(10.0, true, BLACK), &alt);
    out.middle(text, &r.seller.address);
    for (key, value) in [("phone", &r.seller.phone), ("gstin", &r.seller.gstin)] {
        if !value.is_empty() {
            out.middle(text, &format!("{}: {value}", t(key)));
        }
    }
    out.rule();
    out.middle(
        Style::new(10.0, true, BLACK),
        &t(if r.refund {
            "refund-voucher"
        } else {
            "receipt-voucher"
        }),
    );
    if r.cancelled {
        out.middle(Style::new(12.0, true, BLACK), &t("cancelled"));
    }
    out.text(text, &format!("{}: {}", t("number"), r.number));
    out.text(text, &format!("{}: {}", t("date"), r.date.indian()));
    let (party, _) = parts::both_names(&r.party, &r.party_alt, lang);
    let party = if party.is_empty() {
        t("walk-in")
    } else {
        party
    };
    out.text(
        bold,
        &format!(
            "{}: {party}",
            t(if r.refund { "paid-to" } else { "received-from" })
        ),
    );
    out.rule();
    out.c.y += 5.0;
    out.pair(
        Style::new(12.0, true, BLACK),
        &t("amount"),
        &format!("₹{}", money(r.amount)),
    );
    if lang.amount_words().0 {
        out.text(text, &words::hindi(r.amount));
    }
    if lang.amount_words().1 {
        out.text(text, &words::english(r.amount));
    }
    out.text(
        text,
        &format!("{}: {} {}", t("method"), t(&r.method), r.reference),
    );
    for (number, amount) in &r.used_for {
        out.pair(
            text,
            &format!("{} {number}", t("against-bill")),
            &money(*amount),
        );
    }
    let open = r.amount - r.used_for.iter().map(|u| u.1).sum::<i64>();
    if open > 0 && !r.refund {
        out.pair(text, &t("advance"), &money(open));
    }
    finish(&[out.c], &r.number, &|_, _| String::new())
}
