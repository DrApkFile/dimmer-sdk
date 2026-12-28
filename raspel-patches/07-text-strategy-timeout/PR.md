Fork branch: `pr/07-text-strategy-timeout`

# Title

Decide Text request-strategy batches instead of timing out

# Description

Follow-up to 04ce33b. Thank you for picking up the #13 reproducer.

## Before
With a Text input, 04ce33b answers paired checks with `(check-sat-using default)`. On a request-strategy batch that tactic runs into the five-second timeout. The policy below was denied at once with a witness on the previous main (db86988); on the current main it takes 5 s and ends `INCONCLUSIVE: solver returned unknown or timed out`, on Z3 5.5.0 and 4.8.12.

```
input x0: Int;                       input x0: Int;
input x1: Int;                       input t0: Text;
input t0: Text;                      request ("a" != t0) by o when (t0 != (if (x0 > 2) { "b" } else { t0 }));
assume ((x0 >= 0) && (4 >= x0));     request x0 by o when (t0 != (if (x0 > 2) { "b" } else { t0 }));
assume ((x1 >= 0) && (4 >= x1));     reveal (if (x0 < 3) { x0 } else { x0 }) to o;
assume ((t0 == "a") || ((t0 == "b") || (t0 == "c")));
observer o budget 1;
observer p budget 0;
coalition c o p budget 2;
knows o t0;
allow o x0;
allow c (if ((x0 <= 1) || (x1 < 4)) { (if (x1 < 2) { t0 } else { t0 }) } else { (if (x0 < 2) { t0 } else { "a" }) });
```

## After
`DENY o | strategy at line 3: identical prior knowledge, different request decisions`, with a witness, in under 0.1 s on both Z3 versions. Both #13 reproducers still give their DENY.

## What the change does
- Batches with a Text input set `combined_solver.ignore_solver1` and keep `(check-sat)`, so every check goes to Z3's non-incremental core. Witness queries get the same setting. Integer-only scripts are unchanged.
- A witness query that comes back `unknown` now reports `INCONCLUSIVE` instead of `solver failure: unknown (error "model is not available")`. Both fail closed; the message now says what happened.
- `docs/symbolic.md` describes the setting.

## How it was checked
- New `test_text_input_request_strategy_reaches_a_verdict`: INCONCLUSIVE on main, DENY with this change.
- `cargo test`, the full Python suite (7 macOS-only skips), `scripts/alpha.sh`, fmt and clippy pass (`cargo test` 69, Python 325).
- 2,000 random policies from the disclosure oracle harness (Text inputs included) give the same verdicts on main and with this change, with no disagreement with brute-force enumeration.
- On 9,000 random arithmetic policies (run with the arithmetic branch on top), 7 Text cases were INCONCLUSIVE with the `default` tactic; with this change 3 of them reach the correct DENY and 4 stay INCONCLUSIVE.
