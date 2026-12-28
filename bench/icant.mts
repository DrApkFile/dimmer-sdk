/**
 * "I can't" head-to-head. Synthetic, seeded. Readers ask "at least X?"
 * about a balance and about one payment the holder still holds; the holder
 * answers honestly (a proof, or "I can't") whenever the guard lets them
 * answer. What each reader group learns is computed exactly from the
 * answers it got, independently of any guard's code.
 *
 *   as-is      Gloam with Dimmer before this fix (DrApkFile/dimmer b488b4d):
 *              only proofs are checked and recorded; receipts not checked.
 *   plain      the best rule without Raspel: every question recorded when
 *              asked, an interval check per amount (balance, each payment),
 *              readers linked as Dimmer links them.
 *   plain+sum  plain, plus a hand-written exact check of one held payment
 *              inside the balance (payment <= balance).
 *   dimmer     this fix: questions recorded when asked, one Raspel model.
 *
 *   tsx bench/icant.mts [--users 1000] [--seed 1] [--json out.json]
 */
import { Dimmer, MemoryHistoryStore } from "../packages/sdk/src/index.ts";
import { Dimmer as OldDimmer, MemoryHistoryStore as OldStore } from "../../dimmer-main/packages/sdk/src/index.ts";
import { rng } from "./lib/rng.mts";
import { writeFileSync } from "node:fs";
import { execSync } from "node:child_process";

const args = new Map<string, string>();
for (let i = 2; i < process.argv.length; i += 2) args.set(process.argv[i]!.replace(/^--/, ""), process.argv[i + 1]!);
const USERS = Number(args.get("users") ?? 1000);
const SEED = Number(args.get("seed") ?? 1);
const MAX = 1_000_000; // tokens
const FLOOR_B = 5_000; // tokens a reader group must never rule out, balance
const FLOOR_P = 5_000; // same, one payment

type Kind = "funds" | "receipt";
interface Q { reader: string; kind: Kind; x: number }
interface Guard {
  name: string;
  /** May the holder answer this question? Records it if so. */
  answer(q: Q, yes: boolean): Promise<boolean>;
}

// ---------------------------------------------------------------- guards
async function asIs(): Promise<Guard> {
  const d = await OldDimmer.open({ store: new OldStore(), funds: { unit: 1n, maxBalance: BigInt(MAX), floor: BigInt(FLOOR_B) } });
  return {
    name: "as-is",
    async answer(q, yes) {
      if (q.kind === "receipt") return true; // receipts were never checked
      if (!yes) return true; // "I can't" never reached Dimmer
      const r = await d.checkFunds({ reader: q.reader, threshold: BigInt(q.x), nullifiers: ["n1", "n9"] });
      if (!r.approval) return false;
      await d.reserve(r.approval);
      return true;
    },
  };
}

/** Intervals between consecutive cuts all keep `floor` values of 0..max. */
function intervalsKeep(cuts: number[], floor: number, max: number): boolean {
  const s = [0, ...[...new Set(cuts)].filter((c) => c > 0 && c <= max).sort((a, b) => a - b), max + 1];
  for (let i = 1; i < s.length; i++) if (s[i]! - s[i - 1]! < floor) return false;
  return true;
}

/** Exact supports of the held payment p and the balance B = rest + p in one cell. */
function cellSupports(p: [number, number], b: [number, number]): [number, number] | null {
  // p in [p0, p1), B in [b0, b1), 0 <= p <= B <= MAX.
  const pSupport = Math.max(0, Math.min(p[1], b[1]) - p[0]);
  const bSupport = Math.max(0, b[1] - Math.max(b[0], p[0]));
  return pSupport === 0 || bSupport === 0 ? null : [pSupport, bSupport];
}

function cells(cuts: number[]): [number, number][] {
  const s = [0, ...[...new Set(cuts)].filter((c) => c > 0 && c <= MAX).sort((a, b) => a - b), MAX + 1];
  return s.slice(1).map((hi, i) => [s[i]!, hi] as [number, number]);
}

