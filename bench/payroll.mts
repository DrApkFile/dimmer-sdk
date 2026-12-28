/**
 * B1/B2/B3 for payroll totals. A company proves every monthly run's total to
 * its accountant, and every third to the tax office, who pool what they get
 * and know who is on each run. What can they work out exactly?
 */
import { coreCheck } from "../packages/sdk/src/index.ts";
import { rng, type Rng } from "./lib/rng.mts";
import { Span, payrollParts } from "./lib/span.mts";

/** `pay` is the level key: equal exactly when the person's amount is equal. */
type Payment = { employee: string; pay: string };
type Run = { id: string; period: number; payments: Payment[] };
type Proof = { reader: "accountant" | "tax"; run: Run };
export type Strategy = "W1" | "W2" | "W3" | "W4";
export type Variant = "noneKnown" | "oneKnownDimmerTold" | "oneKnownDimmerNotTold";

export interface PayrollConfig {
  employees: [number, number];
  salary: { median: number; sigma: number };
  runs: number;
  hireRatePerMonth: number;
  leaveRatePerMonth: number;
  raiseRatePerEmployeeMonth: number;
  w3: { combinationsPerDecision: number; maxRows: number };
}

interface Company {
  proofs: Proof[];
  /** An employee on the first run, whose pay the accountant knows in the "one known" variants. */
  insider: string;
}

function company(r: Rng, cfg: PayrollConfig, id: string): Company {
  let next = 0;
  const hire = () => `${id}-e${next++}`;
  let roster = Array.from({ length: r.int(cfg.employees[0], cfg.employees[1]) }, hire);
  const insider = roster[0]!;
  const proofs: Proof[] = [];
  // Raises here are permanent, so a level is named by the run where it began.
  const level = new Map<string, string>();
  for (let k = 0; k < cfg.runs; k++) {
    const raised = new Set<string>();
    if (k > 0) {
      roster = roster.filter(() => !r.chance(cfg.leaveRatePerMonth));
      const hires = roster.length === 0 ? 1 : roster.filter(() => r.chance(cfg.hireRatePerMonth)).length;
      for (let h = 0; h < hires; h++) roster.push(hire());
      for (const e of roster) if (r.chance(cfg.raiseRatePerEmployeeMonth)) raised.add(e);
    }
    const runId = `${id}-m${k}`;
    for (const e of roster) if (raised.has(e) || !level.has(e)) level.set(e, runId);
    const run: Run = { id: runId, period: k + 1, payments: roster.map((e) => ({ employee: e, pay: level.get(e)! })) };
    proofs.push({ reader: "accountant", run });
    if (k % 3 === 2) proofs.push({ reader: "tax", run });
  }
  return { proofs, insider };
}

/** Pay levels: one unknown per person and pay level. */
function levels(proofs: Proof[]) {
  const index = new Map<string, number>();
  const keyOf = new Map<string, string[]>();
  for (const { run } of proofs) {
    if (keyOf.has(run.id)) continue;
    keyOf.set(
      run.id,
      run.payments.map((p) => {
        const key = `${p.employee}|${p.pay}`;
        if (!index.has(key)) index.set(key, index.size);
        return key;
      })
    );
  }
  return { index, keyOf };
}

function rowsOf(run: Run, keys: string[], index: Map<string, number>): bigint[][] {
  const rows: bigint[][] = [];
  let at = 0;
  for (const size of payrollParts(run.payments.length)) {
    const row = Array<bigint>(index.size).fill(0n);
    for (const key of keys.slice(at, at + size)) row[index.get(key)!]! += 1n;
    rows.push(row);
    at += size;
  }
  return rows;
}

/** Salary levels the readers can work out exactly from `shown`, beyond the ones they know. */
function exposedCount(shown: Proof[], all: Proof[], knownEmployee: string | null): number {
  const { index, keyOf } = levels(all);
  const span = new Span(index.size);
  const knownKeys = new Set([...index.keys()].filter((k) => knownEmployee !== null && k.startsWith(`${knownEmployee}|`)));
  for (const k of knownKeys) {
    const row = Array<bigint>(index.size).fill(0n);
    row[index.get(k)!] = 1n;
    span.add(row);
  }
  for (const p of shown) for (const row of rowsOf(p.run, keyOf.get(p.run.id)!, index)) span.add(row);
  let n = 0;
  for (const [key, i] of index) if (!knownKeys.has(key) && span.containsUnit(i)) n++;
  return n;
}

