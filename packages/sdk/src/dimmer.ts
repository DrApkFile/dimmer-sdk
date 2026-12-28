/**
 * The public entry point. `Dimmer.open` takes the store Gloam already uses
 * for app data; each surface's `check` returns a verdict and, when sharing is
 * safe, an approval. Pass the approval to `reserve` before sharing: from then
 * on Dimmer counts the release as shared. If the share then certainly did not
 * happen, `cancel` takes it back. If `reserve` fails, do not share.
 */
import { callCore, warmUp } from "./core.js";
import { DimmerError } from "./errors.js";
import {
  appendEntry,
  knownSoFar,
  assertCurrentPayroll,
  readHistory,
  removeEntry,
  runsNamedByFacts,
  uniqueFacts,
  type Entry,
  type RecordedSurface,
  type Snapshot,
} from "./history.js";
import {
  capsQuoteSchema,
  capsSettingsSchema,
  fundsCheckSchema,
  fundsSettingsSchema,
  receiptCheckSchema,
  receiptsSettingsSchema,
  groupsSchema,
  multiNoteSchema,
  parseInput,
  payrollCheckSchema,
  toDecimal,
  type CapsQuote,
  type Known,
  type CapsSettings,
  type FundsCheck,
  type FundsSettings,
  type ReceiptCheck,
  type ReceiptsSettings,
  type MultiNoteRequest,
  type PayrollCheck,
} from "./inputs.js";
import {
  capsVerdict,
  fundsVerdict,
  multiNoteVerdict,
  payrollVerdict,
  readVerdict,
  type CapsVerdict,
  type FundsVerdict,
  type MultiNoteVerdict,
  type PayrollVerdict,
} from "./protocol.js";
import type { HistoryStore } from "./storage.js";

/** How long an approval stays valid. */
export const APPROVAL_TTL_MS = 10 * 60 * 1000;

export interface DimmerOptions {
  /** Where history lives. Gloam passes its encrypted app-data store. */
  readonly store: HistoryStore;
  /** Readers that may pool what they receive, per surface. Default: everyone pools. */
  readonly groups?: {
    readonly payroll?: readonly (readonly string[])[];
    readonly agentCaps?: readonly (readonly string[])[];
    readonly funds?: readonly (readonly string[])[];
  };
  /** Agent caps settings, needed only for `agentCaps`. */
  readonly agentCaps?: CapsSettings;
  /** Funds proof settings, needed for `checkFunds` and `checkReceipt`. */
  readonly funds?: FundsSettings;
  /** "At least" receipt settings, needed for `checkReceipt`. */
  readonly receipts?: ReceiptsSettings;
  /** For tests. */
  readonly now?: () => number;
  /** For tests. Must be cryptographically random in production. */
  readonly randomBytes?: (length: number) => Uint8Array;
}

/** Proof that a check allowed a release. Only `reserve` and `cancel` read it. */
export interface Approval {
  readonly id: string;
  readonly surface: RecordedSurface;
  readonly expiresAt: number;
}

export type Checked<V> = V extends { kind: "allow" | "answer" }
  ? { readonly verdict: V; readonly approval: Approval }
  : { readonly verdict: V; readonly approval: null };

export type PayrollResult = Checked<PayrollVerdict>;
export type CapsResult = Checked<CapsVerdict>;
export type FundsResult = Checked<FundsVerdict>;

export type ReserveOutcome = "reserved" | "alreadyReserved";
export type CancelOutcome = "cancelled" | "notReserved";

interface Pending {
  readonly surface: RecordedSurface;
  /** Every entry id on the surface when the check ran. */
  readonly seen: readonly string[];
  readonly entry: Entry;
  /** False when the release adds nothing to keep (an agent quote that tells the servers nothing new). */
  readonly record: boolean;
  /** The same check again against another history: stale if it no longer allows this release, else whether to keep it. */
  readonly recheck: (history: Snapshot) => Promise<"stale" | "skip" | "record">;
}

/**
 * The readers who may pool with `reader`, as the checker sees them: with
 * explicit groups, the group that holds `reader` (or `reader` alone); with
 * none, everyone who appears in the history.
 */
function poolOf(reader: string, groups: readonly (readonly string[])[], history: Snapshot): Set<string> {
  if (groups.length > 0) return new Set(groups.find((g) => g.includes(reader)) ?? [reader]);
  return new Set([reader, ...history.entries.flatMap((e) => e.readers)]);
}

const defaultRandom = (length: number): Uint8Array => {
  const bytes = new Uint8Array(length);
  globalThis.crypto.getRandomValues(bytes);
  return bytes;
};

const hex = (bytes: Uint8Array): string => Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");

