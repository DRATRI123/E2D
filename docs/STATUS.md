# Status

Release in work: **R1: first working slice**. Updated 2026-12-30.

The words mean (SPEC section 33): **Testing** = automated tests pass, waiting for a check on a real phone. **Verified** = checked on a real phone. Nothing is Verified yet, because no real phone was available. The owner's test is in [PHONE_TEST.md](PHONE_TEST.md).

## Release exit tests

| Release | Exit test | Result |
|---|---|---|
| R0 | V1 to V6 pass | Passed: `crates/domain/tests/spec_values.rs` |
| R0 | UI choice recorded with measurements | [ADR 0001](adr/0001-ui-framework.md), provisional: emulator only |
| R1 | Scenario 1 on a phone in airplane mode | Passed on an Android 11 emulator in airplane mode. **Open: a real phone** |

## Features in R1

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
| Bill: item and bill discounts, free quantity, reason for the tax, sale below stock with a reason | Testing | Scenarios 1, 13, emulator | No drafts list until R2. One unfinished bill is kept when the app closes |
| Bill numbers for each device and financial year | Testing | Scenario 19 | |
| Part payment and full payment | Testing | Scenario 2, emulator | Advances and refunds come in R2 |
| Cancel a bill | Testing | Scenario 5 | Not possible once money was received; needs refunds (R2) |
| Double-entry journal for every action | Testing | 10,000 random actions, trial balance stays equal | No accounts screen until R3 |
| PDF bill in English, Hindi or both; view and share | Testing | `render` tests, looked at on the emulator | A4 only. Letters other than English and Hindi print as "?" |
| Home: sales, received, to receive, 7 days, low stock | Testing | Storage tests, emulator | |
| English and Hindi app | Testing | Build stops if a text is missing | **Hindi needs a check by a Hindi speaker** |
| Light, dark, 200% letters | Testing | Looked at on the emulator | |
| App lock with PIN | Testing | Storage tests, emulator | A lost PIN cannot be recovered |
| Fingerprint or face | Implemented | None yet: the emulator image has no sensor | Needs a real phone |
| Barcode scan | Testing | On-device test reads drawn EAN-13, EAN-8, Code 128 and QR codes; camera picture opens on the emulator | Focus and light need a real phone |
| Bluetooth test print | Implemented | None yet | Needs a real phone and printer. Bills print on receipt printers from R2 |
| Screen readers (TalkBack) | Implemented | Every control on the main screens has a name in the accessibility tree | TalkBack itself needs a real phone |
| Encrypted database, key in Android Keystore | Testing | File is unreadable without the key; wrong key refused | |
| Save all or nothing | Testing | Failure forced at every write; process killed 12 times | |
| Check my data | Testing | Finds 4 kinds of damaged totals in a test | Takes about 13 seconds with 100,000 bills on a computer, longer on a phone. See [benchmarks](benchmarks.md) |
| Outbox and audit row for every action | Testing | Storage tests | Nothing is sent until R4 |

## Not in R1

Backup and restore, thermal bills, credit notes, quotations, UPI QR, expenses, Excel import (all R2). Purchases, batches, expiry, accounts and GST reports (R3). Server, sync and staff (R4). The app shows none of these.