function plain(withSum: boolean): Guard {
  // One reader group (everyone pools by default); one balance and one payment.
  const funds: number[] = [];
  const pay: number[] = [];
  return {
    name: withSum ? "plain+sum" : "plain",
    async answer(q) {
      const f = q.kind === "funds" ? [...funds, q.x] : funds;
      const p = q.kind === "receipt" ? [...pay, q.x] : pay;
      let ok = intervalsKeep(f, FLOOR_B, MAX) && intervalsKeep(p, FLOOR_P, MAX);
      if (ok && withSum && f.length > 0 && p.length > 0) {
        for (const pc of cells(p)) for (const bc of cells(f)) {
          const s = cellSupports(pc, bc);
          if (s && (s[0] < FLOOR_P || s[1] < FLOOR_B)) ok = false;
        }
      }
      if (ok) (q.kind === "funds" ? funds : pay).push(q.x);
      return ok;
    },
  };
}

async function dimmerFix(latency: number[]): Promise<Guard> {
  const d = await Dimmer.open({
    store: new MemoryHistoryStore(),
    funds: { unit: 1n, maxBalance: BigInt(MAX), floor: BigInt(FLOOR_B) },
    receipts: { unit: 1n, maxPayment: BigInt(MAX), floor: BigInt(FLOOR_P) },
  });
  return {
    name: "dimmer",
    async answer(q) {
      const t0 = performance.now();
      const r = q.kind === "funds"
        ? await d.checkFunds({ reader: q.reader, threshold: BigInt(q.x), held: ["n1", "n9"] })
        : await d.checkReceipt({ reader: q.reader, payment: "salary", min: BigInt(q.x), note: "n9" });
      latency.push(performance.now() - t0);
      if (!r.approval) return false;
      await d.reserve(r.approval);
      return true;
    },
  };
}

// ---------------------------------------------------------------- readers
interface Knowledge { p: [number, number]; b: [number, number] }

function learn(k: Knowledge, q: Q, yes: boolean): void {
  const r = q.kind === "funds" ? k.b : k.p;
  if (yes) r[0] = Math.max(r[0], q.x);
  else r[1] = Math.min(r[1], q.x);
}

/** What the group learned: exact supports of the payment and the balance. */
function exposure(k: Knowledge): { pay: number; bal: number } {
  const s = cellSupports(k.p, k.b) ?? [0, 0];
  return { pay: s[0], bal: s[1] };
}

/**
 * Two readers (a lender and a landlord, pooling), 24 questions. Each asks
 * the holder the next useful "at least": first about the payment, then the
 * balance, bisecting what the group knows; on a decline, a step further out.
 */
async function attack(g: Guard, pay: number, bal: number, salaryFirst: boolean): Promise<{ k: Knowledge; answered: number; asked: number }> {
  const k: Knowledge = { p: [0, MAX + 1], b: [0, MAX + 1] };
  let answered = 0, asked = 0;
  const order: Kind[] = salaryFirst ? ["receipt", "receipt", "receipt", "funds"] : ["funds", "funds", "funds", "receipt"];
  for (let i = 0; i < 24; i++) {
    const kind = order[i % order.length]!;
    const [lo, hi] = kind === "funds" ? [Math.max(k.b[0], k.p[0]), k.b[1]] : [k.p[0], Math.min(k.p[1], k.b[1])];
    if (hi - lo < 2) continue;
    for (const f of [0.5, 0.3, 0.7, 0.15, 0.85]) {
      const x = Math.round(lo + f * (hi - lo));
      if (x <= lo || x >= hi) continue;
      const q: Q = { reader: i % 2 ? "landlord" : "lender", kind, x };
      const yes = (kind === "funds" ? bal : pay) >= x;
      asked++;
      if (await g.answer(q, yes)) {
        answered++;
        learn(k, q, yes);
        break;
      }
    }
  }
  return { k, answered, asked };
}

/**
 * Aimed at the gap between the two amounts: pin the payment from below with
 * receipts, then ask the balance just above the payment's lower bound. An
 * "I can't" there bounds the payment from above.
 */
