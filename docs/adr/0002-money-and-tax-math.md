# ADR 0002: Money and tax math

Status: accepted. Date: 2026-12-30.

## Decision

- Money is a whole number of paise. Unit price has 4 decimals, quantity 3, tax rate is in basis points. All are `i64`.
- Between steps the exact fraction is kept as a ratio of whole numbers (`i128`). Rounding happens once per amount, half away from zero, at the places that SPEC section 5 names.
- No decimal library is used. A ratio is exact, so a decimal type would add size and give nothing.
- A discount on the whole bill is shared over the lines by their value after line discounts. Each share is rounded on its own. The last paise of difference goes to the lines that can take it, so no line goes below zero and the shares add up exactly.

## Why this is safe

- Test values V1 to V6 pass (`crates/domain/tests/spec_values.rs`).
- A second calculator, written separately in Python with `fractions.Fraction`, gave the same result for 40,000 random bills, returns included (`tools/python/gst_crosscheck.py`).

## Consequence

Amounts have limits. A value that would not fit gives the error `amount_too_large`; it never wraps around.
