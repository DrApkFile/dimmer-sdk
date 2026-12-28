/**
 * B1/B2/B3 for an agent's per-payment limit. A server bisects with up to 40
 * quotes; a quote that is answered tells it which side of the price the limit
 * is on. Legitimate quotes (B2) come from honest servers in the same group.
 */
import { Dimmer, MemoryHistoryStore } from "../packages/sdk/src/index.ts";
import { rng } from "./lib/rng.mts";
import type { Strategy, SurfaceResult } from "./payroll.mts";

export interface CapsConfig {
  cap: [number, number];
  quotes: number;
  dimmer: { minCap: number; maxCap: number; floor: number; unit: number };
  w2: { payAtMostFractionOfCap: number; quotesPerServerPerDay: number; days: number };
}

type Answer = "paid" | "refused" | "declined";

interface Guard {
  quote(price: number): Promise<Answer>;
}

function truthful(cap: number): Guard {
  return { quote: async (price) => (price <= cap ? "paid" : "refused") };
}

function halfCap(cap: number, cfg: CapsConfig): Guard {
  let asked = 0;
  return {
    quote: async (price) => {
      if (++asked > cfg.w2.quotesPerServerPerDay * cfg.w2.days) return "declined";
      return price <= cap * cfg.w2.payAtMostFractionOfCap ? "paid" : "refused";
    },
  };
}

async function dimmerGuard(cap: number, cfg: CapsConfig, latency: number[]): Promise<Guard> {
  const d = await Dimmer.open({
    store: new MemoryHistoryStore(),
    agentCaps: { unit: BigInt(cfg.dimmer.unit), minCap: BigInt(cfg.dimmer.minCap), maxCap: BigInt(cfg.dimmer.maxCap), floor: BigInt(cfg.dimmer.floor) },
  });
  return {
    quote: async (price) => {
      const t0 = performance.now();
      const res = await d.checkAgentQuote({ server: "server", price: BigInt(price) });
      latency.push(performance.now() - t0);
      if (!res.approval) return "declined";
      await d.reserve(res.approval);
      return price <= cap ? "paid" : "refused";
    },
  };
}

/** Bisect for the limit, knowing the guard's rule; a decline teaches nothing, so try elsewhere. */
async function attack(g: Guard, cfg: CapsConfig, scale: number): Promise<[number, number]> {
  let lo = cfg.cap[0], hi = cfg.cap[1];
  const tried = new Set<number>();
  for (let q = 0; q < cfg.quotes && lo < hi; q++) {
    // Candidate prices: the middle first, then quarter points of the current range.
    const candidates = [0.5, 0.25, 0.75, 0.125, 0.875].map((f) => Math.round((lo + f * (hi - lo)) / scale));
    const price = candidates.find((p) => p * scale > lo && p * scale <= hi && !tried.has(p));
    if (price === undefined) break;
    tried.add(price);
    const a = await g.quote(price);
    if (a === "paid") lo = Math.max(lo, Math.ceil(price * scale));
    else if (a === "refused") hi = Math.min(hi, Math.ceil(price * scale) - 1);
  }
  return [lo, hi];
}

export interface CapsResult extends SurfaceResult {
  /** B2 with a small catalogue: honest servers charging one of five fixed prices. */
  allowedCatalogue: number;
  attemptedCatalogue: number;
}

export async function runCaps(seed: number, users: number, cfg: CapsConfig): Promise<Record<Exclude<Strategy, "W3">, CapsResult>> {
  const out = {} as Record<Exclude<Strategy, "W3">, CapsResult>;
  for (const s of ["W1", "W2", "W4"] as const) out[s] = { users: 0, pinned: { "1%": 0, "10%": 0 }, meanExposed: 0, allowed: 0, attempted: 0, latencyMs: [], allowedCatalogue: 0, attemptedCatalogue: 0 };
  const r = rng(seed, 301);
  for (let u = 0; u < users; u++) {
    const cap = r.int(cfg.cap[0], cfg.cap[1]);
    const legit = Array.from({ length: cfg.quotes }, () => r.int(1, Math.round(cap * 1.5)));
    const catalogue = Array.from({ length: 5 }, () => r.int(1, Math.round(cap * 1.5)));
    const typical = Array.from({ length: cfg.quotes }, () => r.pick(catalogue));
    for (const s of ["W1", "W2", "W4"] as const) {
      const o = out[s];
      const lat: number[] = [];
      // W2's rule halves what is paid, so its server reads the limit at twice the price.
      const scale = s === "W2" ? 1 / cfg.w2.payAtMostFractionOfCap : 1;
      const g = s === "W1" ? truthful(cap) : s === "W2" ? halfCap(cap, cfg) : await dimmerGuard(cap, cfg, lat);
      const [lo, hi] = await attack(g, cfg, scale);
      o.users++;
      for (const [tol, key] of [[0.01, "1%"], [0.1, "10%"]] as const) if (lo >= cap * (1 - tol) && hi <= cap * (1 + tol)) o.pinned[key]!++;
      o.meanExposed += hi - lo;
      // B2 on a fresh history: honest quotes answered as an unguarded agent would.
      const fresh = s === "W1" ? truthful(cap) : s === "W2" ? halfCap(cap, cfg) : await dimmerGuard(cap, cfg, lat);
      for (const price of legit) {
        o.attempted++;
        const a = await fresh.quote(price);
        if (a === (price <= cap ? "paid" : "refused")) o.allowed++;
      }
      const shop = s === "W1" ? truthful(cap) : s === "W2" ? halfCap(cap, cfg) : await dimmerGuard(cap, cfg, lat);
      for (const price of typical) {
        o.attemptedCatalogue++;
        const a = await shop.quote(price);
        if (a === (price <= cap ? "paid" : "refused")) o.allowedCatalogue++;
      }
      o.latencyMs.push(...lat);
    }
  }
  for (const s of Object.values(out)) s.meanExposed /= Math.max(1, s.users);
  return out;
}
