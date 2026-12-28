Fork branch: `pr/02-private-arithmetic`

# Title

Add linear integer arithmetic to private expressions

# Description

## Before
Private `Int` expressions have comparisons but no arithmetic. A policy can't say what a sum, a difference or an amount minus a fee lets someone work out, so the most common disclosure in finance (several totals that together give away one amount) can't be written or checked.

## After
```
$ cat payroll.rpl                         $ cat payroll.ras
input ada: Int;                           input ada: Int;
input ben: Int;                           input ben: Int;
input cy: Int;                            input cy: Int;
observer accountant budget unlimited;     reveal ada + ben + cy to accountant;
allow accountant ada + ben + cy;          reveal ada + ben to accountant;
allow accountant ada + ben;
retain accountant 2 values of cy;

$ raspelc prove --math-int payroll.rpl payroll.ras
DENY accountant | retain 2 values | minimum<2 (policy line 7)
```
Two totals that differ by one person give that person's pay away, and Raspel now says so.
`+`, `-`, `*` and `/` by a literal, `min`, `max` and negative literals work in policies, programs, the finite checker and both execution backends (native and Wasm). Chain targets refuse arithmetic with a clear message for now.

## What the change does
- **Language.** Linear only: `*` needs a literal operand and `/` a positive literal divisor, so every query stays in linear integer arithmetic, which Z3 decides. Division rounds toward negative infinity, matching Z3's `div`. The restriction is checked after inlining. `budget unlimited` declares a scope with no cardinality cap (an exact numeric permission can't fit a small bit budget).
- **No overflow, proven.** In signed 64-bit mode every arithmetic node is proven to stay in range on the declared domain before anything runs (interval reasoning first, then one Z3 batch; `unknown` rejects; a failure names the line and gives a witness). A node inside an assumption may rely only on the conjuncts before it, so an out-of-domain input is rejected exactly instead of wrapping into one that looks valid. `--math-int` proofs carry no machine bound.
- **Backends.** The Rust evaluator, the Wasm lowering (operands that are read again go through locals) and the LLVM lowering (floor division by `sdiv`/`srem` with a correction, `min`/`max` by `select`) agree on every value. The finite checker evaluates arithmetic per world and rejects any world that overflows.
- **Docs.** `docs/arithmetic.md` (design note with a payroll example), grammar in `compiler/README.md`, `examples/symbolic/payroll.*`.

## How it was checked
- `cargo test`: 73 passed. `python -m unittest discover -s tests`: 334 passed, 7 skipped (macOS-only process sandbox). `scripts/alpha.sh` and every demo step in CI pass. fmt and clippy clean.
- New: `tests/test_arithmetic.py` (parsing, precedence, the linear restriction, overflow proofs and witnesses, the assumption-ordering rule, the finite checker, native and Wasm runs, chain refusal). A Rust test runs 3,000 random arithmetic programs through the Rust evaluator and the Wasm lowering and compares every value, intermediate overflow included.
- An external brute-force oracle compared `prove` with exhaustive enumeration of every world on 4,500 random policies and programs in 64-bit mode and 1,500 with `--math-int`: no disagreement. Of the 358 cases without a verdict, 353 had contradictory assumptions (reported as an empty domain) and 5 were fail-closed INCONCLUSIVE answers on policies with Text inputs, where Z3 returns unknown on the String constraints.
- The finance ELF built from `examples/finance/full.ras` is byte-identical to the one built on main (no chain code touched).