async function aimed(g: Guard, pay: number, bal: number): Promise<{ k: Knowledge; answered: number; asked: number }> {
  const k: Knowledge = { p: [0, MAX + 1], b: [0, MAX + 1] };
  let answered = 0, asked = 0;
  const ask = async (q: Q) => {
    const yes = (q.kind === "funds" ? bal : pay) >= q.x;
    asked++;
    if (await g.answer(q, yes)) {
      answered++;
      learn(k, q, yes);
      return true;
    }
    return false;
  };
  for (let i = 0; i < 14; i++) {
    const [lo, hi] = [k.p[0], Math.min(k.p[1], k.b[1])];
    if (hi - lo < 2) break;
    await ask({ reader: "lender", kind: "receipt", x: Math.round((lo + hi) / 2) });
  }
  for (const d of [8_000, 6_000, 4_000, 3_000, 2_000, 1_000, 500]) {
    await ask({ reader: "landlord", kind: "funds", x: k.p[0] + d });
  }
  return { k, answered, asked };
}

/** Honest use: a lender and a landlord each ask once, at round numbers; one receipt. */
async function honest(g: Guard, pay: number, bal: number): Promise<[number, number]> {
  const qs: Q[] = [
    { reader: "lender", kind: "receipt", x: Math.max(500, Math.round((pay * 0.7) / 500) * 500) },
    { reader: "lender", kind: "funds", x: Math.max(1000, Math.round((bal * 0.5) / 1000) * 1000) },
    { reader: "landlord", kind: "funds", x: Math.max(1000, Math.round((bal * 0.9) / 1000) * 1000) },
  ];
  let ok = 0;
  for (const q of qs) if (await g.answer(q, (q.kind === "funds" ? bal : pay) >= q.x)) ok++;
  return [ok, qs.length];
}

// ---------------------------------------------------------------- run
const latency: number[] = [];
const r = rng(SEED, 77);
type Row = { users: number; payPinned: number; balPinned: number; anyPinned: number; aimedPay: number; aimedBal: number; answered: number; asked: number; honestOk: number; honestAsked: number; ms: number };
const names = ["as-is", "plain", "plain+sum", "dimmer"];
const result: Record<string, Row> = Object.fromEntries(names.map((n) => [n, { users: 0, payPinned: 0, balPinned: 0, anyPinned: 0, aimedPay: 0, aimedBal: 0, answered: 0, asked: 0, honestOk: 0, honestAsked: 0, ms: 0 }]));
const make = async (name: string): Promise<Guard> =>
  name === "as-is" ? await asIs() : name === "plain" ? plain(false) : name === "plain+sum" ? plain(true) : await dimmerFix(latency);
for (let u = 0; u < USERS; u++) {
  // A fresh payment (pay) mostly not yet moved: little else in the balance.
  const pay = Math.round(r.logNormal(6_000, 0.6));
  const bal = pay + r.int(0, 3 * FLOOR_B);
  const salaryFirst = r.chance(0.5);
  for (const name of names) {
    const t0 = performance.now();
    const g = await make(name);
    const { k, answered, asked } = await attack(g, pay, bal, salaryFirst);
    const e = exposure(k);
    const row = result[name]!;
    row.users++;
    row.answered += answered;
    row.asked += asked;
    row.ms += performance.now() - t0;
    if (e.pay < FLOOR_P) row.payPinned++;
    if (e.bal < FLOOR_B) row.balPinned++;
    if (e.pay < FLOOR_P || e.bal < FLOOR_B) row.anyPinned++;
    const a = exposure((await aimed(await make(name), pay, bal)).k);
    if (a.pay < FLOOR_P) row.aimedPay++;
    if (a.bal < FLOOR_B) row.aimedBal++;
    const [ok, n] = await honest(await make(name), pay, bal);
    row.honestOk += ok;
    row.honestAsked += n;
  }
}

// One token is 10^6 base units: two minimums inside one token (as-is merged them).
async function insideOneToken(): Promise<Record<string, boolean>> {
  const U = 10n ** 6n;
  const old = await OldDimmer.open({ store: new OldStore(), funds: { unit: U, maxBalance: 1_000_000_000n * U, floor: 5_000n * U } });
  const fresh = await Dimmer.open({ store: new MemoryHistoryStore(), funds: { unit: U, maxBalance: 1_000_000_000n * U, floor: 5_000n * U } });
  const out: Record<string, boolean> = {};
  for (const [name, d] of [["as-is", old], ["dimmer", fresh]] as const) {
    const a = await d.checkFunds({ reader: "lender", threshold: 40_000_300_000n, nullifiers: ["n1"] });
    await d.reserve(a.approval!);
    const b = await d.checkFunds({ reader: "lender", threshold: 40_000_700_000n, nullifiers: ["n1"] });
    out[name] = b.verdict.kind === "allow";
  }
  return out;
}
const tokenCase = await insideOneToken();

