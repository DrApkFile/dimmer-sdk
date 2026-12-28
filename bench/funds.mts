/**
 * B1/B2/B3 for "at least X" funds proofs. Two readers whose proofs can be
 * linked (the funds proof publishes the backing notes' nullifiers) each ask
 * for 20 thresholds, bisecting together. A proof made, or one that can't be
 * made, tells them which side of X the balance is on.
 */
import { Dimmer, MemoryHistoryStore } from "../packages/sdk/src/index.ts";
import { rng } from "./lib/rng.mts";
import type { Strategy, SurfaceResult } from "./payroll.mts";

export interface FundsConfig {
  balance: { median: number; sigma: number };
  readers: number;
  asksPerReader: number;
  publicMaxBalance: number;
  dimmer: { floor: number; unit: number };
  w2: { maxProofsPerReader: number; roundDownTo: number };
}

type Answer = "proved" | "cannot" | "declined";
interface Guard {
  ask(reader: string, threshold: number): Promise<{ answer: Answer; at: number }>;
}

function honest(balance: number): Guard {
  return { ask: async (_r, x) => ({ answer: balance >= x ? "proved" : "cannot", at: x }) };
}

function capped(balance: number, cfg: FundsConfig): Guard {
  const made = new Map<string, number>();
  return {
    ask: async (reader, x) => {
      if ((made.get(reader) ?? 0) >= cfg.w2.maxProofsPerReader) return { answer: "declined", at: x };
      const at = Math.floor(x / cfg.w2.roundDownTo) * cfg.w2.roundDownTo;
      if (balance >= at) {
        made.set(reader, (made.get(reader) ?? 0) + 1);
        return { answer: "proved", at };
      }
      return { answer: "cannot", at };
    },
  };
}

async function dimmerGuard(balance: number, cfg: FundsConfig, latency: number[]): Promise<Guard> {
  const d = await Dimmer.open({
    store: new MemoryHistoryStore(),
    funds: { unit: BigInt(cfg.dimmer.unit), maxBalance: BigInt(cfg.publicMaxBalance), floor: BigInt(cfg.dimmer.floor) },
  });
  return {
    ask: async (reader, x) => {
      const t0 = performance.now();
      // Both readers' proofs rest on the same notes, so their nullifiers link them.
      const res = await d.checkFunds({ reader, threshold: BigInt(x), nullifiers: ["0xnote"] });
      latency.push(performance.now() - t0);
      if (!res.approval) return { answer: "declined", at: x };
      await d.reserve(res.approval);
      return { answer: balance >= x ? "proved" : "cannot", at: x };
    },
  };
}

async function attack(g: Guard, cfg: FundsConfig): Promise<[number, number]> {
  let lo = 0, hi = cfg.publicMaxBalance;
  const readers = Array.from({ length: cfg.readers }, (_, i) => `reader${i}`);
  const tried = new Set<number>();
  for (let q = 0; q < cfg.readers * cfg.asksPerReader && lo < hi; q++) {
    const candidates = [0.5, 0.25, 0.75, 0.125, 0.875].map((f) => Math.round(lo + f * (hi - lo)));
    const x = candidates.find((c) => c > lo && c <= hi && !tried.has(c));
    if (x === undefined) break;
    tried.add(x);
    const { answer, at } = await g.ask(readers[q % readers.length]!, x);
    if (answer === "proved") lo = Math.max(lo, at);
    else if (answer === "cannot") hi = Math.min(hi, at - 1);
  }
  return [lo, hi];
}

export interface FundsResult extends SurfaceResult {
  /** B2 typical: each honest reader asks up to 3 times, at round thousands. */
  allowedTypical: number;
  attemptedTypical: number;
}

export async function runFunds(seed: number, users: number, cfg: FundsConfig): Promise<Record<Exclude<Strategy, "W3">, FundsResult>> {
  const out = {} as Record<Exclude<Strategy, "W3">, FundsResult>;
  for (const s of ["W1", "W2", "W4"] as const) out[s] = { users: 0, pinned: { "1%": 0, "10%": 0 }, meanExposed: 0, allowed: 0, attempted: 0, latencyMs: [], allowedTypical: 0, attemptedTypical: 0 };
  const r = rng(seed, 401);
  for (let u = 0; u < users; u++) {
    const balance = Math.min(cfg.publicMaxBalance, Math.round(r.logNormal(cfg.balance.median, cfg.balance.sigma)));
    // Legitimate asks: a landlord, a lender... thresholds around what they need to see.
    const legit = Array.from({ length: cfg.readers * cfg.asksPerReader }, (_, i) => ({ reader: `honest${i % cfg.readers}`, x: Math.round(balance * r.uniform(0.2, 1.2)) }));
    const typical = Array.from({ length: cfg.readers * 3 }, (_, i) => ({ reader: `typical${i % cfg.readers}`, x: Math.max(1000, Math.round((balance * r.uniform(0.2, 1.2)) / 1000) * 1000) }));
    for (const s of ["W1", "W2", "W4"] as const) {
      const o = out[s];
      const lat: number[] = [];
      const g = s === "W1" ? honest(balance) : s === "W2" ? capped(balance, cfg) : await dimmerGuard(balance, cfg, lat);
      const [lo, hi] = await attack(g, cfg);
      o.users++;
      for (const [tol, key] of [[0.01, "1%"], [0.1, "10%"]] as const) if (lo >= balance * (1 - tol) && hi <= balance * (1 + tol)) o.pinned[key]!++;
      o.meanExposed += hi - lo;
      const fresh = s === "W1" ? honest(balance) : s === "W2" ? capped(balance, cfg) : await dimmerGuard(balance, cfg, lat);
      for (const { reader, x } of legit) {
        o.attempted++;
        const { answer, at } = await fresh.ask(reader, x);
        // Useful: the reader got the proof it asked for (or an honest "can't"), at the amount it asked.
        if (answer !== "declined" && at === x) o.allowed++;
      }
      const usual = s === "W1" ? honest(balance) : s === "W2" ? capped(balance, cfg) : await dimmerGuard(balance, cfg, lat);
      for (const { reader, x } of typical) {
        o.attemptedTypical++;
        const { answer, at } = await usual.ask(reader, x);
        if (answer !== "declined" && at === x) o.allowedTypical++;
      }
      o.latencyMs.push(...lat);
    }
  }
  for (const s of Object.values(out)) s.meanExposed /= Math.max(1, s.users);
  return out;
}
