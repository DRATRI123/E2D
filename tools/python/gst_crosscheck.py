#!/usr/bin/env python3
"""Second, independent GST calculator. Compares itself with the Rust engine.

It follows SPEC section 5 using exact fractions and shares no code with Rust.
Run:  python3 tools/python/gst_crosscheck.py            (20,000 random bills)
      python3 tools/python/gst_crosscheck.py 50000 7    (count, random seed)
"""
import json
import random
import subprocess
import sys
from fractions import Fraction as F
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def rnd(x):
    """Round half up; a negative amount mirrors the positive one."""
    n = int(abs(x) + F(1, 2))
    return -n if x < 0 else n


def discount(value, d):
    if d == "none":
        return 0
    if "amount" in d:
        return d["amount"]
    return rnd(F(value * d["percent"], 10_000))


def share_out(total, values):
    """Each line gets its share by value, the last line gets the remainder."""
    whole = sum(values)
    shares, left = [], total
    for i, v in enumerate(values):
        want = left if i == len(values) - 1 else (rnd(F(total * v, whole)) if whole else 0)
        got = min(want, v, left)
        shares.append(got)
        left -= got
    for i in reversed(range(len(values))):  # only for bills with many tiny lines
        more = min(left, values[i] - shares[i])
        shares[i] += more
        left -= more
    return shares


def tax_split(amount, inclusive, rate, supply):
    r = F(0 if supply == "untaxed" else rate, 10_000)
    taxable = rnd(F(amount) / (1 + r)) if inclusive else amount
    half = rnd(taxable * r / 2) if supply == "intra_state" else 0
    igst = rnd(taxable * r) if supply == "inter_state" else 0
    return {"taxable": taxable, "cgst": half, "sgst": half, "igst": igst}


def calculate(inv):
    gross, cut, nets = [], [], []
    for ln in inv["lines"]:
        g = rnd(F(ln["qty"], 1000) * F(ln["unit_price"], 10_000) * 100)
        c = discount(g, ln["discount"])
        gross.append(g), cut.append(c), nets.append(g - c)
    shares = share_out(discount(sum(nets), inv["discount"]), nets)
    lines = [
        {
            "gross": gross[i],
            "line_discount": cut[i],
            "invoice_discount": shares[i],
            "stock_qty": ln["qty"] + ln["free_qty"],
            "tax": tax_split(nets[i] - shares[i], ln["price_includes_tax"], ln["rate"], inv["supply"]),
        }
        for i, ln in enumerate(inv["lines"])
    ]
    charges = [tax_split(c["amount"], c["includes_tax"], c["rate"], inv["supply"]) for c in inv["charges"]]
    every = [ln["tax"] for ln in lines] + charges
    total_of = {k: sum(t[k] for t in every) for k in ("taxable", "cgst", "sgst", "igst")}
    total = sum(total_of.values())
    payable = rnd(F(total, 100)) * 100 if inv["round_to_rupee"] else total
    return {
        "lines": lines,
        "charges": charges,
        "sum": total_of,
        "discount_total": sum(cut) + sum(shares),
        "total": total,
        "round_off": payable - total,
        "payable": payable,
    }


def returns(inv, calc, parts):
    qty = inv["lines"][0]["qty"]
    orig = dict(calc["lines"][0]["tax"], round_off=calc["round_off"])
    done, back, out = dict.fromkeys(orig, 0), 0, []
    for q in parts:
        last = back + q == qty
        step = {}
        for k, v in orig.items():
            rest = v - done[k]
            p = rest if last else rnd(F(v * q, qty))
            step[k] = min(p, rest) if v >= 0 else max(p, rest)
            done[k] += step[k]
        back += q
        ro = step.pop("round_off")
        out.append({"qty": q, "tax": step, "round_off": ro})
    assert back == qty and done == orig, "returns must add up to the original bill"
    return out


def random_case(r):
    def disc(limit):
        return r.choice(["none", "none", {"percent": r.randint(0, 5000)}, {"amount": r.randint(0, limit)}])

    lines = []
    for _ in range(r.choice([1, 1, 2, 3, 5, 12, 25])):
        qty = r.choice([1000 * r.randint(1, 50), r.randint(1, 20_000)])
        price = r.choice([100 * r.randint(100, 500_000), r.randint(1, 5_000_000)])
        g = rnd(F(qty * price, 100_000))
        lines.append(
            {
                "qty": qty,
                "free_qty": r.choice([0, 0, 1000]),
                "unit_price": price,
                "price_includes_tax": r.random() < 0.5,
                "discount": disc(g),
                "rate": r.choice([0, 25, 300, 500, 500, 1200, 1800, 2800, 4000]),
            }
        )
    nets = sum(
        (g := rnd(F(ln["qty"] * ln["unit_price"], 100_000))) - discount(g, ln["discount"]) for ln in lines
    )
    charge = {"amount": r.randint(0, 50_000), "includes_tax": r.random() < 0.5, "rate": r.choice([0, 500, 1800])}
    first, parts = lines[0]["qty"], []
    while first:
        parts.append(r.randint(1, first) if len(parts) < 5 else first)
        first -= parts[-1]
    return {
        "invoice": {
            "lines": lines,
            "charges": [charge] if r.random() < 0.3 else [],
            "discount": disc(nets),
            "supply": r.choice(["intra_state", "intra_state", "inter_state", "untaxed"]),
            "round_to_rupee": r.random() < 0.8,
        },
        "returns": parts,
    }


def main():
    count = int(sys.argv[1]) if len(sys.argv) > 1 else 20_000
    seed = int(sys.argv[2]) if len(sys.argv) > 2 else 2026
    r = random.Random(seed)
    cases = [random_case(r) for _ in range(count)]
    cmd = ["cargo", "run", "-q", "-p", "bos-domain", "--example", "calc_jsonl"]
    text = "\n".join(map(json.dumps, cases)) + "\n"
    done = subprocess.run(cmd, cwd=ROOT, input=text, capture_output=True, text=True)
    if done.returncode:
        sys.exit(done.stderr)
    answers = [json.loads(x) for x in done.stdout.splitlines()]
    assert len(answers) == count
    for case, rust in zip(cases, answers):
        mine = calculate(case["invoice"])
        if rust["calc"] != {"Ok": mine} or rust["returns"] != returns(case["invoice"], mine, case["returns"]):
            sys.exit(f"DIFFERENT\ninput:  {json.dumps(case)}\npython: {json.dumps(mine)}\nrust:   {json.dumps(rust)}")
    print(f"OK: {count} random bills and their returns match exactly (seed {seed}).")


if __name__ == "__main__":
    main()
