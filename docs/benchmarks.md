# Speed with a large shop

Measured 2026-12-31 on a 4-core cloud computer, **not on a phone**. A low-cost phone is several times slower. Run it again with:

```
cargo run --release -p bos-storage-sqlite --example big_shop -- 100000
```

The shop has 10,000 products (every third one in batches), 20,000 customers, 100,000 bills with 3 items each and 5,000 purchases with 5 items each, spread over 300 days. The database is encrypted. Each action ran 15 times. Version 0.3.1.

| Action | Middle ms | Slowest ms | Target (SPEC section 28) |
|---|---|---|---|
| Open the database and load Home | 34.8 | 51.4 | 2,000 for the whole start |
| Home | 10.7 | 26.3 | 500 |
| Month numbers of Home, loaded after the rest | 148.5 | 173.3 | |
| Product search | 4.8 | 15.3 | 100 |
| Customer search | 9.3 | 22.6 | 100 |
| Newest 50 bills | 0.3 | 1.0 | |
| Finalize a 20-line bill | 11.8 | 20.8 | 300 |
| Save a purchase with 20 batches | 16.5 | 27.4 | |
| What expires in 90 days | 7.5 | 24.3 | |
| A4 PDF with 20 lines | 60.3 | 79.4 | 1,000 |
| Slowest report of 30 days (stock movement), ran once | 1,923 | | |
| GSTR-1 file of one month, ran once | 883 | | |
| GSTR-3B working of one month, ran once | 131 | | |
| Make a backup and check it, ran once | 56,178 | | |
| Check my data, ran once | 13,790 | | |

Whole start of the app on the emulator: 3.0 to 3.9 seconds, more than the target of 2 seconds. An emulator says little about a phone, so this must be measured on a real one. Memory there: 50 MB of the allowed 250.

File size: 2,056 MB, about 20 KB for each bill with its share of the purchases. Half of that is the change log. The backup is nearly as large: 2,004 MB.

What this means for a shop with 50 bills a day: about 370 MB more each year, and the backup folder keeps 10 copies. The change log could be packed smaller; this is planned with the server work in R4, where the log can also be shortened after it was sent.

What version 0.3.1 changed: version 0.3.0 needed 8.1 seconds for "Items to order", 4.6 seconds for GSTR-3B and 27 ms for a 20-line bill, because some queries read whole tables.

What made the difference since the first version: running balances for accounts, reading lists in file order, a 16 MB cache, and storing the content of each change once instead of twice.

"Check my data" and the backup read everything. They run in the background or only when the user asks.
