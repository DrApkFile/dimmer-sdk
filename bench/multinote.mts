/**
 * B1/B2/B3 for paying from several notes. The payee sees every part's amount.
 * Gloam's planner spends all but the last note whole, so the payee reads
 * those notes' sizes; a note never split since its deposit has the deposit's
 * public amount, which links the payment to the payer's deposit.
 */
import { coreCheck } from "../packages/sdk/src/index.ts";
import { rng } from "./lib/rng.mts";
import type { Strategy, SurfaceResult } from "./payroll.mts";

export interface MultiNoteConfig {
  notes: [number, number];
  deposit: { median: number; sigma: number };
  neverSplitShare: number;
  paymentTimesLargestNote: [number, number];
  maxParts: number;
  /** Dimmer's least share of each note kept as change, in basis points (the product default when absent). */
  keepShareBps?: number;
}

type Part = { noteId: string; noteAmount: string; amount: string; change: string };
type Note = { id: string; amount: bigint; deposit: boolean };

function equalParts(notes: Note[], amount: bigint, maxParts: number): Part[] | null {
  const sorted = [...notes].sort((a, b) => (a.amount === b.amount ? 0 : a.amount > b.amount ? -1 : 1));
  for (let k = 1; k <= Math.min(maxParts, sorted.length); k++) {
    const base = amount / BigInt(k), extra = amount % BigInt(k);
    const picks = sorted.slice(0, k);
    const shares = picks.map((_, i) => base + (BigInt(i) < extra ? 1n : 0n));
    if (picks.every((n, i) => n.amount >= shares[i]!)) {
      return picks.map((n, i) => ({ noteId: n.id, noteAmount: n.amount.toString(), amount: shares[i]!.toString(), change: (n.amount - shares[i]!).toString() }));
    }
  }
  return null;
}

export interface MultiNoteResult extends SurfaceResult {
  linkedToDeposit: number;
  /** Pinned by a payee who knows the planner and guesses "note = part / typical share paid". */
  pinnedCalibrated: Record<string, number>;
  typicalSharePaid: number;
}

export async function runMultiNote(seed: number, users: number, cfg: MultiNoteConfig): Promise<Record<Strategy, MultiNoteResult> & { payable: number; short: number }> {
  const out = {} as Record<Strategy, MultiNoteResult>;
  for (const s of ["W1", "W2", "W3", "W4"] as Strategy[]) out[s] = { users: 0, pinned: { "1%": 0, "10%": 0 }, meanExposed: 0, allowed: 0, attempted: 0, latencyMs: [], linkedToDeposit: 0, pinnedCalibrated: { "1%": 0, "10%": 0 }, typicalSharePaid: 0 };
  const paidPlans: Record<Strategy, Part[][]> = { W1: [], W2: [], W3: [], W4: [] };
  const r = rng(seed, 201);
  let short = 0, payable = 0;
  for (let u = 0; u < users; u++) {
    const notes: Note[] = Array.from({ length: r.int(cfg.notes[0], cfg.notes[1]) }, (_, i) => {
      const deposit = Math.max(1, Math.round(r.logNormal(cfg.deposit.median, cfg.deposit.sigma)));
      const whole = r.chance(cfg.neverSplitShare);
      return { id: `n${i}`, amount: BigInt(whole ? deposit : Math.max(1, Math.round(deposit * r.uniform(0.1, 0.9)))), deposit: whole };
    });
    const largest = notes.reduce((m, n) => (n.amount > m ? n.amount : m), 0n);
    const amount = BigInt(Math.round(Number(largest) * r.uniform(cfg.paymentTimesLargestNote[0], cfg.paymentTimesLargestNote[1])));
    const total = notes.reduce((t, n) => t + n.amount, 0n);
    const entropy = r.hex(32);
    if (total < amount) {
      short++;
      continue;
    }
    const t0 = performance.now();
    const res = (await coreCheck({
      surface: "multiNote",
      payee: "payee",
      amount: amount.toString(),
      notes: notes.map((n) => ({ id: n.id, amount: n.amount.toString() })),
      maxParts: cfg.maxParts,
      ...(cfg.keepShareBps === undefined ? {} : { keepShareBps: cfg.keepShareBps }),
      entropy,
    })) as { verdict?: { kind: string; parts?: Part[]; gloam: { kind: string; parts?: Part[] } }; error?: { code: string } };
    const dimmerMs = performance.now() - t0;
    if (!res.verdict) throw new Error(`multi-note check failed: ${res.error?.code}`);
    const gloam = res.verdict.gloam;
    // Payable at all within the part limit (Gloam says too many parts otherwise).
    if (gloam.kind !== "single" && gloam.kind !== "multi") continue;
    payable++;
    const plans: Record<Strategy, Part[] | null> = {
      W1: gloam.parts!,
      W2: equalParts(notes, amount, cfg.maxParts),
      W3: gloam.parts!.length > 1 && gloam.parts!.some((p) => p.change === "0") ? null : gloam.parts!,
      W4: res.verdict.kind === "plan" ? res.verdict.parts! : null,
    };
    for (const s of ["W1", "W2", "W3", "W4"] as Strategy[]) {
      const o = out[s];
      o.attempted++;
      o.latencyMs.push(s === "W4" ? dimmerMs : 0);
      const plan = plans[s];
      if (!plan) continue;
      o.allowed++;
      o.users++;
      paidPlans[s].push(plan);
      // The payee's best guess for each note behind a part is the part's amount.
      const close = (p: Part, tol: number) => Math.abs(Number(BigInt(p.noteAmount) - BigInt(p.amount))) <= tol * Number(p.noteAmount);
      if (plan.some((p) => close(p, 0.01))) o.pinned["1%"]!++;
      if (plan.some((p) => close(p, 0.1))) o.pinned["10%"]!++;
      o.meanExposed += plan.filter((p) => p.change === "0").length;
      if (plan.some((p) => p.change === "0" && notes.find((n) => n.id === p.noteId)!.deposit)) o.linkedToDeposit++;
    }
  }
  for (const s of ["W1", "W2", "W3", "W4"] as Strategy[]) {
    const o = out[s];
    o.meanExposed /= Math.max(1, o.users);
    // The payee knows the planner: it guesses each note as the part divided by the typical share paid.
    const shares = paidPlans[s].flat().map((p) => Number(p.amount) / Number(p.noteAmount)).sort((a, b) => a - b);
    const typical = shares.length ? shares[Math.floor(shares.length / 2)]! : 1;
    o.typicalSharePaid = typical;
    for (const plan of paidPlans[s]) {
      const near = (tol: number) => plan.some((p) => Math.abs(Number(p.amount) / typical - Number(p.noteAmount)) <= tol * Number(p.noteAmount));
      if (near(0.01)) o.pinnedCalibrated["1%"]!++;
      if (near(0.1)) o.pinnedCalibrated["10%"]!++;
    }
  }
  return { ...out, payable, short };
}
