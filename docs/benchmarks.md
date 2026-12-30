# Speed with a large shop

Measured 2026-12-30 on a 4-core cloud computer, **not on a phone**. A low-cost phone is several times slower. Run it again with:

```
cargo run --release -p bos-storage-sqlite --example big_shop -- 100000
```

The shop has 10,000 products, 20,000 customers and 100,000 bills with 3 items each, spread over 300 days. The database is encrypted. Each action ran 15 times.

| Action | Middle ms | Slowest ms | First version, middle ms |
|---|---|---|---|
| Open the database and load Home | 24.2 | 29.2 | 660.5 |
| Home | 11.6 | 22.7 | 965.9 |
| Product search | 6.2 | 39.7 | 20.4 |
| Customer search | 8.6 | 88.2 | 24.2 |
| Newest 50 bills | 0.2 | 0.3 | 383.3 |
| Finalize a 20-line bill | 6.5 | 11.1 | 6.4 |
| A4 PDF with 20 lines | 51.4 | 81.7 | 50.4 |
| Check my data (ran once) | 13,042 | | 9,182 |

File size: 1,478 MB (first version: 2,232 MB), about 15 KB for each bill. Half of that is the change log.

What made the difference: running balances for accounts, reading lists in file order, a 16 MB cache, and storing the content of each change once instead of twice.

Still slow: "Check my data". It reads everything again, and it got one more check. It runs only when the user asks.

The emulator was in use during parts of both runs, so differences of a few milliseconds mean nothing.
