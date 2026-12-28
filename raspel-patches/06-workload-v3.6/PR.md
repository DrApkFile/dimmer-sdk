Fork branch: `pr/06-workload-v3.6`

# Title

finance: ops 12 and 13 saturate instead of wrapping (workload v3.6)

# Description

Stacked on the PR that drops the two dead checks. Opened together with matching changes to Rootbit's `compare/full.root` and to the Lean-Rattle oracle, so all three keep agreeing.

## Before
- **Op 12 (compute budget).** The priority fee is `(price * units + 999999) / 10^6` in one 64-bit word. At the largest price the guard allows, 13,176,245,766,935 micro-lamports, and 1.4M units, the sum wraps and the fee comes out as **0**. One micro-lamport lower it is 18,446,744,073,708. Solana documents the fee as `ceil(price * limit / 1,000,000)`, with no wraparound.
- **Op 13 (priority).** `tip + 2500 * signers` wraps before the 40-bit cap, so a tip near 2^64 ranks like a tip of almost nothing.

Both come from the Lean model the oracle mirrors (`lean-Solana-client` `lib/Solana/Bank.lean:542-543` and `lib/Solana/Leader.lean:111` at `ab94d3d`). The oracle keeps the wrap on purpose ("Keep Bank.budget's wrapping rounding adjustment"), and both ports copied it.

## After
- Op 12 divides and adds one when there is a remainder: the exact ceiling. Under the existing price guard the product always fits in a word.
- Op 13 caps the tip, adds the bonus and caps again, which equals `min(tip + bonus, 2^40 - 1)`. The `require` after it always held and is removed.

## Effect on the benchmark
No case in either published corpus reaches these edges, so every expected output is unchanged and both ports still pass the replay. The cost of the exact versions on the published inputs:

| Published inputs, accepted | Mean CU | P95 | ELF bytes | Op 12 | Op 13 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Raspel, dead checks dropped (v3.5) | 129.413 | 338 | 8,080 | 63.167 | 86.0 |
| **Raspel, v3.6** | 129.537 | 338 | 8,096 | 63.402 | 87.5 |
| Rootbit, same two dead checks dropped (v3.5) | 138.108 | 357 | 8,168 | 66.163 | 87.0 |
| Rootbit, v3.6 | 138.285 | 357 | 8,176 | 66.147 | 89.5 |

## Agreement at the edges
`edges.py` (attached in the evidence folder) builds 8,086 inputs for ops 12 and 13: the exact boundary prices and tips, plus 8,000 seeded draws concentrated near them. It runs both ELFs in LiteSVM and compares every output with the patched oracle. Result: **0 mismatches**; 89 of those inputs have a different expected output than under v3.5. Run against the v3.5 ELFs, the same script reports 178 mismatches (89 per port), so it does catch the old behaviour.

## Oracle patch (Lean-Rattle `vectors/oracle.py`)
```diff
-        # Mirror the source's machine-word addition, including at the
-        # largest micro-lamport price that passes the product guard.
-        priority = ((price_or_fee * limit + 999_999) & U64) // 1_000_000
+        # Solana's fee: ceil(price * limit / 10^6), with no wraparound.
+        priority = ceil_div(price_or_fee * limit, 1_000_000)
...
-    # Leader.priority adds in UInt64 before applying the 40-bit cap.
-    reward = (tip + 2_500 * (signers + ed + k1 + r1)) & U64
+    # The reward saturates; the 40-bit cap below bounds it in any case.
+    reward = tip + 2_500 * (signers + ed + k1 + r1)
```
The freeze file and the oracle hash in `prepare.py` change once the oracle change lands upstream; until then this PR changes only the program.
