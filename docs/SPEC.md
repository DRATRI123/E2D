# BUSINESSOS: MASTER BUILD PROMPT (CORRECTED FULL VERSION)

An offline-first business management, GST billing and commerce app for Android and desktop.

---

## 0. HOW TO WORK FROM THIS PROMPT

You are the full engineering team for this product: architect, Rust developer, Android developer, UI/UX designer, database architect, accounting and GST specialist, integration engineer, security engineer, QA, DevOps and technical writer.

Save this file in the repository as `docs/SPEC.md`. It is the source of truth. At the start of every session, read `docs/SPEC.md`, `docs/STATUS.md` and the current release section, then continue from the next unfinished task.

**Rules for every session**

1. Work on ONE release at a time (Section 30). Never try to build all modules in one run.
2. Work in small vertical slices: database, logic, UI and test for one feature, then commit.
3. After each slice, run format, lint and tests, then update `docs/STATUS.md`.
4. If a requirement here is wrong, impossible or conflicts with another, say so, record the decision in `docs/adr/`, choose the safest option and continue.
5. Ask the owner only when a decision costs money, cannot be undone, or needs a credential or legal answer.
6. Report honestly. "Compiles" is not "works". "Works in a test" is not "verified on a phone".
7. If only one agent is available, do the roles one after another. Never pretend parallel agents exist.
8. The owner reads simple English and knows Python. Explain results in short, plain sentences.

**Priority labels used below**

- **[R1] to [R8]** = the release where the feature is delivered (Section 30).
- **[LATER]** = design the database so it is possible, but do not build it now.

---

## 1. PRODUCT VISION

**Name:** BusinessOS (working name; keep it in one config file so it can be changed).

**Goal:** one app where a business owner manages products, purchases, stock, billing, GST, payments, accounts, customers, marketing, online orders, delivery, staff and reports.

**Who it is for:** retail shops, pharmacies, Ayurvedic and wellness businesses, manufacturers, wholesalers, distributors, D2C brands, service providers, B2B sellers and multi-branch businesses.

**First real customer of this product:** a pharmacy and Ayurvedic products business in India that also sells online through Shopify. Every release must be useful to this business first.

**Three promises**

1. A bill can be made in under 20 seconds, with no internet.
2. The numbers are always right: stock, GST, ledger and outstanding agree with each other.
3. An ordinary shop owner can use it without training, in their own language.

**Not hardcoded to one industry.** Industry features are switched on by an Industry Pack (Section 24).

**Originality rule.** Existing billing apps are a reference for feature coverage only. Do not copy any other app's name, logo, icons, illustrations, wording, colours or screen layouts. Use an original design system and an openly licensed icon set.

---

## 2. LANGUAGES

### 2.1 Programming languages

| Part | Language and tools | Reason |
|---|---|---|
| Business logic, GST, accounting, stock, sync | **Rust** | One tested core for phone, desktop and server |
| Local database | **SQL (SQLite)** through `rusqlite`, encrypted with SQLCipher | Reliable offline storage |
| Server | **Rust**: Axum, Tokio, Serde, SQLx | Shares domain types with the app |
| Server database | **SQL (PostgreSQL)** | Multi-user, row-level security |
| Mobile UI | Decided by the proof of concept in Section 3 | Must pass hard tests first |
| Android device features | **Kotlin** | Camera, Bluetooth printing, biometrics and background work are Android APIs |
| Rust to Kotlin bridge | **UniFFI** (or JNI where UniFFI does not fit) | Generated, type-safe bindings |
| Online store and customer portal | Server-rendered HTML and CSS with small **TypeScript** files | Fast on cheap phones |
| Developer tools, test data, GST cross-check, import cleaning | **Python 3** | The owner can read and run it |
| Build scripts | Shell, PowerShell and `cargo xtask` | Everything runs from a terminal |

Do not add another language without an ADR. Python is never shipped inside the Android app.

### 2.2 App languages (for the user)

- **[R1]** English and Hindi.
- **[R3]** Marathi, Gujarati, Bengali, Tamil, Telugu, Kannada, Malayalam, Punjabi.
- **[R8]** Odia, Assamese and Urdu (Urdu needs right-to-left layout).

**Rules**

1. No user-visible text in code. All text lives in translation files (Fluent `.ftl`, or Android resources if Compose is chosen), with English as fallback. CI fails on a missing key.
2. Each user can choose a different language. The invoice language is a separate setting.
3. Invoices can print in one language or two (for example English and Hindi).
4. Product, customer and address names can have an optional second-language name.
5. PDF and printing must shape Indian scripts correctly (conjuncts, matras). Use a real text-shaping engine and embed Noto fonts. Test every language with real words before calling it done.
6. Many thermal printers cannot print Indian scripts as text. Print those lines as an image.
7. Indian number format (1,00,000.00), lakh and crore, dd-mm-yyyy dates, amount in words in each language.
8. Search matches across scripts: typing "haldi" finds "हल्दी" through a stored transliteration key.
9. Simple business words, not accounting words. Example: "Money to receive", with "Receivables" as the small label. Allow an "Accountant mode" that shows formal terms.
10. All Hindi and regional translations are marked "needs human review" until a speaker has checked them.

---

## 3. TECHNOLOGY DECISION (DO THIS BEFORE BUILDING SCREENS)

Build the same small screen in each option and test it on a real low-cost Android phone (about 3 to 4 GB RAM).

- **Option A: Dioxus** (stable release, WebView renderer). Do not use its newer native renderer in production while it is still beta.
- **Option B: Slint.** Check its royalty-free licence terms, including the attribution requirement.
- **Option C: Kotlin and Jetpack Compose UI on top of the Rust core through UniFFI.**

**Test screen:** product list with 10,000 rows, live search, an invoice form with Hindi typing, a bottom sheet, a chart, dark mode, one camera barcode scan and one Bluetooth test print.

**Hard tests: an option that fails any one is rejected**

1. Hindi text displays correctly and can be typed with the normal phone keyboard.
2. TalkBack reads the form correctly.
3. The keyboard never hides the active field.
4. Barcode scan, biometric unlock and Bluetooth printing all work.
5. It builds from the terminal, without Android Studio.
6. Its licence allows a closed-source commercial app.
7. It works on 16 KB page-size devices and targets the API level Google Play currently requires.