/** W3: random search for a combination of published part totals that isolates one unknown salary. */
function searchFindsLeak(r: Rng, shown: Proof[], all: Proof[], knownEmployee: string | null, cfg: PayrollConfig): boolean {
  const { index, keyOf } = levels(all);
  const rows: bigint[][] = [];
  for (const p of shown) rows.push(...rowsOf(p.run, keyOf.get(p.run.id)!, index));
  if (knownEmployee !== null) for (const [key, i] of index) if (key.startsWith(`${knownEmployee}|`)) {
    const row = Array<bigint>(index.size).fill(0n);
    row[i] = 1n;
    rows.push(row);
  }
  const known = new Set([...index].filter(([k]) => knownEmployee !== null && k.startsWith(`${knownEmployee}|`)).map(([, i]) => i));
  const isolates = (v: bigint[]) => {
    let at = -1;
    for (let i = 0; i < v.length; i++) {
      if (v[i] === 0n) continue;
      if (at >= 0 || (v[i] !== 1n && v[i] !== -1n)) return false;
      at = i;
    }
    return at >= 0 && !known.has(at);
  };
  for (let t = 0; t < cfg.w3.combinationsPerDecision && rows.length; t++) {
    const m = r.int(1, Math.min(cfg.w3.maxRows, rows.length));
    const v = Array<bigint>(index.size).fill(0n);
    for (let j = 0; j < m; j++) {
      const row = r.pick(rows);
      const sign = r.chance(0.5) ? 1n : -1n;
      for (let i = 0; i < v.length; i++) v[i]! += sign * row[i]!;
    }
    if (isolates(v)) return true;
  }
  return false;
}

async function dimmerAllows(shown: Proof[], next: Proof, known: string[]): Promise<boolean> {
  const res = (await coreCheck({
    surface: "payroll",
    proposal: { reader: next.reader, run: next.run },
    history: shown.map((p) => ({ reader: p.reader, run: p.run })),
    known,
  })) as { verdict?: { kind: string }; error?: { code: string; detail?: string } };
  if (!res.verdict) throw new Error(`payroll check failed: ${res.error?.code} ${res.error?.detail ?? ""}`);
  return res.verdict.kind === "allow";
}

export interface SurfaceResult {
  users: number;
  pinned: Record<string, number>;
  meanExposed: number;
  allowed: number;
  attempted: number;
  latencyMs: number[];
}

export async function runPayroll(seed: number, users: number, cfg: PayrollConfig, variant: Variant): Promise<Record<Strategy, SurfaceResult>> {
  const out = {} as Record<Strategy, SurfaceResult>;
  for (const s of ["W1", "W2", "W3", "W4"] as Strategy[]) out[s] = { users: 0, pinned: { "1%": 0, "10%": 0 }, meanExposed: 0, allowed: 0, attempted: 0, latencyMs: [] };
  const people = rng(seed, 101);
  const search = rng(seed, 102);
  for (let u = 0; u < users; u++) {
    const c = company(people, cfg, `s${seed}u${u}`);
    const knownEmployee = variant === "noneKnown" ? null : c.insider;
    const told = variant === "oneKnownDimmerTold" ? [c.insider] : [];
    for (const s of ["W1", "W2", "W3", "W4"] as Strategy[]) {
      const shown: Proof[] = [];
      const r = out[s];
      for (const p of c.proofs) {
        r.attempted++;
        const t0 = performance.now();
        let ok: boolean;
        if (s === "W1") ok = true;
        else if (s === "W2") {
          const n = p.run.payments.length;
          ok = n >= 3 && !shown.some((q) => q.reader === p.reader && Math.abs(q.run.payments.length - n) === 1);
        } else if (s === "W3") ok = !searchFindsLeak(search, [...shown, p], c.proofs, knownEmployee, cfg);
        else ok = await dimmerAllows(shown, p, told);
        r.latencyMs.push(performance.now() - t0);
        if (ok) {
          shown.push(p);
          r.allowed++;
        }
      }
      const exposed = exposedCount(shown, c.proofs, knownEmployee);
      r.users++;
      r.meanExposed += exposed;
      // Exact recovery pins a salary at every tolerance.
      if (exposed > 0) {
        r.pinned["1%"]!++;
        r.pinned["10%"]!++;
      }
    }
  }
  for (const s of Object.values(out)) s.meanExposed /= Math.max(1, s.users);
  return out;
}
