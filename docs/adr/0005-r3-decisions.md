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