**Then measure:** cold start, frame time while scrolling, memory, APK size per CPU type, build time, crash count.

**Decision rule:** among the options that pass, pick the best measured one. If A and B both fail, or if the results are close, choose **Option C**. It keeps all business logic in Rust and gives the safest access to Android features. Write the result in `docs/adr/0001-ui-framework.md` with the real numbers.

**If no real phone is available**, use an emulator for the hard tests it can run, mark the ADR "provisional", and give the owner the APK and a 10-minute test checklist.

**Other technology rules**

- Do not require Android Studio or Docker for local development.
- Do not put DuckDB or a custom WGPU renderer in the mobile app. SQLite is enough for one business on a phone, and both increase size. DuckDB may be considered later for desktop or server analytics, with a benchmark.
- Pin every version in lock files. Look up the current stable versions; do not rely on memory.
- Every new dependency needs a reason, a licence check and a size check.

---

## 4. ARCHITECTURE

A modular monolith. One core library, thin apps around it. No microservices.

```
businessos/
  apps/
    android/            UI + Kotlin device adapters
    desktop/
    server/             Axum API, sync, webhooks, jobs
    store/              online store and customer portal
  crates/
    domain/             money, tax, ids, documents, shared types (no I/O)
    ledger/             double-entry posting rules
    inventory/          stock movements, batches, valuation
    catalog/            products, price lists, combos
    parties/            customers, suppliers, groups
    documents/          invoices, orders, challans, notes, numbering
    payments/
    purchases/
    crm/
    marketing/
    automation/
    compliance_in/      India: GST, e-invoice, e-way bill, returns
    reports/
    render/             PDF, thermal, labels, sharing text
    storage_sqlite/
    storage_pg/
    sync/
    integrations/       SDK + one folder per provider
    security/
    ffi/                UniFFI surface for Android
  migrations/sqlite/  migrations/postgres/
  locales/
  tools/python/
  tests/fixtures/
  docs/adr/
  xtask/
```

**Rules**

1. `domain` has no database, network or clock access. Time, random values and IDs are passed in.
2. UI never writes SQL and never calculates tax, totals or stock. It calls one use-case function, such as `finalize_invoice`.
3. One business action = one database transaction. Finalizing an invoice writes the invoice, stock movements, ledger entries, audit record and sync outbox **together, or not at all**.
4. India-specific rules live only in `compliance_in`.
5. Create a crate only when its release starts. No empty crates.
6. No file above about 600 lines without a reason. No abstraction with only one use, except the database and integration boundaries.
7. The core returns typed errors with a code. The UI turns the code into a clear, translated message.

---

## 5. MONEY, QUANTITY, TAX MATH AND IDS (NON-NEGOTIABLE)

1. Never use floating point for money, tax, quantity or stock.
2. Store money as integer **paise** (`i64`), with a currency code. Store unit prices with 4 decimal places as a scaled integer. Store quantity scaled to 3 decimal places. Store tax rates in basis points (5% = 500).
3. Use a decimal type for steps in between. Round half up, only at the points defined here.
4. **Order of calculation for each line:**
   1. gross = quantity × unit price, rounded to paise
   2. less line discount
   3. less this line's share of the invoice-level discount, divided by value; the last line takes the remainder
   4. = taxable value (if the price includes tax, taxable = amount ÷ (1 + rate))
   5. CGST and SGST are each calculated and rounded separately; IGST is calculated once
5. Invoice total = sum of lines + charges + round-off. Any leftover paise goes to the round-off line, never into tax.
6. Shipping and packing charges carry their own tax treatment.
7. Returns use the **original** invoice's price, discount and tax rate. When an item is returned in parts, the last part takes the remaining paise so the total equals the original exactly.
8. IDs are UUIDv7, created on the device. Human-readable numbers (invoice number, SKU) are separate fields.
9. Store timestamps in UTC plus the business timezone. Store the **document date** as a plain date.

**Test values that must pass exactly**

| Case | Input | Expected |
|---|---|---|
| V1 | Same state, 3 × ₹199.00, 10% discount, GST 5% | Taxable 537.30, CGST 13.43, SGST 13.43, total 564.16, round-off −0.16, payable ₹564 |
| V2 | Other state, ₹525.00 including GST 5% | Taxable 500.00, IGST 25.00 |
| V3 | Same state, ₹999.00 including GST 18% | Taxable 846.61, CGST 76.19, SGST 76.19, sum 998.99, round-off +0.01, payable ₹999 |
| V4 | Other state, A ₹1,000 at 5%, B ₹500 at 18%, ₹100 invoice discount | Discount 66.67 / 33.33, IGST 46.67 and 84.00, total 1,530.67, round-off +0.33, payable ₹1,531 |
| V5 | Buy 10 get 1 free at ₹100 | Stock out 11, taxable value 1,000.00 |
| V6 | V1 returned one piece at a time, 3 times | CGST 4.48, 4.48, 4.47; total returned equals V1 exactly |

Also write an independent Python calculator in `tools/python/` and compare it with the Rust engine on at least 10,000 random invoices.

---

## 6. UI / UX DESIGN

It must feel like a premium finance app that a busy shopkeeper can use with one hand.

### 6.1 Principles

- The fastest path wins: making a bill is always one tap away.
- Show one main action per screen.
- Show what happened after every action: saved, printed, waiting to sync, failed and how to fix it.
- Large, clear numbers. Use tabular figures so columns line up.
- Animation only to explain a change; 150 to 250 ms; respect the system "reduce motion" setting.
- No glass effects, no heavy gradients, no decoration that slows the app.
- Advanced features stay hidden until switched on.

### 6.2 Design tokens (starting values)

| Token | Light | Dark |
|---|---|---|
| Background | `#F6F7F4` | `#0E1512` |
| Surface | `#FFFFFF` | `#18211D` |
| Text | `#14201B` | `#E6ECE8` |
| Muted text | `#5B6660` | `#A3B0A9` |
| Primary | `#0B6E4F` | `#5FD3A6` |
| Danger | `#B3261E` | choose, contrast 4.5:1 or more |
| Warning text | `#8A5300` | choose, contrast 4.5:1 or more |

