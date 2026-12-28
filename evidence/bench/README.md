# Benchmark runs

- `run-2026-12-21T20-14-34-155Z`: the preregistered run reported in `docs/REPORT.md`.
- `run-2026-12-21T21-52-10-366Z`: the same config and seeds after Raspel moved onto upstream `04ce33b` (new checker hash in its manifest). Every pinned, exposed and allowed figure is identical to the first run; only check times differ.
- `run-2026-12-22T07-55-20-192Z`: the same config on upstream Raspel main (`39c7442`), before any 22 December fix. Every figure identical to the first run.
- `run-2026-12-22T08-50-21-647Z`: the same config on the final 22 December code. Every figure identical except Dimmer's multi-note row, changed by the room rule for random change (522 to 415 payments made, 0% still pinned within 1%). This is the run the report quotes.
- `run-2026-12-23T03-46-16-083Z`: the same config on the code that adds the "I can't" fix, the daily agent limit and payroll at company scale. Every pinned, exposed and allowed figure is identical to the 22 December run; check times are higher for every guard, Raspel or not, on this machine. The separate "I can't" head-to-head is `icant-seed1.json`, and the Raspel prover comparison is `laminar-vs-base-z3.json`.
- `dev-run-*.txt`: development runs made before the preregistered run, kept on record.