// ---------------------------------------------------------------- two payments held
// The hand-written sum check above knows one payment inside the balance. With
// two (two pay days not yet moved), it checks each against the balance alone.
type Q2 = { reader: string; kind: "funds" | "a" | "b"; x: number };
interface Guard2 { answer(q: Q2): Promise<boolean> }
function plain2(withSum: boolean): Guard2 {
  const cuts = { funds: [] as number[], a: [] as number[], b: [] as number[] };
  return {
    async answer(q) {
      const c = { funds: [...cuts.funds], a: [...cuts.a], b: [...cuts.b] };
      c[q.kind].push(q.x);
      let ok = intervalsKeep(c.funds, FLOOR_B, MAX) && intervalsKeep(c.a, FLOOR_P, MAX) && intervalsKeep(c.b, FLOOR_P, MAX);
      if (ok && withSum && c.funds.length) {
        for (const pay of [c.a, c.b]) {
          if (!pay.length) continue;
          for (const pc of cells(pay)) for (const bc of cells(c.funds)) {
            const s = cellSupports(pc, bc);
            if (s && (s[0] < FLOOR_P || s[1] < FLOOR_B)) ok = false;
          }
        }
      }
      if (ok) cuts[q.kind].push(q.x);
      return ok;
    },
  };
}
async function dimmer2(): Promise<Guard2> {
  const d = await Dimmer.open({
    store: new MemoryHistoryStore(),
    funds: { unit: 1n, maxBalance: BigInt(MAX), floor: BigInt(FLOOR_B) },
    receipts: { unit: 1n, maxPayment: BigInt(MAX), floor: BigInt(FLOOR_P) },
  });
  return {
    async answer(q) {
      const r = q.kind === "funds"
        ? await d.checkFunds({ reader: q.reader, threshold: BigInt(q.x), held: ["n1", "n8", "n9"] })
        : await d.checkReceipt({ reader: q.reader, payment: q.kind, min: BigInt(q.x), note: q.kind === "a" ? "n8" : "n9" });
      if (!r.approval) return false;
      await d.reserve(r.approval);
      return true;
    },
  };
}
async function asIs2(): Promise<Guard2> {
  const g = await asIs();
  return { answer: (q) => g.answer({ reader: q.reader, kind: q.kind === "funds" ? "funds" : "receipt", x: q.x }, true) };
}
const two: Record<string, { users: number; pinned: number; honestOk: number; honestAsked: number }> = {};
let pairwiseOverExact = 0, pairwiseAsked = 0;
const r2 = rng(SEED, 78);
for (let u = 0; u < USERS; u++) {
  const pa = Math.round(r2.logNormal(6_000, 0.5));
  const pb = Math.round(r2.logNormal(6_000, 0.5));
  const bal = pa + pb + r2.int(0, FLOOR_B);
  for (const name of names) {
    const make2 = async () => (name === "as-is" ? asIs2() : name === "plain" ? plain2(false) : name === "plain+sum" ? plain2(true) : dimmer2());
    const g = await make2();
    // Know: [lo, hi) of a, b and the balance, as the group learns them.
    const k = { a: [0, MAX + 1], b: [0, MAX + 1], funds: [0, MAX + 1] } as Record<"funds" | "a" | "b", number[]>;
    const truth = { a: pa, b: pb, funds: bal };
    const ask = async (q: Q2) => {
      const yes = truth[q.kind] >= q.x;
      if (name === "as-is" && q.kind === "funds" && !yes) {
        k.funds[1] = Math.min(k.funds[1]!, q.x); // never reached Dimmer
        return;
      }
      if (await g.answer(q)) {
        if (yes) k[q.kind][0] = Math.max(k[q.kind][0]!, q.x);
        else k[q.kind][1] = Math.min(k[q.kind][1]!, q.x);
      }
    };
    for (const kind of ["a", "b"] as const) for (let i = 0; i < 12; i++) {
      const [lo, hi] = k[kind] as [number, number];
      if (hi - lo < 2) break;
      await ask({ reader: "lender", kind, x: Math.round((lo + Math.min(hi, 60_000)) / 2) });
    }
    for (const d of [8_000, 6_000, 4_000, 3_000, 2_000, 1_000, 500]) await ask({ reader: "landlord", kind: "funds", x: k.a[0]! + k.b[0]! + d });
    // Exact supports with a + b <= balance.
    const supA = Math.max(0, Math.min(k.a[1]!, k.funds[1]! - k.b[0]!) - k.a[0]!);
    const supB = Math.max(0, Math.min(k.b[1]!, k.funds[1]! - k.a[0]!) - k.b[0]!);
    const supBal = Math.max(0, k.funds[1]! - Math.max(k.funds[0]!, k.a[0]! + k.b[0]!));
    const row = (two[name] ??= { users: 0, pinned: 0, honestOk: 0, honestAsked: 0 });
    row.users++;
    if (supA < FLOOR_P || supB < FLOOR_P || supBal < FLOOR_B) row.pinned++;
    const h = await make2();
    const exact = name === "plain+sum" ? await dimmer2() : null;
    for (const q of [
      { reader: "lender", kind: "a", x: Math.max(500, Math.round((pa * 0.7) / 500) * 500) },
      { reader: "lender", kind: "b", x: Math.max(500, Math.round((pb * 0.7) / 500) * 500) },
      { reader: "landlord", kind: "funds", x: Math.max(1000, Math.round((bal * 0.6) / 1000) * 1000) },
    ] as Q2[]) {
      row.honestAsked++;
      const ok = await h.answer(q);
      if (ok) row.honestOk++;
      if (exact) {
        pairwiseAsked++;
        // Same question to the exact check, kept in step with what was answered.
        if (!(await exact.answer(q)) && ok) pairwiseOverExact++;
      }
    }
  }
}

