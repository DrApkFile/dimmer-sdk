/** Plain sentences for each verdict, for the screen that asks the user. */
import type { CapsVerdict, Exposure, FundsVerdict, MultiNoteVerdict, PayrollVerdict } from "./protocol.js";

const list = (items: readonly string[]): string =>
  items.length <= 1 ? (items[0] ?? "") : `${items.slice(0, -1).join(", ")} and ${items[items.length - 1]}`;

const who = (group: readonly string[], reader?: string): string => {
  const others = group.filter((g) => g !== reader);
  return others.length === 0 ? (reader ?? "this reader") : `${reader ?? "this reader"} (with ${list(others)}, who may share what they get)`;
};

const pay = (e: readonly Exposure[]): string => list(e.map((x) => x.employee));

/**
 * One or two sentences for the screen that asks the user. `reader` names who
 * the proof is for; `formatAmount` turns a smallest-unit amount into what the
 * app shows (by default the raw number).
 */
export function explain(
  verdict: PayrollVerdict | MultiNoteVerdict | CapsVerdict | FundsVerdict,
  reader?: string,
  formatAmount: (smallestUnits: string) => string = (v) => v
): string {
  switch (verdict.surface) {
    case "payroll":
      if (verdict.kind === "allow") {
        const before = verdict.alreadyExposed.length > 0 ? ` ${pay(verdict.alreadyExposed)}'s pay was already exposed by earlier proofs.` : "";
        return `Safe to prove this total to ${who(verdict.group, reader)}: no one's exact pay can be worked out.${before}`;
      } else {
        const fix = verdict.alternatives.map((a) =>
          a.kind === "leaveOut" ? `leave out ${list(a.employees)} (${a.payments} payment${a.payments === 1 ? "" : "s"})` : "prove it to someone who hasn't received earlier totals"
        );
        return `Proving this total to ${who(verdict.group, reader)} would reveal ${pay(verdict.exposed)}'s exact pay, by comparing it with earlier totals.${fix.length > 0 ? ` To prove it safely, ${list(fix)}.` : ""}`;
      }
    case "multiNote":
      if (verdict.kind === "plan") return `This plan pays the exact amount from ${verdict.parts.length} balance${verdict.parts.length === 1 ? "" : "s"}, each keeping some change, so the payee can't work out exactly what any of them holds or match one to a deposit.`;
      if (verdict.kind === "short") return `Your notes don't add up to this amount.`;
      return `This payment would use almost all of these balances, so any way of splitting it would show the payee about what they hold. Pay a little less now and the rest later, or add to your balance first.`;
    case "agentCaps":
      return verdict.kind === "answer"
        ? `Safe to answer: the servers can't narrow the spending cap past your floor.`
        : `Declined without looking at the cap, because answering would let the servers narrow it past your floor. Declining reveals nothing.`;
    case "funds":
      if (verdict.kind === "allow") return `Safe to answer ${who(verdict.group, reader)}, whether the answer is yes or no.`;
      return verdict.safeThreshold === null
        ? `With what ${who(verdict.group, reader)} already has, any answer to this, even "I can't", would narrow your balance or payment past your floor. Declining says nothing.`
        : `Any answer to this, even "I can't", would narrow your balance or payment past your floor for ${who(verdict.group, reader)}. Asking about up to ${formatAmount(verdict.safeThreshold)} is safe.`;
  }
}
