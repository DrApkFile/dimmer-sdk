Fork branch: `pr/04-solver-free-checks`

# Title

Decide linear and box-shaped disclosures without a solver

# Description

Stacked on the private arithmetic PR: this branch contains its two commits, so please review that one first.

## Before
Every symbolic proof starts Z3, even when the answer is plain linear algebra: whether a total of salaries, together with earlier totals, pins one salary. Where no solver process exists, such as WebAssembly in a browser, these policies can't be checked at all, and Z3's quantified `retain` query sometimes times out on them.

## After
```
$ RASPEL_Z3=/nonexistent raspelc prove --math-int ok.rpl ok.ras
PASS accountant | retain 2 values | minimum>=2 (policy line 6)
PASS accountant | releases=1 | no budget cap | protected=0
VERIFIED | 3 inputs | mathematical integers | all declared scopes | linear, no solver

$ RASPEL_Z3=/nonexistent raspelc prove --math-int payroll.rpl payroll.ras
DENY accountant | retain 2 values | minimum<2 (policy line 7)
```
(`payroll.*` is the example the arithmetic PR adds; `ok.*` reveals only the full total.) Before this change both commands stop with `cannot start Z3`.

Linear disclosures over mathematical integers, and thresholds on one bounded amount, are decided exactly with no solver. Everything else goes to Z3 exactly as before.

## What the change does
- **Linear path** (`symbolic/linear.rs`). With `--math-int`, no assumptions, every scope `budget unlimited`, no preserve rule, guard, request, emit or capability, and every value a linear form of `Int` inputs: a revealed form is authorised exactly when it lies in the rational row space of the permitted and known forms (otherwise an integer kernel vector gives the two-world witness), and `retain k values of t` holds exactly when k ≤ 1 or `t` lies outside the row space of the known and revealed forms. Exact rational elimination; any i128 overflow falls back to Z3. The verdict lines match the solver path; the summary line ends with `linear, no solver`.
- **Box path.** When every scope is `budget unlimited`, every authority pair is settled from the register graph, and the assumptions are a conjunction of input-versus-literal comparisons, the domain is a box and its emptiness is read off the bounds. Policies with numeric budgets keep their exact solver interaction, so every existing verdict and test is unchanged.
- **Docs.** A "Deciding without a solver" section in `docs/arithmetic.md`.

## How it was checked
- `cargo test`: 75 passed. Python suite: 337 passed, 7 skipped (macOS-only). `scripts/alpha.sh` and the CI demo steps pass. fmt and clippy clean.
- A differential test compares the linear path with Z3 on 600 random linear policies: they agree on every case Z3 decides; Z3 times out on a few that the linear path decides exactly.
- Three tests in `tests/test_arithmetic.py` run with `RASPEL_Z3` pointing at a missing file: box thresholds pass and deny, an empty box is reported, a linear payroll decides, and anything else still asks for Z3.
- The brute-force oracle ran another 2,000 random programs in 64-bit mode and 1,000 with `--math-int` on this branch: no disagreement. The 2 of them without a verdict that weren't empty domains are Text policies where Z3 returns unknown.