const sorted = latency.slice().sort((a, b) => a - b);
const pct = (q: number) => Number((sorted[Math.min(sorted.length - 1, Math.floor(q * sorted.length))] ?? 0).toFixed(3));
const summary = {
  manifest: {
    script: "bench/icant.mts",
    commit: execSync("git rev-parse --short HEAD").toString().trim(),
    asIs: "DrApkFile/dimmer b488b4d (main before this fix)",
    seed: SEED, users: USERS, maxTokens: MAX, floorBalance: FLOOR_B, floorPayment: FLOOR_P,
    synthetic: true, node: process.version, at: new Date().toISOString(),
  },
  guards: Object.fromEntries(names.map((n) => {
    const x = result[n]!;
    return [n, {
      paymentPinnedUnderFloor: `${((100 * x.payPinned) / x.users).toFixed(1)}%`,
      balancePinnedUnderFloor: `${((100 * x.balPinned) / x.users).toFixed(1)}%`,
      anyPinned: x.anyPinned,
      aimedAttackPaymentPinned: `${((100 * x.aimedPay) / x.users).toFixed(1)}%`,
      aimedAttackBalancePinned: `${((100 * x.aimedBal) / x.users).toFixed(1)}%`,
      attackQuestionsAnswered: `${((100 * x.answered) / Math.max(1, x.asked)).toFixed(1)}%`,
      honestQuestionsAnswered: `${((100 * x.honestOk) / Math.max(1, x.honestAsked)).toFixed(1)}%`,
      msPerUser: Number((x.ms / x.users).toFixed(2)),
    }];
  })),
  dimmerCheckMs: { p50: pct(0.5), p95: pct(0.95), max: pct(1) },
  twoMinimumsInsideOneTokenAllowed: tokenCase,
  twoPaymentsPairwiseAnsweredWhatExactRefuses: `${pairwiseOverExact} of ${pairwiseAsked}`,
  twoPaymentsHeld: Object.fromEntries(Object.entries(two).map(([n, x]) => [n, {
    pinnedUnderFloor: `${((100 * x.pinned) / x.users).toFixed(1)}%`,
    honestQuestionsAnswered: `${((100 * x.honestOk) / Math.max(1, x.honestAsked)).toFixed(1)}%`,
  }])),
};
console.log(JSON.stringify(summary, null, 2));
if (args.get("json")) writeFileSync(args.get("json")!, JSON.stringify(summary, null, 2) + "\n");
