# Facts checked for this release

Checked on 2026-12-30. Laws and prices change: check again before each release. Nothing here is legal or tax advice. **Please confirm with your accountant.**

| Topic | What we found | Effect on the app | Source |
|---|---|---|---|
| Medicines, HSN 3003/3004, Ayurvedic too | 5% from 22-09-2025. Some food supplements stay at 18% | Tax category "Medicines" with dated rows. The owner chooses the category for each product | [GST Council FAQ and press notes](https://gstcouncil.gov.in/), [Tally Solutions](https://tallysolutions.com/) |
| Main GST rates | 5%, 18% and 40% from 22-09-2025. 12% and 28% ended | Old rates are kept with an end date for old bills | 56th GST Council, September 2025 |
| E-invoice changes | A GSTN advisory of 16-10-2026 adds the codes RCMDOM and RCMIMP and format INV-01 version 1.2 from 01-01-2027. Our sources do not agree on the live date | Not in R1. Check the official portal again before R3 and R7 | [taxguru.in](https://taxguru.in/), [sovos.com](https://sovos.com/) |
| Google Play target level | API 36 since 31-08-2026 | Target is 36 | [Google Play help](https://support.google.com/googleplay/android-developer/answer/11926878) |
| 16 KB memory pages | Needed for updates; Google blocks updates without it from 01-02-2027 | NDK 29 builds them; `cargo xtask build-apk` checks every 64-bit library | [Android developers](https://developer.android.com/guide/practices/page-sizes) |
| Data protection law (DPDP) | Main duties from about 13-05-2027. Detailed breach report within 72 hours | R1 sends no data. See `docs/security/threat-model.md` | [Taxmann](https://www.taxmann.com/), [Bar and Bench](https://www.barandbench.com/) |
| WhatsApp Business prices | From 01-10-2026: 1,000 free service messages a month for each number, then ₹0.115 each | Not in R1. For R5 and R6 | [Business Standard](https://www.business-standard.com/), [Best Media Info](https://bestmediainfo.com/) |

The links go to the site where the fact was read. The rate rows in `crates/compliance_in/data/tax_rules.json` name the notification for each rate.

## Tool versions

Rust 1.100.1, Kotlin 2.5.0, Android Gradle plugin 9.5.3, Gradle 9.9.4, Compose BOM 2026.12.00, NDK 29.0.14206865, UniFFI 0.33.0, rusqlite 0.44.0 with SQLCipher, krilla 0.8.2. Exact versions of all Rust parts are in `Cargo.lock`.
