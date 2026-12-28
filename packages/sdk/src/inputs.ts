/** Input schemas. Every public call validates its argument before anything else. */
import { z } from "zod";
import { DimmerError } from "./errors.js";

export const labelSchema = z
  .string()
  .min(1)
  .max(200)
  .refine((s) => !/\p{Cc}/u.test(s), "must not contain control characters");

/** The largest amount Dimmer takes: 10^36 smallest units, beyond any real token supply. */
export const MAX_AMOUNT = 10n ** 36n;

/** Smallest-unit amounts: non-negative bigint, at most MAX_AMOUNT. */
export const amountSchema = z.bigint().nonnegative().max(MAX_AMOUNT);
const positiveAmount = z.bigint().positive().max(MAX_AMOUNT);

export const payrollRunSchema = z
  .object({
    id: labelSchema,
    /** Any increasing number per run, e.g. the pay date as days since 1970. */
    period: z.number().int().safe(),
    /**
     * Each person's pay in this run. Amounts stay on this device: Dimmer keeps
     * only a hash that is equal exactly when the amount is, so pay that returns
     * to an earlier amount is matched even across runs that were never proved.
     */
    payments: z.array(z.object({ employee: labelSchema, amount: positiveAmount }).strict()).min(1),
  })
  .strict();

/** One term of a known total: a person's pay in a run (default: the run being checked), times a whole number. */
export const knownTermSchema = z
  .object({
    employee: labelSchema,
    run: labelSchema.optional(),
    times: z
      .number()
      .int()
      .min(-1_000_000)
      .max(1_000_000)
      .refine((t) => t !== 0, "must not be 0")
      .optional(),
  })
  .strict();

/**
 * Something the reader may already know: one person's exact pay (their name),
 * or a total, such as a team's pay or the size of a raise
 * (`[{ employee, times: 1 }, { employee, run: "earlier", times: -1 }]`).
 */
export const knownSchema = z.union([
  labelSchema,
  z.object({ total: z.array(knownTermSchema).min(1).max(64) }).strict(),
]);

export const payrollCheckSchema = z
  .object({
    reader: labelSchema,
    run: payrollRunSchema,
    /** What this reader (or anyone they may share with) already knows, e.g. their own pay. Remembered for later checks. */
    known: z.array(knownSchema).max(256).optional(),
  })
  .strict();

export const noteSchema = z.object({ id: labelSchema, amount: positiveAmount }).strict();

export const multiNoteSchema = z
  .object({
    payee: labelSchema,
    amount: positiveAmount,
    notes: z.array(noteSchema),
    maxParts: z.number().int().min(1).max(5).optional(),
    /** The least share of each note kept as change, in basis points (default 500, 5%; 1 to 5000). */
    keepShareBps: z.number().int().min(1).max(5000).optional(),
  })
  .strict();

const RANGE_MESSAGE = "the range must be at most 2^62 units and the floor at most 4294967293 units (choose a larger unit)";

/** The checker counts a range in whole units: at most 2^62 of them, with a floor of at most 2^32 - 3 (two are kept for rounding). */
function countable(range: bigint, floor: bigint, unit: bigint | undefined): boolean {
  const u = unit ?? 1n;
  const steps = (floor + u - 1n) / u + (u > 1n ? 2n : 0n);
  return range / u <= 2n ** 62n && steps <= 2n ** 32n - 1n && steps <= range / u + 1n;
}

const limitRangeSchema = z
  .object({
    /** The largest limit the owner could set (public). */
    maxCap: positiveAmount,
    /** The smallest limit the owner could set (public); amounts at or below it are always covered. Default 0. */
    minCap: amountSchema.optional(),
    /** How wide, in smallest units, the range of possible limits must stay for the servers. */
    floor: positiveAmount,
    unit: positiveAmount.optional(),
  })
  .strict()
  .refine((s) => (s.minCap ?? 0n) < s.maxCap, "minCap must be below maxCap")
  .refine((s) => countable(s.maxCap - (s.minCap ?? 0n), s.floor, s.unit), RANGE_MESSAGE);

