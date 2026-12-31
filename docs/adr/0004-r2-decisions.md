# ADR 0004: Decisions of release R2

Status: accepted. Date: 2026-12-31.

## Money

| Choice | Reason |
|---|---|
| Every payment, credit note, advance and write-off is a credit. Every bill, debit note, earlier balance and refund is a debit. The table `settlements` says which credit paid which debit | One rule answers "what is left?" for all documents. An undo adds a negative row; nothing is changed or deleted |
| Money that is not used for a bill is an advance: account 2000, a debt of the shop, not income | SPEC section 16 |
| A walk-in buyer has no account. Their payment is always used in full, and a credit note is paid back at once | There is nobody to keep an advance for |
| A bill that was closed partly by a return or write-off says "Settled", not "Paid" | "Paid" must mean that money came |
| Cancelling a paid bill asks: keep the money as an advance, or give it back | Replaces the R1 rule that such a bill cannot be cancelled |
| The earlier balance from before the app is its own document with its own number | It can be paid like a bill, but it is not a sale |

## Documents

| Choice | Reason |
|---|---|
| All documents share one table and one code path. A letter after the number shows the kind: Q quotation, S order, D challan, C credit note, R receipt | Bills keep plain numbers |
| A document can become only a later kind: quotation, order, challan, bill | No loops. Both sides show the link |
| A document that others were made from cannot be cancelled first | Stock and money of the later document would hang in the air |
| Goods on a challan move to the account "Goods with customers". Their cost becomes an expense only with the bill | A challan is not a sale |
| Special sales to a SEZ or outside India work with IGST or under a LUT. A business that is itself in a SEZ is not covered | Rare for the first users. Please confirm with your accountant |
| Several GST registrations are places of one business. Each has its own numbers, bills and stock. Dues, payments and profit cover the whole business | Numbers and returns belong to one GSTIN; a customer owes the owner |

## Printing

| Choice | Reason |
|---|---|
| Bank, UPI ID, logo, signature, terms and earlier balance are stored with each final bill | An old bill must say what it said on its day |
| Paper, colour and what is shown come from the present settings | They change the look, not the content. The same settings always give the same file |
| Receipt printers get a picture, in strips of 128 dots | Most of these printers have no Hindi letters and little memory |
| The UPI code asks for what is left today, also on a second print. The amounts printed as text stay as on the first day. It never marks a bill as paid | Nobody pays twice by scanning an old bill. A scan is not proof of payment |
| A damaged logo is left out and the bill still prints | The bill matters more |
| QR codes are made by `qrcodegen` (MIT, no other parts, about 1,000 lines) | Small and widely used |

## Backup

| Choice | Reason |
|---|---|
| The backup is a full copy of the database with its own random key. That key is locked twice: by the password and by a recovery key | The phone's own key never leaves the phone. Either one opens the file |
| Argon2id with 64 MB for the password | Slows down guessing, and still works on a phone with 3 GB |
| Every backup is opened and checked before it counts. The copy in the chosen folder is read back and compared | SPEC section 25 |
| Restore works in a separate file and swaps at the end. The old data stays as a safety copy that can be brought back | A bad file cannot harm present data |
| After a restore, bills get a new number series | The lost phone may have made bills after the backup. No number is used twice |
| The daily backup runs when the app is opened, not in the background | Phones stop background work of many makers. Home warns when the last backup is old |
| Folders are chosen with Android's own folder screen | No Google account and no INTERNET permission needed. A server backup comes in R4 |

## Reports, import, sample business

| Choice | Reason |
|---|---|
| Reports are descriptions in one file, and one test compares their totals with the accounts | A new report needs no new screen |
| The screen gets the first 500 rows; a file gets all | The phone stays quick with 100,000 bills |
| Excel files are written by `rust_xlsxwriter`, read by `calamine`; `csv` for CSV (all MIT or Apache) | Pure Rust, also usable on the desktop |
| Text that starts like a formula is made harmless in every file | A customer name must not run in Excel |
| The import preview does the real work and then takes it back | The preview can never say something else than the import |
| The sample business is a separate database, made new each time and deleted when closed | It can never mix with real data |
