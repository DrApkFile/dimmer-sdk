# What Gloam's proofs and payments let people work out

**Audit report** · Dimmer · 21 December 2026, revised 22 and 28 December · public at the maintainer's invitation

Gloam's proofs each hide what they promise to hide. Together, they don't always: two payroll totals shown to the same accountant can give away one person's salary, a payment from several balances tells the payee what those balances held, and a server that names prices can work out an agent's spending limit. This report lists each such leak with its code, a way to reproduce it, how serious it is and the fix, then the bugs found in Raspel and in the shared finance benchmark on the way.

Everything here was found and measured on synthetic data, on our own machines and testnets. Each finding was shown to Gloam privately first; this report is public at the maintainer's invitation (28 December), after the fixes recorded below.


**Where this stands upstream (28 December 2026).** The maintainer has shipped his own fixes. In Raspel: the Text verdict (`04ce33b`), private arithmetic (`c7a848e`), the Text strategy timeout (`a0b9530`), the finance workload (`bce8d4b`), and a solver-free prover for nested sums (`699e951`, `6eaf6a3`), the last crediting Kene (@DrApkFile) for the receipt example and PR #23 in `docs/nested-sums.md`. In Gloam: the "I can't" leak is fixed on Gloam main in `c91b302`, saving and reviewing each minimum proof request across funds and receipts before answering, in the maintainer's own design with no Dimmer code. G1 and G2 (payroll and multi-note) the maintainer reproduced and is implementing in his own private-arithmetic and solver-free versions.

## Scope and method

