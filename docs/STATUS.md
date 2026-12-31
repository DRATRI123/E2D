# Status

Release in work: **R3: purchases, stock and accounts**. R2 waits for the owner's 7 days in the shop. Updated 2026-12-31.

The words mean (SPEC section 33): **Testing** = automated tests pass, waiting for a check on a real phone. **Verified** = checked on a real phone. Nothing is Verified yet, because no real phone was available. The owner's test is in [PHONE_TEST.md](PHONE_TEST.md).

## Release exit tests

| Release | Exit test | Result |
|---|---|---|
| R0 | V1 to V6 pass | Passed: `crates/domain/tests/spec_values.rs` |
| R0 | UI choice recorded with measurements | [ADR 0001](adr/0001-ui-framework.md), provisional: emulator only |
| R1 | Scenario 1 on a phone in airplane mode | Passed on an Android 11 emulator in airplane mode. **Open: a real phone** |
| R2 | The owner bills a real shop for 7 days and daily totals match a manual count | **Open.** Part C of [PHONE_TEST.md](PHONE_TEST.md). Only the owner can do this |

## New in R2

| Feature | Status | Test evidence | Known limits |
|---|---|---|---|
| Quotation, estimate, pro forma, order, challan; turn one into the next, also in parts | Testing | Scenario 6, `documents.rs`, emulator | |
| Credit note and debit note | Testing | Scenario 4: part returns add up to the bill to the paisa; emulator | Warning about the last day for GST comes with the R3 screens |
| Charges, notes, due date, terms, held bills | Testing | Storage tests, emulator | |
| Sales to SEZ and outside India, LUT | Testing | Storage tests | Rupees only. **Accountant should check** |
| Split and part payments, advance, refund, write-off, undo of a payment | Testing | Scenario 3, thousands of random actions with the books equal | |
| Statement and earlier balance of a customer | Testing | Storage tests, emulator | |
| UPI code with the amount left today | Testing | Device test reads the drawn code back | Not tried with a real UPI app. Payment is never confirmed by itself |
| Print A4, A5, 80 mm, 58 mm; logo, signature picture, colour | Testing | `render` tests, device tests draw the receipt | No real paper printed yet |
| Receipt printer over Bluetooth | Implemented | The picture data is tested, the printer is not | Needs a real printer. Not every model will work |
| Home: month, profit, dues, own order of buttons | Testing | Compared with the accounts in a test, emulator | Products without a purchase price count as full profit |
| Reports with compare, PDF, Excel and CSV | Testing | A test compares all totals with the accounts | Screen shows 500 rows, the file has all |
| Expenses | Testing | Storage tests | |
| Import from Excel or CSV with check, error file and undo | Testing | `import.rs`, device test through the screens | Phone's own file screen not tried: the emulator has none |
| Encrypted backup, recovery key, daily copy to a folder, restore, undo restore | Testing | `backup.rs`, device tests, also with a folder that damages files | Real memory card, USB and cloud folders not tried. Large files: about 16 KB for each bill, see [benchmarks](benchmarks.md) |
| Move from R1 to R2 without losing data | Testing | `upgrade.rs` from the real R1 database; R1 app updated on the emulator | |
| Several GST registrations | Testing | Storage tests | |
| Sample business | Testing | Device test: it never touches real data | |

## From R1