/**
 * The pay level the checker sees: equal exactly when the person and amount
 * are equal. Hashed so stored history does not hold salaries in plain text
 * (a hash of a salary can still be guessed; the history store must stay private).
 */
async function payLevel(employee: string, amount: bigint): Promise<string> {
  const text = new TextEncoder().encode(`dimmer/pay/v1\u0000${employee}\u0000${amount.toString(10)}`);
  const digest = new Uint8Array(await globalThis.crypto.subtle.digest("SHA-256", text));
  return hex(digest.subarray(0, 16));
}

/** Fill in each term's run (default: the run being checked) and its multiplier, so a fact means the same later. */
function resolveKnown(known: readonly Known[] | undefined, runId: string): unknown[] {
  return (known ?? []).map((k) =>
    typeof k === "string"
      ? k
      : { total: k.total.map((t) => ({ employee: t.employee, run: t.run ?? runId, times: t.times ?? 1 })) }
  );
}

export class Dimmer {
  readonly #store: HistoryStore;
  readonly #groups: Readonly<Record<RecordedSurface, string[][]>>;
  readonly #caps: CapsSettings | undefined;
  readonly #funds: FundsSettings | undefined;
  readonly #receipts: ReceiptsSettings | undefined;
  readonly #now: () => number;
  readonly #random: (length: number) => Uint8Array;
  readonly #pending = new WeakMap<Approval, Pending>();

