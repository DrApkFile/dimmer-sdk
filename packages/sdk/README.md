# @dimmer/sdk

Checks, before anything is shared, that Gloam's proofs, payments and agent answers never add up to someone's exact salary, what a balance holds, or an agent's spending limit. The checks are decided by [Raspel](https://github.com/gloamlabs/raspel), compiled to WebAssembly and embedded in this package: no server, no solver download, nothing leaves the device.

```ts
import { Dimmer, explain } from "@dimmer/sdk";

const dimmer = await Dimmer.open({ store }); // your encrypted app-data store (HistoryStore)

const check = await dimmer.checkPayroll({
  reader: "my accountant",
  run: { id: "2026-12", period: 20451, payments: [{ employee: "@ada", amount: 300000n }, { employee: "@ben", amount: 285000n }] },
});
if (check.approval) {
  await dimmer.reserve(check.approval); // first: from now on Dimmer counts it as shared; if this throws, don't share
  try {
    await makeTheProof();
  } catch (e) {
    if (nothingWasSent(e)) await dimmer.cancel(check.approval); // only when the proof certainly never left
    throw e;
  }
} else {
  show(explain(check.verdict, "my accountant")); // "...would reveal cy's exact pay... To prove it safely, leave out cy (2 payments)."
}
```

## What each check answers

| Call | Before | Refuses when |
|---|---|---|
| `checkPayroll({ reader, run, known? })` | proving a payroll total | the reader's group could then work out anyone's exact pay from every total it holds. Each person's pay is matched by amount, so pay that changes and later changes back is the same unknown again, even when the runs in between were never proved. `known` is what the reader already knows: a person's name (their exact pay), or a total such as a team's pay or a raise size (`{ total: [{ employee, run?, times? }] }`). Once that check is reserved, Dimmer counts it in every later check. |
| `planMultiNote({ payee, amount, notes, maxParts?, keepShareBps? })` | paying from several balances | no plan leaves every balance at least `keepShareBps` (default 5%) of itself as change. Returns the plan to pay, and Gloam's own plan with the notes it would expose. |
| `checkAgentQuote({ server, price, spentToday? })` | an agent answering a priced request | the servers could narrow the limit to a range narrower than `floor`. A decline doesn't depend on the limit, so it reveals nothing. Answers that tell the servers nothing new (a price at or below `minCap`, or one that repeats an earlier cut) aren't kept, so cheap calls never fill the history. With `agentCaps.daily`, the daily limit is protected too: each quote needs `spentToday`, and only one group of servers is allowed (see below). |
| `checkFunds({ reader, threshold, held })` | a reader asking "do you hold at least X?", before you look | the reader's group (anyone sharing a note with it, and configured groups) would have fewer than `floor` possible balances, whatever the answer. "I can't" is an answer: reserve before giving it, as before a proof. `held` is every note you hold of the asset now, and a proof you then give must use all of them. Offers the largest safe threshold. (`nullifiers` still works, for the notes a proof uses.) |
| `checkReceipt({ reader, payment, min, note?, exact? })` | a reader asking "was that payment at least X?" (needs `receipts` at open) | the group would have fewer than the receipt `floor` possible amounts for the payment, or fewer than `floor` balances. Pass `note` whenever you ever held the payment, spent or not: it ties the question to the balances it was part of. `exact: true` for a proof that shows the amount. |

Agent, funds and receipt verdicts depend only on what is asked (which thresholds and prices, and which notes were held when), never on the private amounts. The daily limit is the exception to watch: its verdicts also depend on `spentToday`, which must be exactly the spending the servers can see and the same total the agent's daily limit counts. If the daily limit also counts spending the servers don't see (private payments, deposits), a decline can depend on it and on the limits, so don't use `daily` there. Quotes recorded without `spentToday` can't be counted against the daily limit, so turning `daily` on for an agent that already has answered quotes refuses every quote until its history starts afresh. Payroll verdicts depend on who is on each run and on whether a person's pay equals their pay in another run. The history stores a hash of each person and amount in place of the amount, but a hash of a salary can be found by trying salaries, so treat the history as private: it also holds reader names, employee keys, known facts, thresholds, prices and nullifiers in plain text. Gloam keeps it in its encrypted app-data store. A multi-note plan uses the note amounts, on the device only. Verdicts are shown to the sender, never to the reader; a reader who never receives a proof learns at most that one wasn't sent.

## Reserving

`check*` returns `{ verdict, approval }`. Call `reserve(approval)` **before** sharing: once it returns, every later check counts the release as shared, whatever happens next. If it throws, share nothing. It fails closed:

- `approval_unknown`: the approval wasn't issued by this instance.
- `approval_expired`: more than ten minutes passed since the check.
- `approval_stale`: something was added to the history since the check (by another tab, another process, or for a reader nobody had seen), and the same check, run again on the history as it is now, no longer allows this release.
- `history_conflict`: the store kept rejecting the write.

Reserving the same approval twice returns `"alreadyReserved"`. A reservation never expires.

If the share then certainly did not happen (the proof failed before anything left the device), `cancel(approval)` takes the reservation back. When in doubt, leave it: a release that is counted but never sent only makes later checks stricter. Only the instance that issued the approval can cancel it, so after a reload a reservation stays. A payroll reservation whose run a later known total names can't be cancelled (`reservation_in_use`).

Known facts count for the reader they were told for and anyone that reader may pool with, never for readers in other groups.

History written by an earlier Dimmer, from before pay was matched by amount, can't be read safely: payroll checks stop with `history_outdated`.

## Storage

Implement `HistoryStore` over the store your app already keeps private data in. Writes are compare-and-swap on a revision:

```ts
interface HistoryStore {
  load(key: string): Promise<{ revision: number; value: string } | null>;
  save(key: string, value: string, expected: number): Promise<boolean>; // false if the revision moved
}
```

Back the store up with the rest of the user's data: forgetting what a reader was shown is the unsafe direction. `MemoryHistoryStore` is for tests and short-lived agents.

## Errors

Every failure is a `DimmerError` with a closed `code`, a plain `message`, `retryable` and `nextAction`. None of them shares anything: `invalid_request`, `too_large`, `solver_needed`, `inconclusive`, `internal`, `core_unavailable`, `history_conflict`, `approval_expired`, `approval_stale`, `approval_unknown`, `reservation_in_use`, `history_outdated`.

## Groups

By default every reader is in one group, as if they all compare notes; that is the safe assumption. Pass `groups` to `Dimmer.open` to say which readers may share with which, per surface.

## Limits

Amounts are whole smallest units up to 10^36. Checks run without a solver, so a reader group's history can hold roughly 450 linked pay levels (about 100 staff for three years of monthly proofs) before payroll checks stop with `solver_needed`; groups that never pool are counted apart. Dimmer protects exact recovery for payroll and note sizes, and a minimum range (an absolute floor) for limits and balances. It doesn't hide timing or network metadata, rough note sizes (a payee can bound a note to within the change left on it, at least two keep shares across the notes a payment draws on), or anything a reader learns outside Gloam. See the audit report for measurements.

## Build and test

```sh
npm install
npm test          # 38 tests, against the embedded checker
npm run typecheck
```

The checker is built from `crates/dimmer-core` by `scripts/build-core.sh`, which writes `src/wasm.ts` with the bytes and their SHA-256; the package refuses to start a checker whose hash doesn't match.