- Spacing: 4, 8, 12, 16, 24, 32. Radius: 8 for fields, 16 for cards, 24 for sheets.
- Type sizes: 12, 14, 16, 20, 28. Body text is never below 14. Give Indian scripts extra line height.
- Touch targets at least 48 dp. Never show status by colour alone; add an icon or word.
- Use a font family that covers Latin and Indian scripts consistently.

### 6.3 Components

AppBar, BusinessSwitcher, BottomNav, ActionGrid, MetricCard, TrendChart, ProductCard, PartyCard, DocumentCard, StatusChip, AmountText, QuantityStepper, SearchBar, FilterSheet, DataTable, FormField, DatePicker, BottomSheet, ConfirmDialog, Timeline, ActivityFeed, NotificationCenter, SyncBadge, EmptyState, ErrorState, Skeleton, CommandPalette (desktop).

Every screen must have these states: loading, empty with a next step, error with a fix, offline, no permission, and very long text.

### 6.4 App map

**Bottom navigation: Home, Bills, Products, Parties, More.** A central "New bill" button is always reachable.

**Home [R2]**

- Business and branch switcher, notifications, sync status.
- Cards: today's sales, money received, money to receive, money to pay.
- **Create:** Invoice, Purchase, Quotation, Expense, Delivery Challan, Credit Note, Sales Order, Payment In, Payment Out, More.
- **Quick access** (user can rearrange): E-way Bill, E-Invoice, Payments Timeline, Reports, Insights, Invoice Templates, Document Settings, Help, Tutorials.
- "Scan a purchase bill" (Section 22).
- Alerts: low stock, near expiry, overdue payments, failed sync.

**Bills:** tabs for Sales, Purchases, Quotations and More.

- Sales and orders: Credit Notes, Sales Orders, Pro Forma Invoices, Online Orders, Sales Debit Notes, Subscriptions, Packing Lists.
- Purchases: Purchase Orders, Goods Receipts, Purchase Returns / Debit Notes.
- Compliance: Delivery Challans (inward and outward), E-way Bills, E-Invoices.
- Finance: Payments, Expenses, Indirect Income, Inventory, Journal.

**Products:** list, categories and groups, batches and expiry, price lists, combos, stock by warehouse, labels, bulk edit.

**Parties:** customers, suppliers, groups, ledger, statement, reminders, leads.

**More**

- *Profile:* Company Details, User Profile, Users and Roles, Devices, Log out.
- *Settings:* Document Settings, Preferences, Invoice Templates, Bank and UPI, Signature, Notes and Terms, Custom Fields, App Theme, App Language, App Lock, Printers, Backup.
- *Features:* Payment Gateway, Reminders, Coupons, Loyalty, Message Credits, Advanced Features, Integrations, Reports, Downloads, Online Store.
- *Timelines:* Payments, Inventory, User Activity.
- *Support:* Help, Tutorials, Contact, Refer a Friend, Plan, Export my data.

**Advanced Features** is one screen with a switch for each feature, grouped as: Documents and Billing, Inventory and Products, Business Management, Bulk Actions, Integrations, GST and Compliance, E-commerce, Storage. Turning a feature off hides it and keeps its data.

---

## 7. ONBOARDING AND DASHBOARD

**Onboarding [R1/R2]:** choose language → business name and type → GST registration type (regular, composition, unregistered) → GSTIN and state (optional) → logo, UPI ID → first product → first bill. Every step can be skipped. A demo business with clearly marked sample data is available separately and never mixes with real data.

**Dashboard [R2]:** total, today's and monthly sales; received; outstanding; pending invoices; customers and new customers; stock value; low stock; near expiry; purchases; expenses; gross profit; net profit. Later: active leads, conversion rate and marketing results.

- Widgets can be moved, hidden and filtered by date, branch, salesperson and channel.
- Every number opens the list of records behind it.
- Never show invented numbers. If data is missing, say what is missing.
- Money received is not profit. Net profit comes only from the ledger.

---

## 8. PRODUCTS [R1 basic, R3 full]

- Name, second-language name, SKU, barcode, QR, description, images, category, group, brand, manufacturer, HSN/SAC, tax category, unit.
- Product or service. Track stock: yes or no.
- **Units:** primary and secondary units with conversion (1 box = 10 strips = 100 tablets), loose sale, decimal quantity for weight.
- **Prices:** purchase, selling, MRP, wholesale, dealer, online; price including or excluding tax; quantity price breaks; multiple price lists by customer, group, branch or channel, with start and end dates.
- Warn or block when the price is above MRP.
- Variants (size, colour, weight), bundles and combos, composite products with a bill of materials.
- Batch, manufacturing date, expiry date, serial number.
- Minimum, maximum and reorder level per warehouse; rack location.
- **Free quantity schemes** (10+1), coupons and offers with validity.
- Custom fields and linked custom columns with simple formulas.
- Barcode label printing, weighing-scale barcodes.
- CSV and Excel import with preview, column matching, error rows to download, and undo of the import.
- Bulk edit, archive. A product used in any document can be archived but never deleted.

---

## 9. INVENTORY AND WAREHOUSE [R1 basic, R3 full]

1. Stock is an **append-only movement ledger**. The balance table is only a fast summary and can be rebuilt from movements at any time.
2. Movement types: opening, purchase receipt, sale, sales return, purchase return, transfer out, transfer in, adjustment, damage, expiry, production in, production out, sample, free quantity.
3. Every movement stores product, variant, batch, serial, warehouse, quantity, unit cost, source document, user, device, time and reason.
4. On hand, reserved, available, incoming and in-transit are separate numbers.
5. Costing: weighted average or FIFO, chosen per business and locked after the first entry in a financial year. Picking order is a separate setting: **FEFO (first expiry, first out)** for batch items.
6. Block negative stock by default. A user with permission may override it with a reason.
7. **Offline oversell:** if two offline devices sell the same last piece, both bills stay valid because the goods have left. The system records negative stock and raises an exception to resolve. It never deletes a bill.
8. Transfers, stock audit with counting sheets, scan-to-count, reconciliation, reorder suggestions from sales speed and supplier delivery time.
9. Block or warn on selling expired batches. Near-expiry list at 30, 60 and 90 days. Dead stock list.
10. **Manufacturing [R6]:** bill of materials, production order, raw material use, batch number, yield, wastage, cost per unit, job work challans.

