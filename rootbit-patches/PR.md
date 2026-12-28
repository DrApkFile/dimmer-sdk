# Title

compare/full.root: drop two dead checks; saturate ops 12 and 13 (workload v3.6 proposal)

# Description

Two commits, offered as a proposal for the next workload version. Both change `compare/full.root`, so the pinned ELF digest in `freeze35.json` and the archived 3.5 results would move to a new version; nothing here is meant to edit the 3.5 record.

## 1. Two checks that can never fire (outputs unchanged)
- **Op 7** runs the fee correction in `for j in 0..2`. With `base = floor(cash * 10000 / 10225)` and a fee below `1.0225 x + 2`, one decrement always brings the total to `cash` or below, so the second pass never changes `base`. An exhaustive run over every legal budget (10^7 to 91,492,610,144) agrees.
- **Op 5** requires `ca <= a` and `cb <= b`. Since `minted <= floor(a e / c)`, `ceil(minted c / e) <= a`, and likewise for `b`.

With `--compact-errors --range-opt` on the published inputs: mean **139.963 → 138.108 CU**, P95 **359 → 357**, ELF **8,392 → 8,168 bytes**. Every accepted output still matches the oracle and every rejection is `Custom(1)`.

## 2. Ops 12 and 13 saturate instead of wrapping (workload semantics)
- **Op 12**: `(priceunits + 999999) / 1000000` wraps at the largest price the guard allows (13,176,245,766,935 at 1.4M units gives a fee of 0). Solana documents the fee as `ceil(price * limit / 1,000,000)`. The change divides and adds one on a remainder.
- **Op 13**: `i + bonus` wraps before the 40-bit cap. The change caps `i`, adds the bonus, and caps again (`min(i + bonus, 2^40 - 1)`); the `require` after it always held and is removed.

The wrap comes from the Lean model the oracle mirrors (`lean-Solana-client` `Bank.lean:542-543`, `Leader.lean:111` at `ab94d3d`), so the oracle needs the matching change (two lines in `vectors/oracle.py`, below). No case in the published corpora reaches either edge; on 8,086 edge inputs, this program, the Raspel port and the patched oracle agree on every output.

Published inputs after both commits: mean **138.285 CU**, P95 **357**, ELF **8,176 bytes**.

```diff
-        priority = ((price_or_fee * limit + 999_999) & U64) // 1_000_000
+        priority = ceil_div(price_or_fee * limit, 1_000_000)
-    reward = (tip + 2_500 * (signers + ed + k1 + r1)) & U64
+    reward = tip + 2_500 * (signers + ed + k1 + r1)
```
