# Facts checked for this release

Checked on 2026-12-30, the rows marked R2 on 2026-12-31. Laws and prices change: check again before each release. Nothing here is legal or tax advice. **Please confirm with your accountant.**

| Topic | What we found | Effect on the app | Source |
|---|---|---|---|
| Medicines, HSN 3003/3004, Ayurvedic too | 5% from 22-09-2025. Some food supplements stay at 18% | Tax category "Medicines" with dated rows. The owner chooses the category for each product | [GST Council FAQ and press notes](https://gstcouncil.gov.in/), [Tally Solutions](https://tallysolutions.com/) |
| Main GST rates | 5%, 18% and 40% from 22-09-2025. 12% and 28% ended | Old rates are kept with an end date for old bills | 56th GST Council, September 2025 |
| E-invoice changes | A GSTN advisory of 16-10-2026 adds the codes RCMDOM and RCMIMP and format INV-01 version 1.2 from 01-01-2027. Our sources do not agree on the live date | Not in R1. Check the official portal again before R3 and R7 | [taxguru.in](https://taxguru.in/), [sovos.com](https://sovos.com/) |
| R2: what must stand on each document | CGST Rules: 46 tax invoice, 49 bill of supply, 50 receipt voucher for an advance, 51 refund voucher, 53 credit and debit notes, 55 delivery challan. No fixed design | Each document has its own title, number series and fields. **We could not read the full text of rules 53 and 55 today, only summaries: let your accountant look at one sample of each** | [CBIC invoice rules](https://cbic-gst.gov.in/gst-invoice-rules.html), [rule 46](https://taxinformation.cbic.gov.in/content/html/tax_repository/gst/rules/cgst_rules/active/chapter6/rule46_v1.00.html), [ClearTax](https://cleartax.in/s/cgst-rules-chapter-6-tax-invoice-credit-and-debit-notes) |
| R2: last day for a GST credit note | Tax can be lowered until 30 November after the end of the financial year, or until the annual return if that is earlier | The app does **not** stop or warn about a later credit note. It says "Please confirm with your accountant". A check comes with the GST reports in R3 | [Terra Insight](https://www.terra-insight.com/rules/gst-credit-notes-section-34/), [IncorpX](https://www.incorpx.io/blog/gst-credit-notes-fy-2025-26-deadline-30-november-2026) |
| R2: discount given after the sale | Since 01-11-2026 a credit note may be made for it (notification 03/2026-Central Tax). The buyer must give back the input tax credit. We read this in articles, not in the notification | "Lower the price" makes such a credit note | [CalcGuru](https://calcguru.in/tax-updates/gst-post-sale-discount-credit-note-refund-amendments-1-november-2026/), [ICAI journal](https://cajournal.icai.org/article-details/gst-amendments-proposed-through-the-finance-bill-2026) |
| R2: UPI code | `upi://pay` with `pa` (UPI ID), `pn` (name), `am` (amount), `cu=INR`, `tn` (note). The newest public text we found is NPCI version 1.6 from 2017 | The code uses these fields. A bank or UPI app may refuse a code for a personal UPI ID or a high amount: **try it once with your own UPI ID** | [NPCI linking text, copy](https://www.labnol.org/files/linking.pdf), [Google Pay](https://developers.google.com/pay/india/api/android/in-app-payments) |
| Google Play target level | API 36 since 31-08-2026 | Target is 36 | [Google Play help](https://support.google.com/googleplay/android-developer/answer/11926878) |
| 16 KB memory pages | Needed for updates; Google blocks updates without it from 01-02-2027 | NDK 29 builds them; `cargo xtask build-apk` checks every 64-bit library | [Android developers](https://developer.android.com/guide/practices/page-sizes) |
| Data protection law (DPDP) | Main duties from about 13-05-2027. Detailed breach report within 72 hours | The app sends no data. See `docs/security/threat-model.md` | [Taxmann](https://www.taxmann.com/), [Bar and Bench](https://www.barandbench.com/) |
| WhatsApp Business prices | From 01-10-2026: 1,000 free service messages a month for each number, then ₹0.115 each | Not in R1. For R5 and R6 | [Business Standard](https://www.business-standard.com/), [Best Media Info](https://bestmediainfo.com/) |

The links go to the site where the fact was read. The rate rows in `crates/compliance_in/data/tax_rules.json` name the notification for each rate.

## Tool versions

Rust 1.100.1, Kotlin 2.5.0, Android Gradle plugin 9.5.3, Gradle 9.9.4, Compose BOM 2026.12.00, NDK 29.0.14206865, UniFFI 0.33.0, rusqlite 0.44.0 with SQLCipher, krilla 0.8.2. Exact versions of all Rust parts are in `Cargo.lock`.
