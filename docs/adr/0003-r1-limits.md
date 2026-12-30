# ADR 0003: Choices and limits of release R1

Status: accepted. Date: 2026-12-30.

| Choice | Reason |
|---|---|
| Ids are UUIDv7 stored as text | Easy to read in a support case and the same in PostgreSQL. They sort by time, so lists by id are lists by age |
| A bill with a payment cannot be cancelled in R1 | A cancel would need a refund, and refunds come in R2. The screen says so |
| Tax rates are a dated data file, `crates/compliance_in/data/tax_rules.json` | SPEC rule 8: no tax rate in code. Each row has its source and the day it was checked |
| Prices above MRP are refused, not only warned about | Selling above MRP is illegal for packed goods. A setting can come later |
| Sale below zero stock needs a written reason | SPEC section 9 rule 6. Permissions come in R4; until then there is only the owner |
| Kinds of documents, movements and journal sources are rows in small tables | A later release adds a kind without rebuilding a large table |
| The PIN protects the screen, not the file | The file is encrypted with a random key wrapped by the phone's Android Keystore. A 4-digit PIN would be a weak file key |
| No INTERNET permission | R1 sends nothing. Android itself enforces it |
| Bills print English and Hindi letters only | Other Indian scripts need more fonts and checks. They show as "?" until R3 |
| No backup | It is the main job of R2. R1 says on its first screen that it is for testing |