| Feature | Status | Test evidence | Known limits |
|---|---|---|---|
| GST math, discounts, round-off, returns | Testing | V1 to V6, property tests, 40,000 random bills equal to a second calculator in Python | |
| Which tax applies: same state, other state, walk-in, composition, not registered, exempt, old rates | Testing | `compliance_in` tests, scenario 13 | Reverse charge comes in R3 |
| GSTIN and state check | Testing | Unit tests with the check digit | It checks the form of a GSTIN, not whether it is active |
| Business setup, "set up later" | Testing | Emulator, on-device test | |
| Products, second name, barcode, MRP check, archive | Testing | Storage tests, emulator | |
| Search by sound, English letters find Hindi names and the reverse | Testing | `domain` search tests | |
| Stock: opening, sale, correction with reason, low stock | Testing | Scenarios 1, 5, 12 | One place of stock until R3 |
| Customers with amount owed | Testing | Storage tests, emulator | |
| Bill: item and bill discounts, free quantity, reason for the tax, sale below stock with a reason | Testing | Scenarios 1, 13, emulator |  |
| Bill numbers for each device and financial year | Testing | Scenario 19 | |
| Part payment and full payment | Testing | Scenario 2, emulator |  |
| Cancel a bill | Testing | Scenario 5, `documents.rs` | Bills that have a credit note must have that cancelled first |
| Double-entry journal for every action | Testing | 10,000 random actions, trial balance stays equal | No accounts screen until R3 |
| PDF bill in English, Hindi or both; view and share | Testing | `render` tests, looked at on the emulator | Letters other than English and Hindi print as "?" |
| Home: sales, received, to receive, 7 days, low stock | Testing | Storage tests, emulator | |
| English and Hindi app | Testing | Build stops if a text is missing | **Hindi needs a check by a Hindi speaker** |
| Light, dark, 200% letters | Testing | Looked at on the emulator | |
| App lock with PIN | Testing | Storage tests, emulator | A lost PIN cannot be recovered |
| Fingerprint or face | Implemented | None yet: the emulator image has no sensor | Needs a real phone |
| Barcode scan | Testing | On-device test reads drawn EAN-13, EAN-8, Code 128 and QR codes; camera picture opens on the emulator | Focus and light need a real phone |
| Bluetooth test print | Implemented | None yet | Needs a real phone and printer |
| Screen readers (TalkBack) | Implemented | Every control on the main screens has a name in the accessibility tree | TalkBack itself needs a real phone |
| Encrypted database, key in Android Keystore | Testing | File is unreadable without the key; wrong key refused | |
| Save all or nothing | Testing | Failure forced at every write; process killed 12 times | |
| Check my data | Testing | Finds 4 kinds of damaged totals in a test | Takes about 8 seconds with 100,000 bills on a computer, longer on a phone. See [benchmarks](benchmarks.md) |
| Outbox and audit row for every action | Testing | Storage tests | Nothing is sent until R4 |

## R3 so far (no screens yet)

| Feature | Status | Test evidence | Known limits |
|---|---|---|---|
| Suppliers, order, goods receipt in parts, bill, return, payments | In development | `purchases.rs`: scenarios 7 and 13 | No screens yet |
| Reverse charge with own invoice | In development | `purchases.rs` | Only whole cancelling. **Accountant should check** |
| Batches, expiry, first to expire first, serial numbers | In development | `store_room.rs`: scenario 15 | No screens yet |
| Units, sets, store rooms, transfers, stock count, average or first in first out | In development | `store_room.rs` | No screens yet |
| Price lists, buy-and-get-free, coupons, credit limit, cash shift | In development | `selling.rs` | No screens yet |
| Entries by hand, own accounts, bank statement matching, cheques, locked periods, year end | In development | `books.rs` | No screens yet |
| GSTR-1 file, GSTR-3B working, GST on purchases, limits by date | In development | `gst.rs`: all taxes equal the ledger to the paisa | Not tried on the portal. **Accountant should check** |
| E-invoice and e-way bill files, IRN, QR and e-way number on the bill | In development | `gst.rs` | Not tried on the portals. Try one bill first |
| Pharmacy: composition, schedule, prescription, H1 register, substitutes, goods near expiry, licences on bills | In development | `medicine.rs` | **A pharmacist must confirm the rules** |
| Ayurveda: classical or proprietary, book, ingredients, label points, risky words, loss by drying | In development | `medicine.rs` | **An adviser must confirm** |
| Batch, expiry, maker, MRP, serial number on bills; packing list | In development | `render` tests, looked at | |
| Warning for a GST credit note after 30 November | In development | `gst.rs`, `limits.rs` | |
| 19 new reports: trial balance, balance sheet, cash flow, day book, purchases, batches, expiry, what to order | In development | `reports.rs`: all agree with the ledger | No screens yet |

## Not in R2

Purchases, suppliers, batches, expiry, accounts screens and GST returns (R3). Server, sync, staff and online backup (R4). Reminders by message (R5, R6). The app shows none of these.