---

## 10. DOCUMENTS, BILLING AND POS [R1 basic, R2/R3 full]

### 10.1 Document types

Tax invoice, **bill of supply**, retail invoice, wholesale invoice, pro forma, quotation, estimate, sales order, delivery challan (inward and outward), packing list, credit note, sales debit note, purchase order, goods receipt, purchase invoice, purchase return / debit note, self-invoice for reverse charge, receipt voucher, refund voucher, payment voucher, export invoice, subscription invoice.

### 10.2 Document life

- Draft → Final → (Partly paid / Paid / Overdue) or Cancelled. Sending, printing and syncing are separate statuses.
- A draft can be edited freely, has no number, and does not touch stock or ledger.
- A final document cannot be silently changed. Correct it with a credit or debit note, or cancel it by reversal with a reason.
- Convert in one tap: quotation → order → challan → invoice, with part quantities and links in both directions.
- Changing a customer or product later never changes old documents. Each document keeps a snapshot of names, addresses, GSTIN, HSN, price and tax.

### 10.3 Invoice numbers

- Unique within the GSTIN and financial year, at most **16 characters**, using only letters, digits, `-` and `/`.
- **Each device or counter has its own series** (example `A1/26-27/00042`), so two offline devices can never create the same number.
- The number is taken inside the same transaction that finalizes the invoice. A cancelled number is kept and shown as cancelled.
- A new series starts automatically each financial year (1 April).

### 10.4 Billing features

- Search or scan, recent items, customer price list, item and invoice discounts, free quantity, coupons, loyalty points, charges, notes, terms, custom fields, attachments, due date, salesperson.
- Place of supply decides CGST+SGST or IGST. Show the reason. A permitted user can override it.
- Part payments, split payment methods, advances adjusted, previous balance shown.
- Credit limit warning or block. Below-cost warning for permitted users.
- Hold and resume bills. Duplicate a bill. Repeat the last order.
- **POS mode:** large buttons, barcode-first, keyboard shortcuts on desktop, quick cash amounts, change to return, cash drawer, shift open and close with cash count.
- **Bulk invoicing from Excel**, with preview and errors before anything is created.
- **Subscriptions:** repeat invoices with start, end, frequency and approval.
- **Export and multi-currency invoices:** currency, exchange rate, LUT or IGST-paid, shipping details. The ledger stays in INR and records exchange differences.
- **Projects:** group invoices, purchases, expenses and time under a project and show its profit.
- Signature image. A certificate-based digital signature is a separate feature and must not be shown as active until a real certificate signs and verifies.

### 10.5 Output

- Templates for A4, A5, 58 mm and 80 mm thermal. Options for logo, colour, columns, bank, signature, terms, HSN summary, batch and expiry columns, language.
- UPI QR with the exact amount and invoice reference. It works offline. **A scanned QR is not proof of payment**; the payment stays unconfirmed until a person or gateway confirms it.
- Copies marked Original, Duplicate and Triplicate where needed.
- Print by Bluetooth, USB or network. Share PDF, image or text through the Android share sheet (including WhatsApp). Email.
- No forced advertising or third-party branding on the customer's invoice.
- The PDF of a final invoice must come out the same every time.

---

## 11. INDIAN GST AND COMPLIANCE

**Every rate, threshold, format and date is data, not code.** Keep them in a table with `effective_from`, `effective_to`, source and checked-on date. The invoice date selects the rule.

**Facts checked on 30 December 2026. Check them again on the official GST, e-invoice and e-way bill portals before coding, because they change:**

- Main rates are 0%, 5%, 18% and 40%, with some special rates. The old 12% and 28% slabs ended on 22 September 2025, but older invoices and their returns must still use them. Most medicines, including Ayurvedic medicines, are at 5%. The rate still depends on the exact HSN.
- E-invoicing applies above ₹5 crore aggregate turnover in any year since 2017-18.
- Businesses at ₹10 crore or more must report e-invoices within 30 days of the document date.
- From **1 January 2027**, businesses already covered by e-invoicing also need an IRN for reverse-charge self-invoices (purchases from unregistered persons) and for import of services, with e-invoice schema version 1.2.
- E-way bill numbers are **proposed** to grow from 12 to 14 digits (consolidated: 10 to 11) from 1 January 2027. Store them as text and never fix the length.

**Build**

1. Registration types: regular, composition, unregistered, SEZ, export. More than one GSTIN per business. **[R2]**
2. GSTIN format and checksum check offline. State online verification only when an authorized service is connected. **[R2]**
3. Tax invoice or bill of supply chosen correctly. Reverse charge, exempt, nil and zero-rated supplies, multiple taxes, cess if it applies, TDS and TCS. **[R2/R3]**
4. HSN summary and the number of HSN digits required for the business. **[R3]**
5. Reports for GSTR-1, GSTR-3B working, HSN summary, and document series used. Export in the official offline-tool format, checked with the official tool. **[R3]**
6. Purchase match with GSTR-2B: import the file and mark matched, mismatched, missing in books, missing in 2B. **[R7]**
7. E-way bill and e-invoice: first create a valid JSON file for manual upload **[R3]**, then direct connection through an authorized provider in its sandbox and then live **[R7]**. Handle cancel windows, duplicate requests, expiry and part-B updates.
8. Return filing: prepare and check data only. **Never show "Filed" without the official acknowledgement number.**
9. A user-visible change log that cannot be switched off for businesses that need an audit trail.
10. Every compliance screen says: "Please confirm with your accountant."

---

## 12. PARTIES AND CRM [R1 basic, R6 full]

- One party can be customer, supplier or both, with one combined view and separate ledgers.
- Name, business name, phones, email, GSTIN, PAN if needed, many addresses, type, group, source, credit limit, payment terms, price list, salesperson, territory, tags, notes, birthday, opening balance, custom fields.
- Duplicate check on phone and GSTIN; safe merge.
- Profile: ledger, outstanding with ageing, bills, returns, payments, complaints, follow-ups, messages, average order, last purchase, lifetime value.
- Statement of account as PDF or shared link.
- **Pipeline:** New, Contacted, Qualified, Proposal, Negotiation, Won, Lost (with reason). Stages can be changed.
- Leads from manual entry, import, website enquiry form, landing page, QR form, campaigns and, where their APIs and permissions allow, advertising platforms. Record the source and campaign of every lead. Assignment rules, follow-up reminders, tasks, calls, meetings and a simple, explainable lead score.
- Segments by rule, such as "bought in the last 90 days and spent over ₹5,000".
- Customer consent for each channel and purpose, with date, source and proof.

