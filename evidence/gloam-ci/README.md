# Disclosure check on Gloam (22 Dec 2026)

Run with `cd app && ../mcp/node_modules/.bin/tsx scripts/dimmer-disclosure.mts` on the
private branch `gloam/hard-pass` (Gloam base d0d7e0c, checker sha256 in baseline.json,
seed 1819238765). The earlier 21 December baseline is in this file's git history.

- `baseline.json`: the stored baseline.
  - Payroll: 240 synthetic histories, 984 runs. Proving every run to one accountant, as
    Gloam does today, lets them work out 298 salaries exactly; with Dimmer 0, and 732 runs
    are still proven. Raspel agrees with the exact oracle on 984 of 984 runs.
  - Pay that changes for a month and comes back: 400 more histories, 1,796 runs. Gloam as
    is exposes 400 salaries; Dimmer's rule before 22 December (a change judged against the
    person's previous run, proved or not) let 49 through; Dimmer now lets 0 through, with
    1,437 runs still proven.
  - Several balances: 400 note sets, 293 split payments, 517 whole notes a payee can read
    off Gloam's plan; 0 with Dimmer, which pays 242 of the 293 and refuses 51 that would
    use almost all of the notes they draw on.
- `seeded-regression-slots8.log`: `PAYROLL_PROOF_SLOTS` changed from 32 to 8 in Gloam's
  SDK. The check fails five ways: 298 to 683 exposed salaries, exposures under Dimmer's
  now stale model in both payroll sets, Dimmer's parts model out of date, and Raspel and
  the oracle disagreeing.
- `seeded-regression-signal-planner.log`: a new payroll public signal and a planner that
  picks the largest covering note. The check names both.

Both regressions were run on the final 22 December code and reverted.