export const capsSettingsSchema = z
  .object({
    maxCap: positiveAmount,
    minCap: amountSchema.optional(),
    floor: positiveAmount,
    unit: positiveAmount.optional(),
    /**
     * Also protect the daily limit. Servers that pool what they are paid see
     * the day add up, so every answered quote tells them whether the daily
     * limit covers the day's spending plus the price. Each quote must then
     * carry `spentToday`. The cost: once the day passes `daily.minCap`, a
     * payment smaller than `daily.floor` would split the range of possible
     * limits too finely, so such payments are declined.
     */
    daily: limitRangeSchema.optional(),
  })
  .strict()
  .refine((s) => (s.minCap ?? 0n) < s.maxCap, "minCap must be below maxCap")
  .refine((s) => countable(s.maxCap - (s.minCap ?? 0n), s.floor, s.unit), RANGE_MESSAGE);

export const capsQuoteSchema = z
  .object({
    server: labelSchema,
    price: amountSchema,
    /** What the agent spent in the 24 hours before this quote. Required when the daily limit is protected. */
    spentToday: amountSchema.optional(),
  })
  .strict();

export const fundsSettingsSchema = z
  .object({ maxBalance: positiveAmount, floor: positiveAmount, unit: positiveAmount.optional() })
  .strict()
  .refine((s) => countable(s.maxBalance, s.floor, s.unit), RANGE_MESSAGE);

export const receiptsSettingsSchema = z
  .object({ maxPayment: positiveAmount, floor: positiveAmount, unit: positiveAmount.optional() })
  .strict()
  .refine((s) => countable(s.maxPayment, s.floor, s.unit), RANGE_MESSAGE);

/**
 * A reader asks "do you hold at least `threshold`?". Check it when the
 * question comes in, before you know whether you can prove it: the answer,
 * a proof or "I can't", tells the reader which side the balance is on.
 * `held` is every note you hold of this asset now (their spend markers).
 * Dimmer counts the answer as "the whole balance is at least `threshold`", so
 * a proof you then give must be backed by all of those notes: a proof backed
 * by some of them says more (the reader sees which notes back each proof, and
 * proofs backed by different notes add up).
 */
export const fundsCheckSchema = z
  .object({
    reader: labelSchema,
    threshold: amountSchema,
    held: z.array(labelSchema).max(256).optional(),
    /** Deprecated: the notes a proof used. Pass `held` instead. */
    nullifiers: z.array(labelSchema).max(256).optional(),
  })
  .strict();

/**
 * A reader asks "was that payment at least `min`?" (an "at least" receipt).
 * Check it when the question comes in, before you know the answer.
 * `payment` is the payment as the receipt shows it (its note commitment);
 * `note` is that note's spend marker whenever you held it, even if it is
 * spent now: pass it every time, so every question about the payment is tied
 * to the balance it was part of. (Leaving it out after another question named
 * it still works: Dimmer reuses the note it already knows.) A proof that shows the amount (a receipt with the amount
 * shown, or a balance proof) is checked the same way with `exact: true`.
 */
export const receiptCheckSchema = z
  .object({
    reader: labelSchema,
    payment: labelSchema,
    min: amountSchema,
    note: labelSchema.optional(),
    /** The proof shows the amount itself (a receipt with the amount, or a balance proof); `min` is the amount. */
    exact: z.boolean().optional(),
  })
  .strict();

export const groupsSchema = z.array(z.array(labelSchema).min(1)).optional();

export type PayrollRun = z.infer<typeof payrollRunSchema>;
export type PayrollCheck = z.infer<typeof payrollCheckSchema>;
export type Known = z.infer<typeof knownSchema>;
export type Note = z.infer<typeof noteSchema>;
export type MultiNoteRequest = z.infer<typeof multiNoteSchema>;
export type CapsSettings = z.infer<typeof capsSettingsSchema>;
export type CapsQuote = z.infer<typeof capsQuoteSchema>;
export type FundsSettings = z.infer<typeof fundsSettingsSchema>;
export type FundsCheck = z.infer<typeof fundsCheckSchema>;
export type ReceiptsSettings = z.infer<typeof receiptsSettingsSchema>;
export type ReceiptCheck = z.infer<typeof receiptCheckSchema>;

export function parseInput<T>(schema: z.ZodType<T>, value: unknown, what: string): T {
  const parsed = schema.safeParse(value);
  if (!parsed.success) {
    const issue = parsed.error.issues[0];
    const where = issue && issue.path.length > 0 ? `${what}.${issue.path.join(".")}` : what;
    throw new DimmerError("invalid_request", `${where}: ${issue?.message ?? "invalid"}`);
  }
  return parsed.data;
}

/** Amounts cross into the checker as canonical decimal strings. */
export const toDecimal = (value: bigint): string => value.toString(10);
