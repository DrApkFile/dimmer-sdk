Fork branch: `pr/05-finance-speed`

# Title

finance: drop two checks in the port that can never fire

# Description

## Before
The finance port ran op 7's fee correction twice and checked `ca <= a` and `cb <= b` in op 5. On the published inputs Raspel averaged 130.698 CU per accepted call, P95 342 CU, with an 8,256-byte ELF.

## After
Both checks are gone and every output is the same. On the published inputs Raspel averages **129.413 CU**, **P95 338 CU**, with an **8,080-byte** ELF. On the second draw: 129.426 CU, P95 338.

| Published inputs, accepted | Mean CU | P95 | ELF bytes |
| --- | ---: | ---: | ---: |
| Raspel before | 130.698 | 342 | 8,256 |
| **Raspel after** | **129.413** | **338** | **8,080** |
| Rootbit 3.5 range | 139.963 | 359 | 8,392 |
| Rootbit 3.5 range with the same two changes | 138.108 | 357 | 8,168 |

The last row is there so the comparison stays fair: Rootbit's `compare/full.root` has the same two checks, and removing them from both still leaves Raspel ahead on all three measures.

## Why each check can never fire
- **Op 7.** `base = floor(cash * 10000 / 10225)`, so `1.0225 * base <= cash`. The total `base + ceil(195 base / 10^4) + ceil(30 base / 10^4)` is below `1.0225 base + 2`. After one decrement the total is below `cash - 1.0225 + 2 < cash + 1`, so it is at most `cash` and the second test is false. An exhaustive run over every legal budget (10^7 to 91,492,610,144) agrees.
- **Op 5.** `minted <= floor(a e / c)` gives `minted c <= a e`, so `ceil(minted c / e) <= a`; when `c = 0`, `ca = 0`. The same holds for `cb` and `b`. Neither `muldiv_up` can fail, since each result is at most `a` or `b`.

## How it was checked
- Full replay with the README's commands, Python 3.14.6, solders 0.29.0: every accepted output matches the oracle, every rejection is `Custom(1)`, the ABI suite passes, and the rejected lane is unchanged (54.865 mean CU).
- The same setup reproduces the current `paired.json` and `holdout.json` byte for byte from the current ELF before this change, so the new files differ only by the program.
- `arithmetic.py --samples 20000` and `optimizer.py` pass (the compiler is unchanged).
- EVM: see the gas table below (same `full.ras`, rebuilt with `build.mjs`).

| EVM, published inputs (EthereumJS, Cancun) | Raspel before | Raspel after | Solidity | Vyper |
| --- | ---: | ---: | ---: | ---: |
| Accepted, mean gas | 32,879.14 | **32,870.14** | 33,272.23 | 34,231.19 |
| Accepted, P95 gas | 33,357 | **33,354** | 33,781 | 35,705 |
| Runtime bytes | 2,716 | **2,656** | 3,383 | 5,781 |
| Deployment execution gas | 565,866 | **553,853** | 699,421 | 1,179,487 |

Rejected calls are unchanged (15,191.76 mean gas). On the second input set Raspel averages 32,872.81 gas, and it uses less gas than both controls on every accepted and rejected call in both sets (`pairs.py`). The Solidity and Vyper ports were not changed; they may contain the same two checks. Before this change the same setup reproduced the published EVM `summary.json` and `holdout.json` exactly, apart from the Node version and worker count fields (Node 22.24.0 here, 2 workers).

`paired.json`, `holdout.json` and the README tables are regenerated from these runs.