| | |
|---|---|
| Gloam | `gloamlabs/gloam` at `d0d7e0c` (app, `packages/sdk`, `mcp`) |
| Raspel | `gloamlabs/raspel` at `db86988`; every Raspel result rechecked on `04ce33b` (21 Dec). Dimmer itself now builds on upstream main at `39c7442` (22 Dec) |
| Rootbit | `ec5fd4d` (v3.5.0), with the shared finance workload |
| Tools | Z3 5.5.0 (and 4.8.12, the version Raspel's CI installs), Rust stable, Node 22, LiteSVM (solders 0.29), EthereumJS 10.1.2 |
| Oracles | An exact linear-algebra oracle for payroll (integer row reduction, no floating point), brute-force enumeration of every world for Raspel policies, and the research audit's Raspel, Rootbit and native-code oracles |

**Threat model.** A reader of a proof (an accountant, a tax office, a landlord, a lender), a payee, or a server an agent pays, who keeps everything they receive, knows the algorithms Gloam uses (they are open source) and may share with other readers. For payroll they know who is on each run (accountants usually do). Out of scope: timing and network metadata, data the user shares outside Gloam, a compromised device.

**Severity.** High: an exact secret (a salary, a balance) is disclosed to a third party, silently, in normal use. Medium: an exact secret is disclosed under a plausible but less common pattern, or a secret is narrowed far enough to matter. Low: robustness, performance or clarity. Info: worth knowing, no harm.

## Findings at a glance

| # | Finding | Severity | Status |
|---|---|---|---|
| G1 | Payroll totals give away individual salaries when the staff changes between runs | High | Fixed on the Gloam branch (Dimmer check before proving) |
| G2 | A payment from several balances shows the payee their exact sizes, and links most of them to a public deposit | High | Fixed on the Gloam branch (Dimmer planner); rough sizes remain visible in tight payments |
| G3 | A server that names prices can work out an agent's per-payment limit | Medium | Fixed on the Gloam branch (MCP cap shield) |
| G4 | Linked "at least X" funds proofs can pin a balance | Medium | Fixed on the Gloam branch (Dimmer funds check) |
| G5 | "I can't" answers to "at least X" questions are never counted, by Dimmer or by Gloam's own Raspel funds gate, so descending questions pin a balance or a payment | Medium | Fixed on the Gloam branch (questions recorded when asked), and now on Gloam main in the maintainer's own `c91b302` |
| R1 | Raspel: a policy with a Text input can get INCONCLUSIVE instead of a verdict | Low | Fixed upstream in `04ce33b`, crediting our #13 reproducer |
| R2 | Raspel: private expressions have no arithmetic, so sums and differences can't be checked | Low (capability) | Implemented upstream in `c7a848e`, crediting #16 and #17; our branches had two bugs the maintainer found (see Review) |
| R3 | Raspel: the isolated Wasm worker runs on macOS only | Low | Open; design sketched |
| R4 | Raspel: README blocks change directory and break the next block | Info | Open; one-line fix |
| R5 | Raspel: the 5-second solver timeout is wall-clock | Info | Suspected, not reproduced |
| R6 | Raspel: after `04ce33b`, a Text request-strategy check times out | Low | Fixed upstream in `a0b9530`, crediting #15 |
| B1 | Finance workload: op 7 runs a correction that can never fire, and op 5 two checks that always pass | Low | Fixed upstream in `bce8d4b`, crediting #19; the maintainer measured 129.413 CU, P95 338, 8,080 bytes |
| B2 | Finance workload: op 12 wraps a large priority fee to 0 | Medium (as finance semantics) | Covered upstream in `f78e9a9` as separate boundary tests; the pinned v3.5 workload keeps wrapping on purpose |
| B3 | Finance workload: op 13 wraps the reward, so a higher tip can score lower | Medium (as finance semantics) | As B2 |
| B4 | Rootbit: range passes rest on undocumented pattern invariants | Low | Open; assertions suggested |
| B5 | Benchmark: equal-weight score depends on the corpus; one ABI case untested | Info | Noted |


### Review, 22 December

Gloam's maintainer reproduced G1 and G2, rewrote every Raspel change upstream, and raised three points about Dimmer. An independent review that had no part in the code then tried to break it. Every point is listed here, with what was wrong and what changed.

| # | Point | Severity | Status |
|---|---|---|---|
| D1 | A raise in a month that was never proved, followed by a return to the old pay, made a later month look like a new pay level and hid a difference between two proved months | High | Fixed: pay is matched by amount (a hash of person and amount), whatever runs lie between. On a new set of 400 histories where pay changes for a month and comes back, the old rule let **49 salaries** through; Dimmer now lets 0 through |
| D2 | Prior knowledge was limited to whole salaries | Medium | Fixed: the reader can also be declared to know totals (a team's pay, the size of a raise), remembered for later checks and counted only for that reader's group |
| D3 | A proof was recorded after it was made, so a failed write left it uncounted | Medium-High | Fixed: a release is reserved before it is shared and cancelled only if it certainly never left the device; Gloam's payroll and funds screens make no proof if reserving fails |
| U1 | Our arithmetic branch read the wrong register when appending policy rows (#16) | High (in the branch) | Gone from Dimmer: it builds on upstream's own arithmetic, which gives the same verdicts on the full benchmark |
| U2 | Our solver-free path could overflow at `i128::MIN` before its fallback (#17) | High (in the branch) | Gone from Dimmer, as U1. Dimmer's own arithmetic was audited for the same class: amounts are capped at 10^36, products go through an exact 256-bit multiply-divide, threshold ranges are capped at 2^62 steps, and a multiplier check that used `abs()` (which wraps at `i64::MIN`) was caught by its new test |
| U3 | The workload v3.6 branch carried the v3.5 measurements and hashes (#20) | Medium (evidence) | Every figure in this report was regenerated from the final code; each run has a manifest with the core's hash |
| V1 | Two tabs could both reserve releases to readers neither had seen, because the reserve step compared only the readers seen at check time | High | Fixed: reserve reruns the check on the history as it is now whenever anything was added |
| V2 | In Gloam, one person paid by claim link one month and by Gloam name the next was two people | High | Fixed: Gloam keys people by their name on the payroll list, and numbers a person's several rows by amount |
| V3 | A fact told for one reader counted for readers in other groups | High (with groups set; Gloam sets none) | Fixed, as D2 |
| V4 | A multi-note plan with no spare left each part at exactly note minus its public share, which gives the note away | Medium | Fixed: random change needs at least another keep share of room across the notes; otherwise more notes are used or the payment is refused |
| V5 | Larger histories stopped with `solver_needed` | Medium | Partly fixed: unrelated groups of unknowns are checked apart; the limit (roughly 300 linked pay levels, about 100 staff for 18 months of monthly proofs to one group) is stated in the SDK README and the error |
| V6 | Cancelling a run that a later known total names made every check fail | Medium | Fixed: such a cancel is refused |
| V7 | History from the earlier SDK format failed with an unclear error | Low | Fixed: `history_outdated`, since it can't be converted without the amounts |
| V8 | With unit > 1, rounding a cut could leave up to two units fewer than the floor | Low | Fixed: two extra steps are counted |
| V9 | The stored pay hash can be reversed by trying salaries | Low | Documented: the history is private data and lives in Gloam's encrypted store |
| V10 | A salary pinned by declared facts alone was blamed on the next proof | Low | Fixed by checking linked groups apart: a group no proof touches is not asked about |
| V11 | Gloam's backup restore stopped at the first unreadable document | Low | Fixed: it goes on to the next, and accepts only entries in the SDK's shape |
| V12 | Hardening: analytics inside the step that cancels a reservation; settings the checker could never count accepted at open | Info | Fixed |

### Review, 23 December

The G5 fix and the round before it (daily agent limit, payroll at company scale) were reviewed by two independent reviewers in turn, neither of whom wrote the code. Nothing they found broke Raspel's arithmetic: 100,000 random policies agreed with exhaustive enumeration, and about 26,000 histories found no unsound step in Dimmer's rounding.

| # | Point | Severity | Status |
|---|---|---|---|
| H1 | A receipt for a payment that was later spent carried no note in Gloam, so it was checked apart from the balance it had been part of | High (on the branch) | Fixed: Gloam always passes the payment's note, and Dimmer reuses a note another question named |
| H2 | With Dimmer on and Raspel's history off, two proofs backed by different balances add up to more than either says | High (on the branch) | Fixed: with Dimmer on, a funds proof always uses every balance of the asset, as with Raspel's history |
| M1 | Raspel's new prover for sums could use gigabytes on long histories (2.2 GB on one case) | Medium | Fixed: it hands the check back past a work and a memory budget (under 300 MB), and Dimmer refuses as "too big to check" |
| M2 | Gloam's Raspel history allows one minimum per set of balances, so a new balance makes every earlier minimum unusable | Medium | Kept as Gloam's design, with a clearer message |
| M3 | Shown amounts (exact receipts) made the step too fine, so ordinary amounts were refused | Medium | Fixed: they count as constants and their part below a step as a carry |
| M4 | While two payments held at different times are both still held, a group's funds questions are refused | Medium | Stated limit |
| L1 | A question could be recorded but not answered when one proof can't use all balances | Low | Fixed: "I can't" can be answered |
| L2 | Refusals often offered no safe amount | Low | Fixed: further-down amounts are tried |
| S1 | About 17 different payments asked about once each made every later check fail | Medium | Fixed: payments no balance question held are checked on their own, with the same verdicts on random histories; 40 now take about 3 ms each |

---

## G1. Payroll totals give away individual salaries

**Severity: High.** **Status: fixed on `gloam/hard-pass` behind `NEXT_PUBLIC_DIMMER` (revised 22 December, see Review).**

**Where.**
- `app/src/components/app/payroll/ProveTotal.tsx:103` (`create`): proves a finished run's total to the reader named in "Who is this for?", with no look at what that reader already holds.
- `app/src/lib/proofs/prove.ts:301` (`provePayrollTotal`) and `packages/sdk/src/proofs.ts:53` (`PAYROLL_PUBLIC_SIGNALS`: asset, total, count, paymentsHash, context).
- `packages/sdk/src/proofs.ts:372` (`payrollParts`): runs over 32 payments are split, and "each part also shows its own subtotal" (`ProveTotal.tsx:250`), which adds more equations.

**What happens.** Each proof is sound on its own: it shows a total and a count, never an amount. But a reader who gets two totals and knows who was on each run subtracts them. In November Ada, Ben and Cy are paid 15,300 in all; in December Ada and Ben are paid 9,200. Cy's November pay was 6,100. The same works with three runs and two changes, with an accountant and a tax office who compare notes, and with subtotals of a split run. The proof screen says the proof hides "individual amounts"; across proofs it doesn't.

**How often.** On 240 synthetic payroll histories (984 runs, seeded, Gloam's own `payrollParts`), proving every run to one accountant lets them work out **298 salaries exactly**. On the preregistered benchmark (5,000 companies of 3 to 30 people over 12 months, an accountant and a tax office), see the benchmarks section.

**Reproduce.** `app/scripts/dimmer-disclosure.mts` on the Gloam branch prints the count above; the exact oracle in it is independent of Raspel. A minimal case is the Dimmer test `refuses a second that differs by one person` (`packages/sdk/test/payroll.test.ts`).

**Fix.** Before proving, Dimmer models every run the reader's group already holds as linear equations over each person's pay, one unknown per person and amount (a change of pay is a new unknown, a return to an earlier amount is the old one again, a bonus is its own), and asks Raspel whether any salary becomes exactly determined. If one does, the proof is refused, naming who and offering a way that works (leave those people out, or prove to someone else). What the reader already knows can be declared, whole salaries or totals: the Gloam proof screen asks, and Dimmer keeps counting it in every later check for that reader's group. The proof is reserved before it is made. With Dimmer on the same 984 runs: **0 salaries exposed, 732 runs still proven** (731 before 22 December; the old rule refused one safe run whose raise fell in a month that was withheld). Raspel's verdict matches the exact oracle on all 984. Where pay changes for a month and comes back (400 more histories, 1,796 runs), Gloam as is exposes 400 salaries, the old rule let 49 through, and Dimmer lets 0 through with 1,437 runs still proven.

**Residual limit.** Dimmer protects exact recovery. Positivity and typical salary ranges can still narrow an amount the equations leave free; that is not measured here, so Gloam's measured leak is a lower bound.

## G2. A payment from several balances shows the payee what they held

**Severity: High.** **Status: fixed on the Gloam branch; rough sizes remain visible in tight payments.**

**Where.**
- `packages/sdk/src/multiNote.ts:75` (`planMultiNotePayment`): the fewest notes, largest first; every note but the last is paid whole (`:111`), and a single covering note is the smallest that covers the amount (`:98`).
- `app/src/lib/multiNotePay.ts:89` (`planPayment`) and `app/src/components/app/MoveView.tsx:2367` (`onMultiNoteSend`).

**What happens.** The payee receives one part per note and sees each part's amount. Because the planner is public, the payee knows every part but the last is a whole note, so it learns those notes' exact sizes. A note that was never split since it was deposited has exactly its deposit's amount, which is public on chain, so the payee can tie the payment to the payer's deposit and through it to the wallet that made it.

**How often.** On 400 synthetic note sets with Gloam's own planner, 293 payments took several parts and showed the payee **517 whole notes**. On the preregistered benchmark, see the benchmarks section (most multi-part payments link to a public deposit).

**Fix.** Dimmer's planner pays from notes that each keep at least 5% of themselves as change, splitting what is left over at random from fresh entropy, and only when that leaves at least another 5% of room across the notes (so no part is a fixed share of its note); Raspel checks that no note's size can be worked out from the parts. On the same 400 sets: **0 whole notes, 0 deposit links**, 242 of the 293 payments made (271 before the 22 December review tightened the room rule); the other 51 would use almost all of the notes and are refused with a plain message.

**Residual limit, measured.** When a payment uses nearly all of the notes it draws on, any split shows the payee roughly what they held: a payee who knows the planner guesses within 10% in most such payments, whatever share is kept (`evidence/bench/dev-run-2-keep-share-sweep.txt`). Dimmer removes exact sizes and the deposit link; a payee can still bound a note to within the change left on it, and Dimmer says so.

## G3. A server that names prices can work out an agent's spending limit

**Severity: Medium.** **Status: fixed on the Gloam branch behind `GLOAM_CAP_SHIELD`.**

**Where.** `mcp/src/policy.ts:704` (`over_per_payment`) in `checkSpend`, reached from `mcp/src/server.ts:1495` (`payPrivately`, used by `gloam_pay_x402` and `gloam_fetch_paid`) and `mcp/src/x402Cashout.ts`.

**What happens.** A 402 server sees which prices get paid. Paid at 500, refused at 750, paid at 625: each answer halves the range, and with ten or so quotes the limit is known to within a unit. Servers that share what they see get there faster. The refusal text also states the limit to the agent, which an agent may repeat to the server.

**Fix.** Before answering a priced request, the cap shield asks Dimmer whether the servers, with every answer they already hold, could narrow the limit to a range narrower than a floor (default 5 tokens), for every limit the owner could have set. If so it declines the quote whatever the limit is, so the decline says nothing. Prices at or below a public minimum (default 10 tokens) are always answered, so cheap API calls never meet the shield. 11 tests in `mcp/scripts/test-cap-shield.mts`, including that two agents with different limits decline the same quotes.

**Residual limit.** The floor is absolute: a 5-token range is under 10% of a 1,000-token limit. The daily limit is not shielded.

## G4. Linked "at least X" funds proofs can pin a balance

**Severity: Medium.** **Status: fixed on the Gloam branch behind `NEXT_PUBLIC_DIMMER`.**

**Where.** `packages/sdk/src/proofs.ts:30` (`FUNDS_PUBLIC_SIGNALS`, including `nullifier0` to `nullifier3`); `app/src/lib/proofs/prove.ts:114` (`proveFunds`); `app/src/components/app/prove/FundsFlow.tsx:150` (`create`).

**What happens.** A funds proof publishes its backing notes' nullifiers (documented by Gloam), so proofs from the same notes can be linked even across readers. Each proof, or each "can't prove that much", says which side of a threshold the balance is on; readers who ask for a few thresholds between them pin it.

**Fix.** Before proving, Dimmer groups the reader with everyone it shares a nullifier with (and anyone configured), and asks Raspel whether the group would still have at least a floor of possible balances (default 5,000 tokens) after this answer. If not, it refuses and offers the largest threshold that is safe.

**Residual limit.** As for G3, the floor is absolute.

---

## G5. "I can't" answers are never counted

**Severity: Medium.** **Status: fixed on the Gloam branch.**

**Where.** Dimmer's funds check before this fix, and Gloam's own Raspel funds gate (`6d07ad03`): both count only proofs that are made.

**What happens.** A reader asks "do you hold at least X?" for lower and lower X. Every "I can't" tells them the balance is below X, but nothing records it, so the proofs that are recorded stay far apart and no floor check fires. In our run of 1,000 synthetic users, the old guard let a reader pin the payment in every case and the balance in 45.9%. "At least" payment receipts have the same gap, and Gloam does not check them at all.

**Fix.** Every question is checked and recorded when it is asked, before the holder looks at the balance, so the verdict can't depend on the answer, and "I can't" is an answer like a proof. Receipts are checked with the balance when the payment was held at a funds question. Gloam's Raspel history records the question over all held balances before answering, which it already supports. Raspel needed one change for a different reason: a floor over a sum of two bounded inputs (a payment inside a balance) is undecided upstream, and the new prover decides floors over nested sums exactly without a solver.

**Residual limit.** Answers given outside the app are not seen; a group stays refused while two payments held at different times are both still held (M4).

---

## R1. Raspel: a Text input can turn a decidable check into INCONCLUSIVE

**Severity: Low (fails safe; nothing is released).** **Status: fixed upstream in `04ce33b` (21 Dec), which credits DrApkFile's reproducer from #13.**

**Where.** `compiler/src/symbolic.rs:91-118` (`solve`), `:296-327` (`batch`), `:320` (`unknown` becomes INCONCLUSIVE).

**What happens.** All authority checks share one Z3 process. After the first `check-sat`, Z3 moves to its incremental solver, which gives up on small quantifier-free checks once a String-sorted input is present. The same check sent on its own is decided in about 0.06 s.

**Reproduce.** `raspel-patches/01-text-incremental-unknown/` (minimised policy and program, the exact solver script, `repro.sh`): upstream prints `INCONCLUSIVE`, exit 2; the fixed build prints the correct `DENY`, and a brute-force oracle agrees.

**Fix.** Send `(set-option :combined_solver.ignore_solver1 true)` before scripts that contain String values. Applying it to every script slowed the new arithmetic checks (60 of 600 random cases timed out instead of 2), so #13 scopes it to scripts with text. Full suite, the smoke script and Z3 4.8.12 all pass. Raspel's maintainer fixed it differently in `04ce33b`, running the `default` tactic for paired Text checks; both reproducers now give `DENY` on main (see R6 for one case that change misses). The other open PR touching solver answers (treating `unknown` as a denial when another check in the batch is `sat`) does not cover these cases: both still return INCONCLUSIVE on its branch.

## R2. Raspel: no arithmetic in private expressions

**Severity: Low (missing capability).** **Status: implemented upstream in `c7a848e`, crediting #16 and #17. Our branches (`raspel/pr-02-arithmetic`, `raspel/pr-04-solver-free-checks`) had two bugs the maintainer found: an operand index into the wrong part of the program when policy rows are appended, and arithmetic that could fail at `i128::MIN` before the overflow fallback. Dimmer no longer uses them.**

The lexer accepts `+ - * / %` but the parser (`compiler/src/main.rs:276-360` at `db86988`) has none of them and no negative literals, so `assume x >= -5;` fails. Sums and differences, the disclosures G1 to G4 are made of, can't be written. The branch adds linear arithmetic with overflow ruled out by proof, `budget unlimited`, and solver-free decisions for linear and box-shaped policies. 9,000 random programs agree with brute-force enumeration, before and after moving onto `04ce33b` (`raspel-patches/02-private-arithmetic/evidence/oracle-manifest.json`, `on-04ce33b/`).

## R3. Raspel: the isolated Wasm worker is macOS-only

**Severity: Low (platform gap).** **Status: open.**

`compiler/src/eval/wasm.rs:5-13` returns "wasm-process requires the macOS sandbox" elsewhere; the worker (`eval/wasm/worker/macos.rs`) uses the deprecated `sandbox_init`. On Linux, `runtime init --backend wasm-process` and the `docs/process-isolation.md` walkthrough fail and 7 tests skip. A Linux worker would use `PR_SET_NO_NEW_PRIVS`, seccomp-bpf limited to read, write and exit on preopened descriptors, and optionally Landlock; the transport in `worker/transport.rs` is already platform-neutral.

## R4. Raspel: README blocks change directory and never return

**Severity: Info.** `compiler/README.md:235-238` and `examples/zcash/README.md:50` run `cd` and later blocks use paths from the repository root, so pasting a README in order breaks every later block. Use a subshell: `(cd apps/reserve && ...)`.

## R5. Raspel: the solver timeout is wall-clock

**Severity: Info (suspected, not reproduced).** `compiler/src/symbolic.rs:301,339` set a 5,000 ms Z3 timeout. Under heavy load a slow quantified query could flip from VERIFIED to INCONCLUSIVE (still safe). A `RASPEL_Z3_TIMEOUT_MS` setting would make it controllable.

---

## R6. Raspel: after 04ce33b, a Text request-strategy check times out

**Severity: Low (fails safe; a regression in availability).** **Status: fixed upstream in `a0b9530` with a consistent Z3 configuration for Text pairs, crediting #15.**

**Where.** `compiler/src/symbolic.rs` `paired_check` (`(check-sat-using default)` for any policy with a Text input), used by the strategy batch.

**What happens.** Found by rerunning our arithmetic oracle on the new main. On a request-strategy batch with a Text input, the `default` tactic runs into the five-second timeout. A 12-line policy that `db86988` denied at once with a witness now ends `INCONCLUSIVE` after 5 s, on Z3 5.5.0 and 4.8.12. Separately, when a witness query returns `unknown`, `prove` prints `solver failure: unknown (error "model is not available")` rather than INCONCLUSIVE.

**Reproduce.** `raspel-patches/07-text-strategy-timeout/evidence/min.rpl` and `min.ras`.

**Fix.** Set `combined_solver.ignore_solver1` for scripts with a Text input and keep `(check-sat)`, as #13 did, and report a witness after `unknown` as INCONCLUSIVE. The minimal case, both #13 reproducers and 3 of 7 Text non-verdicts in the arithmetic oracle now reach DENY; 2,000 random disclosure policies give the same verdicts as main.

## B1. Finance workload: checks in ops 5 and 7 that can never fail

**Severity: Low (performance, clarity).** **Status: fixed upstream in `bce8d4b`, crediting #19.**

`rootbit/compare/full.root:162` (`for j in 0..2`) and `raspel/examples/finance/full.ras:167-172` run a second correction on every call. Since fee(x) < 1.0225x + 2 and base₀ = ⌊cash / 1.0225⌋, one decrement always suffices. An exhaustive check over every legal budget (1e7 to 91,492,610,144) found no case needing the second, so removing it changes no output. In Raspel's build it saves 13 CU on op 7 and 136 bytes. Op 5's `require ca <= a` and `require cb <= b` (`full.ras:135-136`, `full.root:136-137`) are dead in the same way: minted ≤ ⌊a·e/c⌋ gives ⌈minted·c/e⌉ ≤ a. Dropping both saves 5 CU on op 5 and 40 more bytes. Branch `pr/05-finance-speed`; Rootbit patch in `rootbit-patches/`.

## B2. Finance workload: op 12 wraps a large priority fee to 0

**Severity: Medium as finance semantics; none for benchmark parity.** **Status: covered upstream in `f78e9a9` as separate boundary tests, crediting #20; the pinned v3.5 workload keeps its wrapping so the published comparison stays reproducible.**

The oracle (`vectors/oracle.py:190-192`, "mirror the source's machine-word addition"), `full.root:301` and `full.ras:273` compute price × units / 10⁶ with a machine-word wrap. A price of 13,176,245,766,935 with 1.4M units gives a tip of 0; one lower gives 18,446,744,073,708. Solana documents the fee as ceil(price × limit / 10⁶) with no wrap. The wrap starts in the Lean model the oracle mirrors (`lean-Solana-client` `lib/Solana/Bank.lean:542-543` at `ab94d3d`), which the oracle copies on purpose. Fix: the exact ceiling, in the oracle, Rootbit and Raspel together, as workload v3.6 (branch `pr/06-workload-saturate`, `rootbit-patches/`, `oracle-patches/`). No published case reaches the edge; on 8,086 edge inputs all three agree.

## B3. Finance workload: op 13 wraps the reward

**Severity: Medium as finance semantics.** **Status: as B2.** `oracle.py:202-203`, `full.root:36`, `full.ras:363` compute `(tip + 2500·Σ) & U64` before the 40-bit cap, so a tip near 2⁶⁴ scores 2,056,241 while 10¹² scores 1.37×10¹⁵. Same origin (`Leader.lean:111`). Fix: cap, add, cap again, in the same v3.6 change.

## B4. Rootbit: range passes rest on pattern invariants

**Severity: Low (latent).** The frozen-region pass triggers on `rsh 42` with a fixed window (`rb/flow.py:29`), treats loads past `c.fixed` as immutable input (`:93`), and `simplify` (`rb/ranges35.py:104-165`) shares one dict for registers and stack slots; it is safe only because `sweep` exits early on wide or narrow stack stores (`flow.py:20-24`). 720 random programs under four profiles found no unsound elision. Suggest assertions and a regression program for each invariant.

## B5. Benchmark protocol notes

**Severity: Info.** The equal-weight, accepted-only score mixes uniform and candidate draws (`compare/full.py`), so some operations are often trivial; the rejected lane mostly measures check order; `check_abi.py` lacks a second distinct account (both builds reject it). A fresh joint seed, as in Rootbit's `agreement35.py`, would settle corpus choice.

---

## Benchmarks: would a careful engineer get the same safety without Raspel?

Settings frozen before the first run (`bench/config.json`, SHA-256 `fbe5afaa…`), 5 seeds × 1,000 synthetic users per surface. The preregistered run finished 21 Dec 2026 (`evidence/bench/run-2026-12-21T20-14-34-155Z`). The figures below are from the same settings rerun on the final 22 December code (`evidence/bench/run-2026-12-22T08-50-21-647Z`, manifest with commit, checker hash and result hashes). Every figure is the same as the preregistered run except the multi-note row for Dimmer, which the review's room rule changed (522 to 415 payments made); both runs, and a rerun on upstream Raspel before any fix (`run-2026-12-22T07-55-20-192Z`, identical to the preregistered run), are kept, with earlier development runs labelled as such.

Four guards face the same attacker on the same data. The attacker knows each guard's rules.

- **W1, Gloam as it is.**
- **W2, a careful hand-written rule** for each surface: refuse a payroll total whose headcount differs by one from an earlier one, or with fewer than 3 people; equal parts from the fewest largest notes; pay at most half the cap and at most 10 quotes per server a day; at most 3 funds proofs per reader, rounded down to 1,000.
- **W3, property testing**: before each payroll proof, try 2,000 random combinations of up to 3 earlier totals and refuse if any gives a salary away. (No sensible property test exists for the other three surfaces, so W3 is payroll only.)
- **W4, Dimmer on Raspel.**

"Pinned" means the attacker ends with a value inside 1% (or 10%) of the truth. "Useful" means an honest request got what it asked for.

### Payroll totals (an accountant and a tax office pool what they get, 12 monthly runs)

| Guard | Readers who can work out a salary | Totals still proven | Check p50 / p95 |
|---|---|---|---|
| W1 Gloam as it is | 61.9% | 100% | — |
| W2 headcount rule | 22.9% | 61.2% | — |
| W3 property testing | 1.2% | 86.1% | 1.7 / 3.3 ms |
| **W4 Dimmer** | **0%** | **86.1%** | 0.7 / 2.4 ms |

When the reader also knows one salary (their own, say): W1 63.4%, W2 28.1%, W3 6.0%, Dimmer 0% when told about it (85.5% still proven). If nobody tells Dimmer, 14.7% of readers can work out another salary. The Gloam branch asks "Do they already know anyone's pay?" when a proof is made (one by one, or as one total), and the SDK keeps counting what it was told in every later check for that reader's group. Raises in this benchmark are permanent; pay that changes and comes back is measured on the Gloam branch's second disclosure set (G1).

Property testing proves as many totals as Dimmer but misses combinations it never sampled; Dimmer checks all of them, so it gives the same usefulness with none exposed. The hand-written rule refuses far more and still leaks, because differencing works across any number of runs, not only neighbours.

### Paying from several balances (5,000 users, 636 payments that need more than one note)

| Guard | Payee learns a note within 1% | within 10% | Payment linked to a public deposit | Payments made |
|---|---|---|---|---|
| W1 Gloam as it is | 100% | 100% | 566 | 100% |
| W2 equal parts | 4% | 59.7% | 0 | 23.4% |
| **W4 Dimmer** | **0%** | 71.3% | **0** | **65.3%** |

A payee who knows Dimmer's rule (every note keeps at least 5% as change, and random change needs another 5% of room) gets within 1% of one note in 20.7% of payments and within 10% in 95.4% (29.7% and 96.6% before the room rule, which refuses 17 more payments in every 100 that need several notes). These payments use 1.5 to 4 times the largest note, so they drain most of the notes they touch whatever share is kept; the development sweep shows keeping more only blocks more payments. Dimmer removes exact sizes and the link to a deposit, not rough sizes. The report says so in its limits.

### Agent spending limit (servers pool quotes; limits between $10 and $1,000)

| Guard | Servers pin the limit within 1% | within 10% | Random prices answered | Price list answered |
|---|---|---|---|---|
| W1 Gloam as it is | 100% | 100% | 100% | 100% |
| W2 half-cap rule, 10 quotes a day | 90.8% | 100% | 66.5% | 66.8% |
| **W4 Dimmer** (floor $25) | **0%** | 78.2% | 42.6% | **80.0%** |

Dimmer never lets the limit be narrowed below its $25 floor, so on small limits 10% is narrower than the floor and is reached. On a realistic price list it answers more than the hand-written rule; on random prices it answers less, which is the cost of the floor.

### "At least $X" funds proofs (two readers, 20 asks each)

| Guard | Readers pin the balance within 1% | within 10% | Exact random asks answered | Round-thousand asks answered |
|---|---|---|---|---|
| W1 Gloam as it is | 100% | 100% | 100% | 100% |
| W2 3 proofs, rounded to 1,000 | 9.1% | 84.2% | 0% | 100% |
| **W4 Dimmer** (floor 5,000) | **0%** | **11.4%** | 11% | 49.4% |

### "I can't" (1,000 users, seed 1; floor 5,000 tokens on balance and payment)

Each reader asks descending minimums about a balance and a payment the holder still holds; the holder answers truthfully, "I can't" included.

| Guard | Payment pinned under the floor | Balance pinned under the floor | Aimed attack (payment / balance) | Honest questions answered |
|---|---|---|---|---|
| Dimmer before this fix | 100% | 45.9% | 100% / 54.2% | 88.5% |
| Best rule without Raspel: every question recorded, interval per amount | 1.0% | 1.0% | 1.9% / 1.9% | 69.1% |
| That rule plus a hand-written sum for the held payment | 0% | 0% | 0% / 0% | 60.3% |
| **Dimmer** | **0%** | **0%** | **0% / 0%** | **60.3%** |

For one held payment, the hand rule with the sum matches Dimmer: Raspel is not needed there. With two payments held, the pairwise rule answered 37 of 3,000 questions that the exact check refuses (none pinned in this run), and answers 44.5% of honest questions against Dimmer's 43.2%. Raspel's edge is the general case, any nesting of payments inside balances, decided exactly. Without a solver (as in a browser), upstream Raspel can't decide those floors at all. With the new prover, 200 of 200 random cases match enumeration in 0.46 s in total, where the solver path decides 194 and gives up on 6 in 54.5 s. A Dimmer check takes 0.37 ms at the median and 0.72 ms at p95. Evidence: `evidence/bench/icant-seed1.json`, `evidence/bench/laminar-vs-base-z3.json`.

### Where Raspel costs more

- **Refusals.** Dimmer refuses about 14% of payroll totals, a third of payments that need several notes, half of round-number funds proofs and a fifth of a realistic agent price list. Each refusal says why in plain words, and funds refusals offer the largest safe amount. The hand-written rules answer more funds asks only because they let the balance be pinned within 10% for 84% of users.
- **Time.** A payroll check takes 0.9 ms at the median and 3.9 ms at p95 in the 23 December run (0.7 and 2.4 ms on 22 December; the hand-written rule W3 slowed by the same share on the same machine, so the difference is most likely the machine), against microseconds for a rule. Every other check is at or under 0.5 ms at p95. Histories past roughly 300 linked pay levels for one group stop with `solver_needed`.
- **Size.** The checker is 878,290 bytes of Wasm, loaded once, the first time a check runs.
- **The model.** Dimmer is only as good as what it is told: who pools answers, which salaries a reader knows, the public bounds. The defaults assume the worst (everyone pools), which refuses more.

## Speed pass: Raspel against itself and Rootbit on Solana

Measured exactly as the launch did. Before changing anything, the same setup reproduced Raspel's published `paired.json` and `holdout.json` byte for byte, and the EVM `summary.json` and `holdout.json` apart from the Node version field. Evidence and ELF hashes: `evidence/speed/`.

| Published inputs, 140,000 accepted calls | Mean CU | P95 CU | ELF bytes |
| --- | ---: | ---: | ---: |
| Raspel as launched | 130.698 | 342 | 8,256 |
| **Raspel after this work** | **129.413** | **338** | **8,080** |
| Rootbit 3.5 range | 139.963 | 359 | 8,392 |
| Rootbit 3.5 range with the same changes | 138.108 | 357 | 8,168 |

The gain comes from the program, not the compiler: two checks the port runs but which can never fail (B1). Rootbit's program has the same checks, so the last row gives Rootbit the same edit; Raspel still leads on all three measures. On the second draw Raspel averages 129.426 CU (P95 338). On the EVM the same source gives 32,870.14 mean gas (was 32,879.14), a 2,656-byte runtime (was 2,716) and 553,853 deployment gas (was 565,866), ahead of Solidity and Vyper on every call. Under workload v3.6 (B2, B3) Raspel measures 129.537 CU, P95 338, 8,096 bytes, and Rootbit 138.285, 357, 8,176.

I did not find a safe general compiler change that beats these numbers in the time available. The wide multiply-divide routine is already tuned, and sBPF v3 has no high-multiply instruction to replace it.

## What Dimmer does not protect

- Timing of transactions and network metadata.
- Readers outside the configured groups who collude (by default every reader is in one group, which is the safe assumption and refuses more).
- A wrong model: who knows the roster, which salaries a reader already knows, the public bounds on limits and balances. These are inputs the integrator sets; defaults are conservative.
- Rough sizes in multi-note payments (a payee can bound a note to within its change, G2), and ranges under an absolute floor (G3, G4).
- Histories past the solver-free limit: roughly 450 linked pay levels for one group of readers, or many receipt questions on each of four or more held payments. Checks then stop with `solver_needed` rather than guess.
- "I can't" said outside the app, and questions the app never sees.
- A stolen history store: it holds reader names, employee keys and hashes of amounts that can be found by trying salaries.
- Bugs in Raspel, mitigated by differential tests and an independent oracle, not removed.

## Reproduce everything

| What | Command |
|---|---|
| Dimmer core | `cargo test --release -p dimmer-core` (72 tests) |
| SDK | `cd packages/sdk && npm test` (53 tests) |
| "I can't" head-to-head | `npx tsx bench/icant.mts --users 1000 --seed 1` |
| Raspel prover for sums | upstream in `gloamlabs/raspel`: `cargo test --locked --manifest-path compiler/Cargo.toml --test nested`; the differential benchmark is on `DrApkFile/raspel-fork` branch `pr/08-laminar-sums` |
| Gloam disclosure check | on the Gloam integration branch (shared with the Gloam team): `cd app && ../mcp/node_modules/.bin/tsx scripts/dimmer-disclosure.mts` |
| Gloam self-tests | `cd app && ../mcp/node_modules/.bin/tsx scripts/selftest-dimmer-payroll.mts` (8); `selftest-icant.mts` (4, with real proofs); `cd mcp && ./node_modules/.bin/tsx scripts/test-cap-shield.mts` (11) |
| Benchmarks | `cd bench && npm install && npx tsx why-raspel.mts` |
| Raspel PRs (as proposed) | on each `raspel/*` branch: `cargo test`, `python -m unittest discover -s tests`, `scripts/alpha.sh` |
