# Decide batched checks with Text inputs instead of returning unknown

## Before
With a Text input in the policy, `raspelc prove` can report `INCONCLUSIVE: solver returned unknown or timed out` for a release that breaks a budget. It stays fail-closed, but the user gets no verdict and no witness. The checks are small and quantifier-free; Z3 decides each one in about 0.1 s when it is sent on its own.

## After
The same release is denied with a witness (`DENY c ...`). Every other verdict is unchanged.

## What the change does
Z3's incremental (push/pop) solver gives up on these String checks, while its non-incremental core decides them at once. `solve` now sends `(set-option :combined_solver.ignore_solver1 true)` before each script, so every check in a batch uses the non-incremental core. No query text changes.

## How it was checked
- New regression test `test_text_inputs_in_batched_checks_reach_a_verdict_instead_of_unknown` (two Int inputs, one Text input, one coalition): INCONCLUSIVE before, DENY after.
- `cargo test`: 67 passed. `python -m unittest discover -s tests`: 321 passed, 7 skipped (the macOS-only process sandbox tests), on Linux with Z3 5.5.0.
- The captured batch from the minimal case gives `unknown` with the default solver and `sat` with the non-incremental core, run directly through `z3 -in -smt2`.

## Relation to the open PR on solver answers
That PR treats an `unknown` as a denial when another check in the same batch already answered `sat`. This change removes the `unknown` itself, so it also covers batches where no other check is `sat`; on the two cases here, that PR's branch still returns INCONCLUSIVE. The two changes touch different functions and compose cleanly.
