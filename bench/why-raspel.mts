/**
 * The preregistered benchmarks (PRD section 11): B1 secrets recovered under
 * attack, B2 useful actions still allowed, B3 check latency, for Gloam today
 * (W1), rules a careful engineer would add (W2), property testing (W3, where
 * it can guard at run time) and Dimmer on Raspel (W4).
 *
 *   cd bench && npx tsx why-raspel.mts [--users N] [--out dir]
 *
 * Writes results.json, results.md and manifest.json (git commit, checker
 * SHA-256, config SHA-256, Node version, SHA-256 of each result file).
 */
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { CORE_SHA256 } from "../packages/sdk/src/index.ts";
import { percentile } from "./lib/span.mts";
import { runPayroll, type Variant } from "./payroll.mts";
import { runMultiNote } from "./multinote.mts";
import { runCaps } from "./caps.mts";
import { runFunds } from "./funds.mts";

const here = dirname(fileURLToPath(import.meta.url));
const configText = readFileSync(join(here, "config.json"), "utf8");
const config = JSON.parse(configText);
const args = process.argv.slice(2);
const users = args.includes("--users") ? Number(args[args.indexOf("--users") + 1]) : config.usersPerSeed;
const stamp = new Date().toISOString().replace(/[:.]/g, "-");
const outDir = args.includes("--out") ? args[args.indexOf("--out") + 1]! : join(here, "..", "evidence", "bench", `run-${stamp}`);
mkdirSync(outDir, { recursive: true });
const sha = (s: string | Buffer) => createHash("sha256").update(s).digest("hex");
const started = Date.now();

type Agg = { users: number; pinned1: number; pinned10: number; exposedSum: number; allowed: number; attempted: number; lat: number[]; extra: Record<string, number> };
const agg = new Map<string, Agg>();
function add(key: string, r: { users: number; pinned: Record<string, number>; meanExposed: number; allowed: number; attempted: number; latencyMs: number[] }, extra: Record<string, number> = {}) {
  const a = agg.get(key) ?? { users: 0, pinned1: 0, pinned10: 0, exposedSum: 0, allowed: 0, attempted: 0, lat: [], extra: {} };
  a.users += r.users;
  a.pinned1 += r.pinned["1%"] ?? 0;
  a.pinned10 += r.pinned["10%"] ?? 0;
  a.exposedSum += r.meanExposed * r.users;
  a.allowed += r.allowed;
  a.attempted += r.attempted;
  for (const x of r.latencyMs) a.lat.push(x);
  for (const [k, v] of Object.entries(extra)) a.extra[k] = (a.extra[k] ?? 0) + v;
  agg.set(key, a);
}

for (const seed of config.seeds as number[]) {
  for (const variant of ["noneKnown", "oneKnownDimmerTold", "oneKnownDimmerNotTold"] as Variant[]) {
    const r = await runPayroll(seed, users, config.payroll, variant);
    for (const [s, v] of Object.entries(r)) add(`payroll/${variant}/${s}`, v);
    console.error(`seed ${seed} payroll ${variant} done (${((Date.now() - started) / 1000).toFixed(0)} s)`);
  }
  const m = await runMultiNote(seed, users, config.multiNote);
  for (const s of ["W1", "W2", "W3", "W4"] as const) {
    const v = m[s];
    add(`multiNote/${s}`, v, { linkedToDeposit: v.linkedToDeposit, pinnedCal1: v.pinnedCalibrated["1%"]!, pinnedCal10: v.pinnedCalibrated["10%"]!, payable: m.payable, short: m.short });
  }
  const c = await runCaps(seed, users, config.agentCaps);
  for (const [s, v] of Object.entries(c)) add(`agentCaps/${s}`, v, { allowedCatalogue: v.allowedCatalogue, attemptedCatalogue: v.attemptedCatalogue });
  const f = await runFunds(seed, users, config.funds);
  for (const [s, v] of Object.entries(f)) add(`funds/${s}`, v, { allowedTypical: v.allowedTypical, attemptedTypical: v.attemptedTypical });
  console.error(`seed ${seed} done (${((Date.now() - started) / 1000).toFixed(0)} s)`);
}

const pct = (n: number, d: number) => (d ? Math.round((1000 * n) / d) / 10 : null);
const rows = [...agg].map(([key, a]) => ({
  key,
  users: a.users,
  pinned1Pct: pct(a.pinned1, a.users),
  pinned10Pct: pct(a.pinned10, a.users),
  meanExposed: a.users ? a.exposedSum / a.users : null,
  allowedPct: pct(a.allowed, a.attempted),
  latencyMs: a.lat.length ? { p50: percentile(a.lat, 50), p95: percentile(a.lat, 95), n: a.lat.length } : null,
  extra: a.extra,
}));
let commit: string | null = null;
try {
  commit = execFileSync("git", ["rev-parse", "HEAD"], { cwd: here, encoding: "utf8" }).trim();
} catch {
  commit = null;
}
const results = { version: 1, usersPerSeed: users, seeds: config.seeds, rows };
const resultsText = JSON.stringify(results, null, 2) + "\n";
writeFileSync(join(outDir, "results.json"), resultsText);

const fmt = (x: number | null, unit = "%") => (x === null ? "n/a" : `${x}${unit}`);
const md: string[] = [`# Benchmarks (${users} users per seed, seeds ${config.seeds.join(", ")})`, ""];
md.push("| Surface / guard | Users | Pinned within 1% | within 10% | Useful actions allowed | Check p50 / p95 |", "|---|---|---|---|---|---|");
for (const r of rows) {
  const lat = r.latencyMs ? `${r.latencyMs.p50.toFixed(2)} / ${r.latencyMs.p95.toFixed(2)} ms` : "n/a";
  md.push(`| ${r.key} | ${r.users} | ${fmt(r.pinned1Pct)} | ${fmt(r.pinned10Pct)} | ${fmt(r.allowedPct)} | ${lat} |`);
}
const mdText = md.join("\n") + "\n";
writeFileSync(join(outDir, "results.md"), mdText);
const manifest = {
  date: new Date().toISOString(),
  durationSeconds: Math.round((Date.now() - started) / 1000),
  dimmerCommit: commit,
  checkerSha256: CORE_SHA256,
  configSha256: sha(configText),
  node: process.version,
  files: { "results.json": sha(resultsText), "results.md": sha(mdText) },
};
writeFileSync(join(outDir, "manifest.json"), JSON.stringify(manifest, null, 2) + "\n");
console.log(mdText);
console.log(`written to ${outDir}`);
