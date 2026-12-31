# Speed with a large shop

Measured 2026-12-31 on a 4-core cloud computer, **not on a phone**. A low-cost phone is several times slower. Run it again with:

```
cargo run --release -p bos-storage-sqlite --example big_shop -- 100000
```

The shop has 10,000 products, 20,000 customers and 100,000 bills with 3 items each, spread over 300 days. The database is encrypted. Each action ran 15 times.

| Action | Middle ms | Slowest ms | Target (SPEC section 28) |
|---|---|---|---|
| Open the database and load Home | 29.8 | 32.7 | 2,000 for the whole start |
| Home | 7.3 | 24.4 | 500 |
| Month numbers of Home, loaded after the rest | 120.9 | 122.7 | |
| Product search | 3.9 | 13.2 | 100 |
| Customer search | 6.5 | 21.4 | 100 |
| Newest 50 bills | 0.2 | 0.9 | |
| Finalize a 20-line bill | 5.3 | 10.9 | 300 |
| A4 PDF with 20 lines | 43.4 | 44.1 | 1,000 |
| Slowest report of 30 days (dues), ran once | 720 | | |
| Make a backup and check it, ran once | 38,344 | | |
| Check my data, ran once | 8,194 | | |

File size: 1,615 MB, about 16 KB for each bill. Half of that is the change log. The backup is nearly as large: 1,570 MB.

What this means for a shop with 50 bills a day: about 300 MB more each year, and the backup folder keeps 10 copies. The change log could be packed smaller; this is planned with the server work in R4, where the log can also be shortened after it was sent.

What made the difference since the first version: running balances for accounts, reading lists in file order, a 16 MB cache, and storing the content of each change once instead of twice.

"Check my data" and the backup read everything. They run in the background or only when the user asks.