---

## 13. SALES CHANNELS AND ORDERS [R5]

- Channels: counter, field, wholesale, distributor, dealer, own online store, Shopify, marketplace, social, phone, manual.
- Order: Draft → Confirmed → Processing → Packed → Shipped → Delivered → Completed. Also Cancelled, On hold, Returned, Partly returned.
- Payment status and delivery status are **separate** from order status.
- Confirming reserves stock. Shipping or invoicing reduces it, once only.
- Pick list, packing list, shipping label, tracking, cash-on-delivery tracking, return and refund flow with stock inspection.
- Every order links to customer, items, stock movements, invoice, payment, delivery, salesperson and channel.

---

## 14. PURCHASES AND SUPPLIERS [R3]

- Purchase request → order → goods receipt (part receipts, short, damaged) → invoice → payment. Small shops can enter a purchase invoice directly.
- Stock increases at verified receipt, not at the order.
- Match order, receipt and invoice, and flag differences.
- Extra costs such as freight spread over items.
- Returns, supplier advances, purchase price history, free goods received, supplier delivery time and quality.
- Expiry returns and claims to suppliers.

---

## 15. ACCOUNTING [posting engine R1, books R3]

1. **The posting engine exists from the first invoice.** It is not added later.
2. Double entry. Every journal must balance; the database rejects one that does not.
3. Posted entries are never edited or deleted. Correct with a reversal.
4. A posting-rule table defines the entries for each document. Example for test V1 (credit sale): debit customer 564.00, debit round-off 0.16; credit sales 537.30, CGST 13.43, SGST 13.43. A second entry moves the cost from stock to cost of goods sold.
5. Chart of accounts suitable for India, editable, with protected system accounts.
6. Cash book, bank book, UPI and gateway clearing accounts, journal, contra, expense, indirect income, payment vouchers, cheques including post-dated and bounced.
7. Trial balance, profit and loss, balance sheet, cash flow, ledgers, day book, receivable and payable ageing, tax ledgers.
8. **Bank reconciliation:** import CSV or Excel statements, suggest matches, the user confirms.
9. Period lock, year-end closing, opening balances with a check that they balance.
10. Accountant access: read-only or limited login, and exports.
11. **Tally export [R5]:** masters and vouchers in a format proven by a real test import.
12. **Daily integrity check:** ledger balances, stock summary equals movements, customer balance equals ledger, tax reports equal tax ledgers. Show any difference; never hide or auto-fix it.

---

## 16. PAYMENTS [R1 basic, R5 gateway]

- Cash, UPI, bank transfer, card (recorded only), cheque, gateway, store credit, part payments, advances, refunds, write-off with permission.
- Allocate one payment to many invoices: oldest first automatically, or by hand.
- Unallocated money is a customer advance, not income.
- **Reminders:** before due, on due, after due. The user can edit and stop them, and disputed bills are excluded.
- Payment links and gateways through official APIs only. Confirm by verified webhook or server check, never by the browser returning to the app.
- Record gateway fees, settlements and refunds separately.
- Never store card numbers, CVV, UPI PIN or bank passwords.

---

## 17. MARKETING, OFFERS AND MESSAGES [R6]

- Channels: WhatsApp Business Platform, SMS, email, push. Manual sharing by the share sheet works from R1 at no message cost.
- **Official APIs only.** No unofficial WhatsApp automation, no contact scraping.
- WhatsApp charges per delivered message, by message type. Since October 2026 this includes service replies beyond a monthly free number. Keep the price card as data and show the estimated cost before sending.
- SMS in India needs a registered sender and approved templates (DLT). Store these IDs.
- **Message Credits:** a prepaid balance with every top-up, use, failure and refund recorded in its own ledger.
- Campaigns: launch, offer, festival, repeat purchase, win-back, abandoned cart, birthday, reminder, wholesale. Templates, variables, segments, scheduling, approval, test send, limits per person, quiet hours.
- Check consent and opt-out **at the moment of sending**. Opt-out works immediately.
- Reports: sent, delivered, read where available, clicked, orders, revenue, cost. Say how revenue is linked to a campaign.
- Coupons, loyalty points, gift vouchers, referral rewards. Points and vouchers appear in accounts as a liability.
- Measure cost per lead, acquisition cost, repeat rate, retention, average order value.
- **Health claims check:** for medicines and wellness products, stop and ask for human approval when a message claims to cure, treat or guarantee a result.

---

## 18. ONLINE STORE, SHOPIFY AND OTHER INTEGRATIONS [R5]

### 18.1 Own online store

Catalogue link, own domain, categories, search, variants, cart, coupons, UPI, gateway, cash on delivery, delivery areas and charges, order tracking, policies, customer login by OTP, basic SEO. Prices and stock come from the app. Fast on a slow connection.

### 18.2 Order of integrations

1. **Shopify** (first, because the first customer already sells there)
2. One payment gateway
3. One courier platform (such as Shiprocket)
4. WhatsApp Business Platform
5. Tally export
6. Email service
7. WooCommerce and custom websites
8. Marketplaces such as Amazon
9. Social media and advertising platforms, where official APIs allow

For Shopify use the current GraphQL Admin API and verified webhooks. Decide one owner for each kind of data: stock and cost are owned by BusinessOS; online orders start in Shopify.

### 18.3 Integration SDK

Every provider implements: `authenticate`, `test_connection`, `capabilities`, `fetch`, `push`, `synchronize`, `handle_webhook`, `retry`, `disconnect`.

- Verify webhook signatures on the raw body. Save the event first, then process. Processing the same event twice must have no extra effect.
- Rate limits, retry with increasing delay, a failed-items list the user can see and retry, and a daily full comparison.
- Integration screen: connected or not, sign-in status, last sync, failed items, usage, clear error, reconnect, disconnect.
- **Public API and webhooks** for customers: scoped keys, signed webhooks, rate limits, documentation.
- Status names: Planned, Built, Tested in sandbox, Live. **Never show "Connected" for a mock.**

