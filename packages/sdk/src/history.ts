/**
 * What each reader has already received, per surface, in one stored
 * document. Checks read it; only `reserve` adds to it, before anything is
 * shared, and only for an approval this instance issued, under ten minutes
 * old, whose reader group has received nothing new since the check. `cancel`
 * takes an entry back only when the host knows the share never happened.
 */
import { z } from "zod";
import { DimmerError } from "./errors.js";
import type { HistoryStore, Stored } from "./storage.js";

export const SURFACES = ["payroll", "agentCaps", "funds"] as const;
export type RecordedSurface = (typeof SURFACES)[number];

const entrySchema = z
  .object({
    id: z.string().min(1).max(200),
    at: z.number().int().nonnegative(),
    /** The readers this entry was released to (one reader per entry today). */
    readers: z.array(z.string()).min(1),
    /** The release exactly as the checker takes it in `history`. */
    release: z.unknown(),
    /** Payroll only: what the reader was said to know already (names, or totals with runs filled in). Counted in every later check. */
    known: z.array(z.unknown()).optional(),
  })
  .strict();

const documentSchema = z.object({ version: z.literal(1), entries: z.array(entrySchema) }).strict();

export type Entry = z.infer<typeof entrySchema>;

export interface Snapshot {
  readonly revision: number;
  readonly entries: readonly Entry[];
}

export const historyKey = (surface: RecordedSurface): string => `dimmer/v1/${surface}`;

function decode(stored: Stored | null): Snapshot {
  if (!stored) return { revision: 0, entries: [] };
  let raw: unknown;
  try {
    raw = JSON.parse(stored.value);
  } catch {
    throw new DimmerError("internal", "stored history is not JSON");
  }
  const parsed = documentSchema.safeParse(raw);
  if (!parsed.success) throw new DimmerError("internal", "stored history does not match its schema");
  return { revision: stored.revision, entries: parsed.data.entries };
}

export async function readHistory(store: HistoryStore, surface: RecordedSurface): Promise<Snapshot> {
  return decode(await store.load(historyKey(surface)));
}

/**
 * Payroll entries from before pay was matched by amount carry `raised` and no
 * `pay`. They can't be converted without the amounts, and reading them as new
 * unknowns would forget what the reader can link, so they stop the check.
 */
export function assertCurrentPayroll(snapshot: Snapshot): void {
  for (const e of snapshot.entries) {
    const payments = (e.release as { run?: { payments?: unknown } } | null)?.run?.payments;
    const current = Array.isArray(payments) && payments.every((p) => typeof p === "object" && p !== null && typeof (p as { pay?: unknown }).pay === "string");
    const facts = (e.known ?? []).every((k) => typeof k === "string" || (typeof k === "object" && k !== null && Array.isArray((k as { total?: unknown }).total)));
    if (!current || !facts) throw new DimmerError("history_outdated");
  }
}

/** Runs that later entries' known totals name, which a cancel must not remove. */
export function runsNamedByFacts(snapshot: Snapshot, except: string): Set<string> {
  const runs = new Set<string>();
  for (const e of snapshot.entries) {
    if (e.id === except) continue;
    for (const k of e.known ?? []) {
      const total = (k as { total?: { run?: unknown }[] } | null)?.total;
      if (Array.isArray(total)) for (const t of total) if (typeof t.run === "string") runs.add(t.run);
    }
  }
  return runs;
}

/** Everything any recorded payroll entry said its reader already knew, without repeats. */
export function knownSoFar(snapshot: Snapshot): unknown[] {
  return uniqueFacts(snapshot.entries.flatMap((e) => e.known ?? []));
}

/** Facts in a stable order without repeats, compared by their JSON. */
export function uniqueFacts(facts: readonly unknown[]): unknown[] {
  const byText = new Map<string, unknown>();
  for (const f of facts) byText.set(JSON.stringify(f), f);
  return [...byText.entries()].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)).map(([, f]) => f);
}

/** The same document without one entry, written with compare-and-swap. */
export async function removeEntry(store: HistoryStore, surface: RecordedSurface, base: Snapshot, id: string): Promise<boolean> {
  const value = JSON.stringify({ version: 1, entries: base.entries.filter((e) => e.id !== id) });
  return store.save(historyKey(surface), value, base.revision);
}

export async function appendEntry(store: HistoryStore, surface: RecordedSurface, base: Snapshot, entry: Entry): Promise<boolean> {
  const value = JSON.stringify({ version: 1, entries: [...base.entries, entry] });
  return store.save(historyKey(surface), value, base.revision);
}