  private constructor(options: DimmerOptions) {
    this.#store = options.store;
    const group = (g: unknown, name: string): string[][] =>
      (parseInput(groupsSchema, g, `groups.${name}`) ?? []).map((members) => [...members]);
    this.#groups = {
      payroll: group(options.groups?.payroll, "payroll"),
      agentCaps: group(options.groups?.agentCaps, "agentCaps"),
      funds: group(options.groups?.funds, "funds"),
    };
    this.#caps = options.agentCaps && parseInput(capsSettingsSchema, options.agentCaps, "agentCaps");
    this.#funds = options.funds && parseInput(fundsSettingsSchema, options.funds, "funds");
    this.#receipts = options.receipts && parseInput(receiptsSettingsSchema, options.receipts, "receipts");
    this.#now = options.now ?? Date.now;
    this.#random = options.randomBytes ?? defaultRandom;
  }

  /** Validate options and load the checker. */
  static async open(options: DimmerOptions): Promise<Dimmer> {
    const dimmer = new Dimmer(options);
    await warmUp();
    return dimmer;
  }

  /**
   * Before proving a payroll total to `reader`: could the reader's group then
   * work out any employee's exact pay from everything it has received?
   */
  async checkPayroll(input: PayrollCheck): Promise<PayrollResult> {
    const { reader, run, known } = parseInput(payrollCheckSchema, input, "payroll");
    const payments = await Promise.all(
      run.payments.map(async (p) => ({ employee: p.employee, pay: await payLevel(p.employee, p.amount) }))
    );
    const release = { reader, run: { id: run.id, period: run.period, payments } };
    const told = resolveKnown(known, run.id);
    const ask = async (history: Snapshot): Promise<PayrollVerdict> => {
      assertCurrentPayroll(history);
      // What a reader knows stays known: earlier facts told for anyone this reader pools with count in every later check.
      const pool = poolOf(reader, this.#groups.payroll, history);
      const earlier = history.entries.filter((e) => e.readers.some((r) => pool.has(r)));
      return readVerdict(
        await callCore({
          surface: "payroll",
          proposal: release,
          history: history.entries.map((e) => e.release),
          groups: this.#groups.payroll,
          known: uniqueFacts([...knownSoFar({ revision: history.revision, entries: earlier }), ...told]),
        }),
        payrollVerdict
      );
    };
    const history = await readHistory(this.#store, "payroll");
    const verdict = await ask(history);
    return this.#approve(verdict, "payroll", history, [reader], release, ask, told) as PayrollResult;
  }

  /**
   * Plan a payment from several notes so the payee learns the amount paid
   * and nothing about the notes behind it. Pure: nothing is recorded.
   */
  async planMultiNote(input: MultiNoteRequest): Promise<MultiNoteVerdict> {
    const request = parseInput(multiNoteSchema, input, "multiNote");
    return readVerdict(
      await callCore({
        surface: "multiNote",
        payee: request.payee,
        amount: toDecimal(request.amount),
        notes: request.notes.map((n) => ({ id: n.id, amount: toDecimal(n.amount) })),
        ...(request.maxParts === undefined ? {} : { maxParts: request.maxParts }),
        ...(request.keepShareBps === undefined ? {} : { keepShareBps: request.keepShareBps }),
        entropy: hex(this.#random(32)),
      }),
      multiNoteVerdict
    );
  }

  /**
   * Before an agent answers a priced request: would answering let the
   * servers that pool answers narrow its spending cap past the floor?
   * On `decline`, refuse the request whatever the cap; that reveals nothing.
   */
  async checkAgentQuote(input: CapsQuote): Promise<CapsResult> {
    const settings = this.#caps;
    if (!settings) throw new DimmerError("invalid_request", "agentCaps settings were not given to Dimmer.open");
    const quote = parseInput(capsQuoteSchema, input, "quote");
    const daily = settings.daily;
    if (daily && quote.spentToday === undefined) {
      throw new DimmerError("invalid_request", "quote.spentToday: required while the daily limit is protected");
    }
    const ask = async (history: Snapshot): Promise<CapsVerdict> =>
      readVerdict(
        await callCore({
          surface: "agentCaps",
          server: quote.server,
          price: toDecimal(quote.price),
          maxCap: toDecimal(settings.maxCap),
          ...(settings.minCap === undefined ? {} : { minCap: toDecimal(settings.minCap) }),
          floor: toDecimal(settings.floor),
          ...(settings.unit === undefined ? {} : { unit: toDecimal(settings.unit) }),
          history: history.entries.map((e) => e.release),
          groups: this.#groups.agentCaps,
          ...(daily && quote.spentToday !== undefined
            ? {
                daily: {
                  maxCap: toDecimal(daily.maxCap),
                  ...(daily.minCap === undefined ? {} : { minCap: toDecimal(daily.minCap) }),
                  floor: toDecimal(daily.floor),
                  ...(daily.unit === undefined ? {} : { unit: toDecimal(daily.unit) }),
                },
                spent: toDecimal(quote.spentToday),
              }
            : {}),
        }),
        capsVerdict
      );
    const history = await readHistory(this.#store, "agentCaps");
    const verdict = await ask(history);
    const release = {
      server: quote.server,
      price: toDecimal(quote.price),
      answered: true,
      ...(quote.spentToday === undefined ? {} : { spent: toDecimal(quote.spentToday) }),
    };
    // An answer that adds no new cut is the same for every limit; it isn't kept, so cheap calls never fill the history.
    const record = verdict.kind === "answer" ? verdict.record : true;
    return this.#approve(verdict, "agentCaps", history, [quote.server], release, ask, undefined, record) as CapsResult;
  }

  /**
   * When `reader` asks "do you hold at least threshold?", before you look
   * at whether you can prove it. Whatever you then answer, a proof or "I
   * can't", the reader learns which side of the line your balance is on, so
   * reserve the approval before answering either way; a "no" counts as much
   * as a "yes". On refuse, answer neither: decline the question, which
   * reveals nothing, or offer `safeThreshold`, the largest safe amount.
   * Pass `held`: every note you hold of this asset now.
   */
  async checkFunds(input: FundsCheck): Promise<FundsResult> {
    const proof = parseInput(fundsCheckSchema, input, "funds");
    const release = {
      reader: proof.reader,
      threshold: toDecimal(proof.threshold),
      ...(proof.nullifiers?.length ? { nullifiers: proof.nullifiers } : {}),
      ...(proof.held?.length ? { held: proof.held } : {}),
    };
    return this.#checkBalance(proof.reader, release);
  }

  /**
   * When `reader` asks "was that payment at least min?", before you look
   * at the payment. Reserve before answering, yes or "I can't", as for
   * `checkFunds`. A payment you held at a funds question is part of that
   * balance, so funds questions and its receipts are checked together; pass
   * its `note` every time, even once it is spent.
   */
  async checkReceipt(input: ReceiptCheck): Promise<FundsResult> {
    if (!this.#receipts) throw new DimmerError("invalid_request", "receipts settings were not given to Dimmer.open");
    const receipt = parseInput(receiptCheckSchema, input, "receipt");
    const release = {
      reader: receipt.reader,
      payment: receipt.payment,
      min: toDecimal(receipt.min),
      ...(receipt.note === undefined ? {} : { note: receipt.note }),
      ...(receipt.exact ? { exact: true } : {}),
    };
    return this.#checkBalance(receipt.reader, release);
  }

  async #checkBalance(reader: string, release: Record<string, unknown>): Promise<FundsResult> {
    const settings = this.#funds;
    if (!settings) throw new DimmerError("invalid_request", "funds settings were not given to Dimmer.open");
    const receipts = this.#receipts;
    const ask = async (history: Snapshot): Promise<FundsVerdict> =>
      readVerdict(
        await callCore({
          surface: "funds",
          proposal: release,
          maxBalance: toDecimal(settings.maxBalance),
          floor: toDecimal(settings.floor),
          ...(settings.unit === undefined ? {} : { unit: toDecimal(settings.unit) }),
          history: history.entries.map((e) => e.release),
          groups: this.#groups.funds,
          ...(receipts
            ? {
                receipts: {
                  maxPayment: toDecimal(receipts.maxPayment),
                  floor: toDecimal(receipts.floor),
                  ...(receipts.unit === undefined ? {} : { unit: toDecimal(receipts.unit) }),
                },
              }
            : {}),
        }),
        fundsVerdict
      );
    const history = await readHistory(this.#store, "funds");
    const verdict = await ask(history);
    return this.#approve(verdict, "funds", history, [reader], release, ask) as FundsResult;
  }

  /**
   * Reserve a release before sharing it: from now on every check counts it
   * as shared. Call it before the proof or answer leaves the device, and do
   * not share if it throws. Safe to call twice. Fails closed when the
   * approval is unknown, older than ten minutes, or the reader's group
   * received something else since the check.
   */
  async reserve(approval: Approval): Promise<ReserveOutcome> {
    const pending = this.#pending.get(approval);
    if (!pending) throw new DimmerError("approval_unknown");
    for (let attempt = 0; attempt < 5; attempt++) {
      const current = await readHistory(this.#store, pending.surface);
      if (current.entries.some((e) => e.id === pending.entry.id)) return "alreadyReserved";
      if (this.#now() > approval.expiresAt) throw new DimmerError("approval_expired");
      // Anything added since the check, to any reader (another tab, another
      // process, a reader nobody had seen), means the check runs again on what
      // the history holds now; the release goes in only if it still passes.
      const unchanged = current.entries.length === pending.seen.length && current.entries.every((e, i) => e.id === pending.seen[i]);
      const now = unchanged ? (pending.record ? "record" : "skip") : await pending.recheck(current);
      if (now === "stale") throw new DimmerError("approval_stale");
      // Nothing new to keep: the answer is the same whatever the private amount.
      if (now === "skip") return "reserved";
      if (await appendEntry(this.#store, pending.surface, current, pending.entry)) return "reserved";
    }
    throw new DimmerError("history_conflict");
  }

  /**
   * Take back a reservation when the host knows the share never happened,
   * for example the proof failed before anything was sent. For a funds or
   * receipt question, only when no answer of any kind reached the reader:
   * an "I can't" is an answer. When in doubt,
   * leave it: a release counted but never sent only makes later checks
   * stricter. Works only in the instance that issued the approval.
   */
  async cancel(approval: Approval): Promise<CancelOutcome> {
    const pending = this.#pending.get(approval);
    if (!pending) throw new DimmerError("approval_unknown");
    for (let attempt = 0; attempt < 5; attempt++) {
      const current = await readHistory(this.#store, pending.surface);
      if (!current.entries.some((e) => e.id === pending.entry.id)) return "notReserved";
      if (pending.surface === "payroll") {
        // A known total names a run by id; keep the run while another entry
        // still has it or a fact names it, so the fact can still be read.
        const runId = (pending.entry.release as { run: { id: string } }).run.id;
        const elsewhere = current.entries.some(
          (e) => e.id !== pending.entry.id && (e.release as { run?: { id?: string } }).run?.id === runId
        );
        if (!elsewhere && runsNamedByFacts(current, pending.entry.id).has(runId)) throw new DimmerError("reservation_in_use");
      }
      if (await removeEntry(this.#store, pending.surface, current, pending.entry.id)) return "cancelled";
    }
    throw new DimmerError("history_conflict");
  }

  #approve(
    verdict: { kind: string },
    surface: RecordedSurface,
    history: Snapshot,
    readers: readonly string[],
    release: unknown,
    ask: (history: Snapshot) => Promise<{ kind: string; record?: boolean }>,
    known?: readonly unknown[],
    record = true
  ): { verdict: unknown; approval: Approval | null } {
    if (verdict.kind !== "allow" && verdict.kind !== "answer") return { verdict, approval: null };
    const now = this.#now();
    const approval: Approval = Object.freeze({ id: hex(this.#random(16)), surface, expiresAt: now + APPROVAL_TTL_MS });
    this.#pending.set(approval, {
      surface,
      seen: history.entries.map((e) => e.id),
      entry: { id: approval.id, at: now, readers: [...readers], release, ...(known?.length ? { known: uniqueFacts(known) } : {}) },
      record,
      recheck: async (h) => {
        const again = await ask(h);
        if (again.kind !== "allow" && again.kind !== "answer") return "stale";
        return again.record === false ? "skip" : "record";
      },
    });
    return { verdict, approval };
  }
}