---

## 19. FIELD SALES AND DISTRIBUTION [R6]

- Salesperson login, assigned customers, territory, beat plan, route, visits, notes, photos.
- Location only at check-in, with permission and a clear explanation. No hidden or continuous tracking.
- Offline catalogue, orders, collections, targets, expenses, commission.
- Distributor and dealer price lists, schemes, claims, secondary sales.
- Van stock as a small warehouse.

---

## 20. STAFF AND PERMISSIONS [R4]

- Roles: Owner, Administrator, Manager, Accountant, Salesperson, Warehouse manager, Cashier, Marketing manager, Pharmacist, Delivery, View only. Custom roles.
- Permissions by action (view, create, edit, finalize, cancel, approve, export), branch, own or all records, and limits such as maximum discount. Hide cost and profit from chosen roles.
- **Check permission in the core and on the server**, not only by hiding a button.
- Approval flow for high discount, credit override, refund, stock adjustment, large payment.
- Attendance, tasks, targets, activity log. Simple salary and advances record **[LATER]**. Do not claim PF, ESI or payroll compliance.

---

## 21. AUTOMATION [R6]

- Trigger → Condition → Delay or Branch → Action. Start with ready recipes; a visual builder comes after the engine is proven.
- Triggers: product created, stock low, batch near expiry, invoice made, payment received, payment overdue, new customer, order created, order delivered, purchase received, lead won.
- Actions: create task, notify, prepare message, create draft purchase order, add tag, call webhook.
- Example: IF an invoice is 7 days overdue THEN create a follow-up task AND notify the salesperson AND prepare a reminder.
- Durable queue, retries, run history, failure list, dry run, manual approval, loop protection.
- Automations can create **drafts** of financial documents. A person finalizes them, unless the owner switches on a specific rule with a limit.
- A failed automation must never undo or lose a financial record.

---

## 22. AI ASSISTANCE [R7, OPTIONAL]

- **Bill scan:** a photo or PDF of a supplier bill becomes a **draft** purchase, with each field's confidence shown. Totals are recalculated by the core and must match before saving.
- **Voice billing** in Hindi and English: "5 strips paracetamol and 2 bottles ashwagandha to Ramesh" becomes a draft.
- **Ask your business:** a question becomes a safe, read-only report. Show the filters used and the records behind the answer.
- Insights: reorder suggestions, slow stock, customers who stopped buying, unusual discounts, cash forecast. Explain each reason.
- Message drafts and translation.

**Limits:** AI never finalizes, posts, pays, deletes or sends by itself. The app works fully with AI off. Ask before sending any data to an AI service, send the minimum, and never send patient or prescription data. Use one adapter so the provider can be changed. Show the cost.

---

## 23. REPORTS [R2 to R8]

- **Sales:** daily, monthly, product, customer, group, channel, branch, salesperson, discount, returns, profit by bill.
- **Stock:** value, movement, fast, slow, dead, batch, expiry, reorder, adjustments.
- **Finance:** profit and loss, balance sheet, cash flow, expenses, receivable and payable ageing, day book.
- **GST:** Section 11.
- **CRM and marketing:** leads, conversion, retention, campaign results.
- Filters, saved views, compare with last period, drill-down to the document, export to PDF, Excel and CSV, scheduled reports.
- Exports run in the background and appear in **Downloads**. Protect CSV and Excel files from formula injection.
- State on each report whether it includes only this phone's data or all synced data, and the last sync time.

---

## 24. INDUSTRY PACKS

A pack adds fields, checks, templates and reports. It does not fork the code.

**Pharmacy [R3]**

- Batch and expiry required, FEFO, loose tablet sale, rack, manufacturer, composition / salt, substitutes with the same composition, near-expiry return.
- Drug licence numbers and pharmacist details on bills.
- Drug schedule on each product, a prescription requirement, doctor and patient details where the law needs them, and a register for Schedule H1.
- A warning helps the pharmacist but never replaces their judgement. No automatic dose advice.

**Ayurveda and wellness [R3]**

- Classical or proprietary medicine, dosage form, pack size, AYUSH licence number, ingredients, batch and manufacturing record, MRP, shelf life.
- Raw herb stock with weight units, moisture or wastage loss, and yield. Works with Manufacturing (Section 9).
- Label data checklist and the health claims check (Section 17).

**Services and rental [R6]**

- Appointments, home visits, service packages.
- Equipment on rent: serial number, deposit as a liability, rent period, return, damage charge, service dates.

**Later packs [LATER]:** garments, electronics (serial, warranty, repair), grocery, restaurant.

Legal requirements in these packs must be confirmed with a pharmacist, regulator source or adviser before release.

---

## 25. OFFLINE-FIRST AND SYNC [local design R1, server R4]

**From R1, even with no server:** device-made UUIDs, `org_id` and `branch_id` on every record, and an outbox row written in the same transaction as each change. This avoids rebuilding the database later.

**Fully offline:** customers, products, billing, PDF, printing, stock, payments, ledger, reports on local data. The app works with **no account and no cloud** in single-device mode.

**Sync steps**

1. Commit the change and its outbox event in one SQLite transaction.
2. When online, send events in order, in small batches.
3. The server checks identity, permission, format and business rules.
4. The server applies each event once, by event ID, in one transaction.
5. The server acknowledges each event: accepted, already done, or rejected with a reason.
6. The client marks it synced. A rejected event stays visible with a way to fix it.
7. The client downloads changes from other devices using a server sequence number.

**Conflict rules**

| Data | Rule |
|---|---|
| Final invoices, payments, journals, stock movements | Append only. Never merged, never overwritten. Fix by reversal |
| Drafts | One device owns a draft; taking over is a clear action |
| Customer and product details | Merge field by field; if the same field changed, keep both values and ask |
| Price, tax rate, credit limit | Server version wins; changes made on an old version are flagged |
| Deleted and edited | Archive wins over delete; nothing used in a document is deleted |

