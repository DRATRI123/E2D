# ADR 0005: Decisions for R3

Date: 2026-12-31. Status: accepted, changed when the accountant says so.

## Purchases

- **Goods and bill are two steps in the books.** Goods that arrive go to "Goods received, bill to come" (2020). The supplier's bill clears it. A direct bill does both at once. So account 2020 always shows goods that are here but not billed yet.
- **A bill with another price than the receipt** changes "Purchase price differences" (5030), not the stock value. Goods may be sold already, and old costs are never rewritten.
- **Freight and GST that cannot be claimed are part of the cost of the goods**, spread by value.
- **The supplier's printed total wins.** Up to ₹10 difference becomes round-off. More is treated as a typing mistake.
- **A purchase bill may have an earlier date** (never a future one). Its GST rate follows the date on the supplier's bill. The own number still comes from this phone's series.
- **The same supplier bill number twice in one financial year is refused.**
- **Reverse charge** makes a second paper: an own invoice when the supplier has no GSTIN, otherwise a record of the tax. A purchase under reverse charge can only be cancelled as a whole, not returned in part.
- **Customer and supplier money of one party never mix.** One party can be both, with two balances.

## Stock

- **Cost is kept for each product, not for each batch.** Average cost, or first in first out. The method is locked once goods have moved in a financial year.
- **The batch that expires first is sold first.** The user can choose another one. Expired goods need a written reason; a pharmacy cannot sell them at all.
- **A stopped batch is never sold.** It can still be written off or moved.
- **Sold in strips, kept in tablets.** Each bill line keeps the size of its unit, so later changes do not touch old bills.
- **A set (combo) has no stock of its own.** Its parts leave the shelf. Parts with serial numbers are not allowed in a set.
- **Store rooms belong to one GST registration.** Goods for another registration need a bill.
- **A stock count compares when it is finished**, so selling can go on while counting. What was not counted stays as it is.

## Selling

- **A price comes from one list**: the customer's own list, else the usual list of this shop, else the price of the product. In a list, the price for the largest quantity reached counts.
- **Free goods:** when two schemes fit, the one that gives more counts.
- **A coupon takes the place of the bill discount.** Both together are refused. A cancelled bill gives the coupon back.
- **Credit limit:** the bill needs a written reason, or is refused, as the owner sets it.
- **A shift** counts only cash. The difference at closing goes to "Cash short or over" (5060).

## Books

- **Entries by hand never touch protected accounts** (customers, suppliers, stock, cheques, profit of earlier years). These always equal the lists behind them.
- **Opening balances** stand against "Opening balances" (3000).
- **A cheque waits in its own account (1040)** until the bank has it. A bounced cheque opens the bill again.
- **A bank line is matched only when the user confirms.** The app suggests an entry with the same amount and reference or near date. Money on the statement must be released before it can be cancelled.
- **Closing a year** checks the data, moves the profit to "Profit of earlier years" (3100) on the last day and locks the year. It can be opened again with a reason. Profit reports leave that entry out.
- **Only the last 4 digits of a bank account are kept.**

## GST

- **The app makes files, the user uploads them.** Nothing is sent. A return is "filed" only after the user types in the acknowledgement number of the portal.
- **Files are made only from stored documents.** Nothing is calculated again, so the file and the bill cannot differ. Tests compare all taxes with the ledger.
- **Limits and dates are rows in `gst_limits.json`** with a source, like the tax rates.
- **What is missing is named, bill by bill.** GSTR-1 is still made; e-invoice and e-way bill files are not, because the portal takes them whole or not at all.
- **Freight and packing take the HSN code of the most valuable item** on the bill, as the law treats them as part of the goods.
- **GSTR-3B is a working, not a file.** The user compares it with GSTR-2B and types it in.
- **Numbers of the portals are text** and can be cancelled but not removed.
- **Not built:** TDS and TCS, import of goods and services, GST on advances for services, amendments of earlier returns (tables 9A and 10). An amendment is made on the portal.

## Pharmacy and Ayurveda

- **The user sets the schedule of a medicine. The app never guesses it.**
- **A medicine of Schedule H, H1 or X needs patient, doctor and the doctor's address on the bill.** There is no way around it in a pharmacy, except for a buyer with a drug licence number (wholesale).
- **Such a medicine must have batch and expiry.**
- **Substitutes** are products with the same composition and strength. The app says so and nothing more: no dose, no advice.
- **Health data stays apart.** Its own table, no names in the event log, and every look, print and register is written in a log that nobody can change.
- **The bill keeps the licence numbers of its day.**
- **The label list and the claims check only point at things.** They never say that a label or a text is allowed.
- **Loss by drying or sorting** is its own reason in the stock, so the owner sees how much weight herbs lose. Yield and recipes come with Manufacturing.

## Shop tools

- **Bills from Excel are never made twice.** The same file on the same day gives the same bill ids. If the phone stops in the middle, the owner imports the file again and only the missing bills are made.
- **Bills from Excel carry today's date**, like every other bill. Customers must exist already; the app never makes one silently from a name.
- **Labels use Code 128.** It holds the digits of EAN-13 as well as own codes. Own codes have 8 digits, so nobody takes them for the code of another maker.
- **The label shows a price only with tax included or as MRP.** It is a shop label, not the declaration that the law wants on a packet.
- **Pictures are kept inside the encrypted database**, 10 for each record, so a backup holds them. A picture on a bill with a prescription counts as health data and is logged.

## Languages

- **Nine Indian languages are complete, for screens and for bills.** They were written by machine and are marked "needs human review", in the files and in the app. Until a speaker has checked a language, look at one bill before using it.
- **Bill words and app words are separate settings.** A bill can carry English beside the other language.
- **Amounts in words use our own number tables** (`locales/numbers`). An open data set that we compared with had mistakes.
- **Names of states, units and tax kinds stay in English** in the eight new languages, because the GST portals use these names.
- **Each language has its Noto font inside the app.** This is the main reason why the app grew.
