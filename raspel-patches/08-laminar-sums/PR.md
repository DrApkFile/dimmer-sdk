Fork branch: `pr/08-laminar-sums` on DrApkFile/raspel-fork (4 commits on gloamlabs/raspel main `58b9adb`).
Compare: https://github.com/gloamlabs/raspel/compare/main...DrApkFile:raspel-fork:pr/08-laminar-sums

# Title

Decide floors over nested sums of bounded Ints without a solver

# Description

## Before
A floor over a sum of bounded inputs has no solver-free path. Take a payee with a payment `pay` kept next to the rest of its balance `rest`. A receipt shows `pay >= 30000`, and a later question asks whether `rest + pay >= 33000`. A no leaves `pay` in [30000, 33000): 3,000 values, under a floor of 5,000. On current main, `prove --math-int examples/receipts/lender.rpl examples/receipts/close.ras` returns `INCONCLUSIVE: retain above 64 requires a separable signed-Int interval proof`. The interval path takes one input, and the quantified path stops at retain 64.

## After
When the summed sets in the policy and program are nested or disjoint (a laminar family) and the inputs are bounded Ints in `--math-int` mode, a new prover in `runtime/bounded/laminar.rs`:
- cuts each sum at its literals;
- enumerates products of pieces, pruning as it goes;
- propagates reachable ranges up and then down the tree of sums;
- counts each target's values per transcript cell.

It answers `VERIFIED`, or `DENY` with the support and the policy line. It also handles `refines` for sessions. The same example now gives `DENY lender | retain 5000 values | support=3000 (policy line 10) | laminar sums, no solver`, and `session step` rejects it with the state unchanged.

It hands the check back to the existing provers when:
- the sums overlap without nesting;
- the mode is machine (unchanged);
- the check passes a work budget (16M steps) or a memory budget (256 MiB, charged in estimated bytes).

## Tests
Nine tests are in `compiler/tests/laminar.rs`:
- receipt plus balance question, denied;
- descending questions denied whatever the answers;
- a session keeps its accepted history after a denial;
- signed 64-bit edges at `i64::MIN` and `i64::MAX`;
- inconsistent assumptions give an error, not a proof;
- overlapping sums are handed back;
- machine mode is unchanged;
- long histories stop within the memory budget;
- 5,000 random laminar policies against exhaustive enumeration: 4,674 agree, all decided by this path, and 326 have empty domains and are errors.

## Measurements (regenerated on this branch, 23 December, Z3 5.5.0)
`python3 benchmarks/laminar.py --cases 200 --base <raspelc built from main 58b9adb>`, seed 20261223:
- **This branch:** 200 of 200 agree with enumeration, 0.40 s in total.
- **Main (solver path):** decides 194, all correct, and is inconclusive on 6. 50.4 s in total.

Local run of the CI steps, all passing:
- `scripts/alpha.sh`;
- fmt and clippy `-D warnings` for proof, compiler and continuity;
- the proof, compiler and continuity tests;
- every Python test module the workflow runs;
- `examples/zcash/test_shielded.py`;
- the embed example, with its wasm32 clippy and release build;
- the wasm32 clippy for the browser and check examples.

Not run: the SDK's Playwright browser tests.

An earlier version was fuzzed on 100,000 cases with no disagreement. That review found unbounded memory on long histories (2.2 GB on one case). The budget now hands those back at under 300 MB.

## Limits
- Laminar sums only. Overlapping sums go to the existing provers.
- Past either budget the result is inconclusive, never a guess.