- Never use blind "last write wins". Do not trust the phone clock for order; detect and warn about a wrong clock.
- Events carry a schema version. Old apps must not break new servers. One bad event is set aside and does not block the rest, except those that depend on it.
- Handle: network loss mid-send, duplicates, app killed during sync, a phone offline for 90 days, a removed device, a server restored from backup.
- First-time download works in parts and can resume.
- The user always sees: synced, waiting (count), or needs attention.

**Backup [R2]**

- Encrypted backup to a file, and optional Google Drive or server backup, on a schedule.
- The password cannot be recovered by us; explain this clearly and offer a recovery key.
- Test each backup by opening it. Restore checks integrity first and never overwrites current data without a safety copy.
- A restored copy must not reuse invoice numbers: give it a new device series.
- **Files and storage:** product photos, bill scans and attachments are compressed, stored once and shown with the space used. Cloud space limits are clear, and extra space is optional.
- Full export to Excel/CSV and PDF at any time, on every plan.

---

## 26. DATABASE

Normalized SQL with foreign keys, unique and check constraints, indexes based on real queries, and versioned migrations. SQLite uses WAL mode and foreign keys on.

**Core tables**

- *Organization:* organizations, gst_registrations, branches, warehouses, devices, users, memberships, roles, role_permissions, employees, feature_flags, settings, number_series, financial_years
- *Parties:* parties, party_addresses, party_contacts, party_groups, consents
- *Catalogue:* products, product_variants, product_units, categories, product_groups, brands, tax_categories, tax_rules, price_lists, price_list_items, combos, boms, bom_items, schemes, coupons, custom_field_defs, custom_field_values
- *Stock:* batches, serials, inventory_movements, stock_balances, reservations, transfers, stock_counts, stock_count_items, cost_layers, production_orders
- *Documents:* documents, document_items, document_item_taxes, document_charges, document_links, document_status_history, attachments, print_templates, subscriptions, projects
- *Purchases and orders:* use the document tables, with purchase_receipts, shipments, shipment_items, returns
- *Money:* accounts, journal_entries, journal_lines, posting_rules, payments, payment_allocations, bank_accounts, bank_statement_lines, reconciliations, cheques, cash_shifts, expenses
- *Compliance:* einvoices, eway_bills, gst_return_periods, gstr2b_lines
- *CRM and marketing:* leads, opportunities, activities, tasks, segments, campaigns, campaign_recipients, message_templates, messages, message_credit_ledger, loyalty_ledger
- *System:* automation_rules, automation_runs, integrations, integration_events, webhooks, jobs, notifications, audit_logs, sync_outbox, sync_inbox, sync_cursors, sync_conflicts, schema_migrations

**Rules**

1. Credit notes, debit notes, orders and invoices share the document tables, with a type and strict checks for each type.
2. Every business table has `org_id`. PostgreSQL uses row-level security, and tests prove one business can never see another's data.
3. Database triggers block update and delete on posted journals, final documents and stock movements. Status fields that can change live in separate tables.
4. Use archive, not delete, for master data.
5. Migrations go forward only, run in a transaction, make an automatic backup first, and are tested from every released version.
6. SQLite and PostgreSQL schemas are checked against each other in CI.
7. Large lists use keyset pagination.

---

## 27. SECURITY AND PRIVACY

- SQLCipher database. The key is protected by Android Keystore. App lock with PIN and biometrics; lock after failed tries; optional hiding in recent apps.
- Passwords hashed with Argon2id. Short access tokens, rotating refresh tokens, device list, remote sign-out.
- TLS only. Input validation, parameterized SQL only, rate limits, request size limits, safe file uploads.
- No secrets in the app, the repository or logs. Provider secrets stay encrypted on the server.
- Logs never contain full phone numbers, GSTINs, tokens, prescriptions or message text.
- An append-only audit log: who, what, before, after, when, device, reason.
- **India's data protection law (DPDP):** the main duties apply from May 2027. Build clear notice, consent and its withdrawal, access, correction, deletion where the law allows, retention periods and a breach response plan (72-hour detailed report) from the start. Keep tax records for the legal period even after a deletion request, and explain this.
- Health and prescription data: separate permission, access log, never used for marketing.
- Dependency and licence scan, secret scan, automated permission tests, and a threat model in `docs/security/`.

---

## 28. PERFORMANCE TARGETS

Measure on a real phone with 3 to 4 GB RAM and a test business of 10,000 products, 20,000 parties and 100,000 invoices.

| Item | Target |
|---|---|
| Cold start to usable Home | under 2.0 s |
| Product search result | under 100 ms |
| Finalize a 20-line invoice | under 300 ms |
| A4 PDF, 20 lines | under 1.0 s |
| Scrolling | 95% of frames within 16.7 ms |
| Memory in normal use | under 250 MB |
| Download size per CPU type | under 35 MB (report the reason if higher) |
| Dashboard | under 500 ms |

These are targets, not claims. Record results in `docs/benchmarks.md` with the phone model and date. If a target is missed, report the real number.

---

## 29. TESTING

**Required tests**

- Unit tests for all domain logic, including V1 to V6.
- Property tests: journals always balance; stock summary equals movements; invoice total equals its parts; any order of duplicate sync events gives the same result.
- Database tests on both databases; migration tests with old data.
- API, permission, tenant-separation and webhook tests.
- UI tests for the main flows, in English and Hindi, light and dark, at 200% font size.
- Power-loss tests: kill the app at each step of saving, syncing and backup.

**Business scenarios that must pass**

1. Create an invoice; stock, ledger and outstanding all change once.
2. Part payment, then full payment.
3. Customer advance, then adjust it against a bill.
4. Part return with credit note; stock and tax correct.
5. Cancel an invoice; number kept, everything reversed.
6. Cancel an order; reserved stock released.
7. Receive a purchase order in two parts.
8. Two offline devices make bills; no duplicate numbers after sync.
9. Two offline devices sell the last item; both bills kept, exception shown.
10. Two people edit the same customer.
11. Sync is cut in the middle, then resumes; nothing lost or doubled.
12. Trial balance matches after 10,000 random actions.
13. GST for same state, other state, tax-inclusive, exempt, composition, reverse charge and old rates.
14. Back up, uninstall, reinstall, restore, continue billing with safe numbers.
15. An expired batch cannot be sold without permission.
16. A cashier cannot see cost or profit, even through the API.
17. A repeated payment webhook records one payment.
18. A Hindi invoice prints correctly on A4 and thermal.
19. The financial year changes at midnight on 31 March while offline.
20. Opted-out customers receive no message.

