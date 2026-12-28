# Dimmer

**Two payroll totals sent to the same accountant can give away one person's salary.** Gloam's proofs each hide what they promise; together they don't always. Dimmer checks, on the device and before anything is shared, that proofs, payments and agent answers never add up to an exact salary, what a balance holds, or an agent's spending limit. The checks are decided by [Raspel](https://github.com/gloamlabs/raspel), compiled to WebAssembly.

| On synthetic data | Gloam today | With Dimmer |
| --- | ---: | ---: |
| Salaries an accountant can work out (984 payroll runs) | 298 | **0** (732 runs still proven) |
| The same where pay changes for a month and comes back (1,796 runs) | 400 | **0** (1,437 still proven) |
| Whole notes a payee sees (293 multi-note payments) | 517 | **0** (242 still paid) |
| Readers who can work out a salary (5,000 companies, 12 months) | 61.9% | **0%** |
| Servers that pin an agent's limit within 1% (5,000 agents) | 100% | **0%** |
| Readers who pin a balance within 1% (5,000 users) | 100% | **0%** |

Raspel's verdicts match an independent exact oracle on all 984 payroll runs. The full numbers, including where Dimmer refuses more or costs more than simpler guards, are in the [audit report](docs/REPORT.md). Its review section lists everything Gloam's maintainer and an independent review found on 22 December, and what changed.

## Where this stands upstream (28 December 2026)

Every finding here was shown to Gloam privately before it was written down, and this repo is public at the maintainer's invitation. The maintainer has since shipped his own fixes:

- **Raspel**, each crediting the reproducer: the Text verdict ([`04ce33b`](https://github.com/gloamlabs/raspel/commit/04ce33b)), private arithmetic ([`c7a848e`](https://github.com/gloamlabs/raspel/commit/c7a848e)), the Text strategy timeout ([`a0b9530`](https://github.com/gloamlabs/raspel/commit/a0b9530)), the finance workload ([`bce8d4b`](https://github.com/gloamlabs/raspel/commit/bce8d4b)), and a solver-free prover for nested sums ([`699e951`](https://github.com/gloamlabs/raspel/commit/699e951), [`6eaf6a3`](https://github.com/gloamlabs/raspel/commit/6eaf6a3)). The nested-sums prover credits Kene ([@DrApkFile](https://github.com/DrApkFile)) for the receipt example and [PR #23](https://github.com/gloamlabs/raspel/pull/23) in [`docs/nested-sums.md`](https://github.com/gloamlabs/raspel/blob/main/docs/nested-sums.md).
- **Gloam**: the "I can't" leak is fixed on Gloam main in [`c91b302`](https://github.com/gloamlabs/gloam/commit/c91b302), which saves and reviews each minimum proof request across funds and receipts before answering. It is the maintainer's own design and uses no Dimmer code.

Gloam reproduced the payroll and multi-note exposures (298 and 517) and is building its own private-arithmetic and solver-free versions. Dimmer stays as the independent reference and the head-to-head.

## What's here

| | |
| --- | --- |
| [`docs/REPORT.md`](docs/REPORT.md) | Audit report: each leak in Gloam with code references, how to reproduce it, severity and fix; bugs found in Raspel and the shared finance benchmark; the head-to-head with non-Raspel guards; the Solana speed pass |
| [`packages/sdk`](packages/sdk/README.md) | `@dimmer/sdk`, the TypeScript package Gloam imports. Four checks, closed error codes, compare-and-swap history |
| [`crates/dimmer-core`](crates/dimmer-core) | The Rust core on Raspel (`vendor/raspel`: upstream main `1ae454f` plus `08-laminar-sums`), built to Wasm and embedded in the SDK with its SHA-256 |
| Gloam integration | Gloam with Dimmer wired into payroll proofs, multi-note payments, funds proofs, "at least" payment receipts and the MCP agent, all behind switches, plus a CI job that fails when a change lets anyone learn more. It carries Gloam's own source, so it is kept on a branch shared with the Gloam team rather than in this repo |
| [`raspel-patches/`](raspel-patches) | The Raspel changes as proposed (PRs #13 and #15 to #20), each with its PR text and evidence. All are now implemented upstream in the maintainer's own versions, with credit. `08-laminar-sums` (floors over nested sums without a solver) is new and not yet proposed; Dimmer vendors it |
| [`rootbit-patches/`](rootbit-patches), [`oracle-patches/`](oracle-patches) | The same workload fixes offered to Rootbit and the Lean-Rattle oracle |
| [`bench/`](bench), [`evidence/`](evidence) | The preregistered benchmark (frozen config, seeds, manifests with hashes) and every run behind a number |

## Try it

```sh
cargo test --release -p dimmer-core          # the core, 46 tests
cd packages/sdk && npm install && npm test   # the SDK, 44 tests
cd bench && npm install && npx tsx why-raspel.mts   # the benchmark, about 20 minutes
```

On the Gloam integration branch, `cd app && ../mcp/node_modules/.bin/tsx scripts/dimmer-disclosure.mts` prints the first three rows of the table above in about 5 seconds.

## Speed

Measured exactly as Raspel's launch was, after reproducing its published result files byte for byte:

| Solana, 140,000 accepted calls | Mean CU | P95 CU | ELF bytes |
| --- | ---: | ---: | ---: |
| Raspel as launched | 130.698 | 342 | 8,256 |
| **Raspel with the leaner port** | **129.413** | **338** | **8,080** |
| Rootbit 3.5 | 139.963 | 359 | 8,392 |
| Rootbit 3.5 with the same edits | 138.108 | 357 | 8,168 |

## Limits

Dimmer protects exact values and a floor of uncertainty, not every rough estimate: a payee can bound a note to within the change left on it, and what a reader already knows must be declared to be counted. Checks run on the device without a solver, so one group of readers can hold roughly 450 linked pay levels (about 100 staff for three years of monthly proofs) before payroll checks stop and say so. Every funds question and "at least" receipt is counted when it is asked, so an "I can't" counts like a proof, but only for questions asked through the app. The stored history is private data. Timing and network metadata are out of scope. All data here is synthetic; nothing has been deployed beyond testnet.