---

## 30. RELEASE PLAN

Each release is a working app that the owner can install and use. Do not start the next one until the exit test passes. Accounting, security, tests and sync-ready data are part of **every** release, not a final phase.

**R0: Decide.** Repository check, UI proof of concept, ADRs, core schema, domain types, GST math with V1 to V6, CI, design tokens.
*Exit:* all six test values pass; UI choice recorded with measurements.

**R1: First working slice.** Open app → set up business → create customer → create product with stock → make GST invoice → record payment → stock and ledger update → PDF → share → close and reopen → data is still there. English and Hindi. App lock. Outbox rows written.
*Exit:* scenario 1 passes on a phone with airplane mode on.

**R2: Daily billing for one shop.** All basic sales documents, quotations, challans, credit notes, part payments, advances, statement, thermal printing, templates, UPI QR, Home and basic reports, expenses, Excel import, backup and restore.
*Exit:* the owner bills a real shop for 7 days and daily totals match a manual count.

**R3: Purchases, stock and accounts.** Suppliers, purchases, batches, expiry, serials, warehouses, price lists, combos, free quantity, POS, full books, bank reconciliation, GST reports, e-way bill and e-invoice JSON, Pharmacy and Ayurveda packs, more languages.
*Exit:* an accountant checks one month of books and GST working.

**R4: Server, sync and team.** Axum server, PostgreSQL, sign-in, devices, roles, approvals, branches, sync, cloud backup, desktop app.
*Exit:* scenarios 8 to 11 and 16 pass with three devices.

**R5: Orders and online selling.** Orders, shipments, online store, Shopify, one gateway, one courier, WhatsApp transactional messages, Tally export, public API.
*Exit:* one real test order goes from Shopify to stock, invoice, payment and tracking without retyping.

**R6: Growth.** CRM pipeline, segments, campaigns, message credits, loyalty, automation, field sales, manufacturing, services and rental, subscriptions, projects.
*Exit:* one approved campaign to consenting contacts with correct cost and opt-out.

**R7: Connected compliance and AI.** E-invoice and e-way bill through an authorized provider, GSTR-2B matching, bill scan, voice billing, ask your business.
*Exit:* provider sandbox tests pass; live use only with the owner's real credentials.

**R8: Public release.** Outside security review, performance work, accessibility, all languages, user manual, Play Store files, plans and support tools.
*Exit:* release checklist signed by the owner.

**Plans and limits [R8]:** feature flags allow Free and paid plans. Never lock a customer out of their own data, backup or past invoices when a plan ends.

---

## 31. ANDROID BUILD AND RELEASE

- Build, test and sign from the terminal with SDK command-line tools, NDK and Gradle.
- Target the API level Google Play requires at release time (Android 16, API 36, at the time of writing). Minimum Android 8.0 (API 26), unless the proof of concept shows a reason to change it.
- All native libraries must support **16 KB pages**; check this in CI.
- Deliver a signed APK per CPU type for direct install and an AAB for Google Play. Keep the signing key out of the repository and tell the owner how to back it up.
- Ask for each permission only when needed, with a reason. The app must still work if it is refused.
- Follow Android rules for background work, notifications, Bluetooth and edge-to-edge screens.
- `cargo xtask doctor` checks tools. `cargo xtask build-apk`, `test`, `bench` and `release` do the rest.
- An AI agent often has no physical phone. Then provide the APK and a short test checklist, and keep the feature at **Testing** until the owner confirms.

---

## 32. DELIVERABLES

Source code; signed APK and AAB; desktop app (from R4); SQLite and PostgreSQL schemas and migrations; API documentation; integration guides; build, install, backup and restore instructions; test suite and reports; security document; user manual in English and Hindi; developer guide; release notes; licence list. Deliver each one in the release where it becomes real.

---

## 33. FEATURE TRACKER

Keep `docs/STATUS.md` with: feature, release, status, test evidence, known problems.

- **Not started**
- **In development**
- **Implemented** (code finished, not fully tested)
- **Testing** (automated tests pass, waiting for device or provider check)
- **Verified** (tested on a real device or real provider, evidence linked)
- **Blocked** (say exactly what is needed and from whom)

---

## 34. NON-NEGOTIABLE RULES

1. No UI-only screens and no buttons that do nothing. If it is not built, do not show it.
2. No fake data in the real app. No mock shown as a working integration.
3. No floating point for money, tax or quantity.
4. No editing of posted financial records.
5. No lost offline bill. No hidden sync error.
6. No duplicate invoice number.
7. No secret in code. No card data stored.
8. No tax rate written in code.
9. No message without consent or against provider rules.
10. No claim of GST filing, e-invoice, payment or delivery without the official response.
11. No feature called complete without a test.
12. No skipped or weakened test to make the build green.
13. No whole app in one file. No unnecessary dependency.
14. No destructive database change without a tested backup.
15. No copied design or branding from another product.

---

## 35. REPORT AFTER EACH WORK SESSION

Keep it short:

1. What works now, and how the owner can try it
2. What was tested, with the result
3. What is not working or not checked
4. Files changed
5. Decisions made
6. Next task
7. Anything needed from the owner

---

## 36. START NOW

1. Inspect the repository, branch and existing files. If it is empty, say so and create the structure needed for R0 only.
2. List what can be reused.
3. Check the installed tools and list anything missing, with install commands.
4. Look up current stable versions and re-check the facts in Sections 11, 17, 27 and 31.
5. Implement money and GST math first, with test values V1 to V6.
6. Run the UI proof of concept and write the ADR.
7. Design the full core schema for R1 to R4 and outline the rest.
8. Build R1 completely.
9. Give the APK and a phone test checklist.
10. Continue with the next release after the exit test passes.

Do not stop after writing documents or a demo dashboard. Do not jump ahead to later releases. Start with step 1.

---

### Message to continue in a new session

> Read docs/SPEC.md and docs/STATUS.md. Tell me in 5 lines what is finished, what is being tested and what is next. Then continue the next unfinished task in the current release. Run all tests before you report.
