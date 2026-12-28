/** Schemas for the checker's responses. Anything else is an internal error. */
import { z } from "zod";
import { DimmerError, ERROR_CODES } from "./errors.js";

const amount = z.string().regex(/^(0|[1-9]\d*)$/);
const label = z.string().min(1).max(200);

const exposure = z.object({ employee: label, sinceRun: label, runs: z.array(label) }).strict();

export const payrollVerdict = z.discriminatedUnion("kind", [
  z
    .object({
      surface: z.literal("payroll"),
      kind: z.literal("allow"),
      group: z.array(label),
      parts: z.array(z.number().int().positive()),
      alreadyExposed: z.array(exposure),
    })
    .strict(),
  z
    .object({
      surface: z.literal("payroll"),
      kind: z.literal("refuse"),
      group: z.array(label),
      parts: z.array(z.number().int().positive()),
      exposed: z.array(exposure).min(1),
      alreadyExposed: z.array(exposure),
      alternatives: z.array(
        z.discriminatedUnion("kind", [
          z.object({ kind: z.literal("leaveOut"), employees: z.array(label).min(1), payments: z.number().int().positive() }).strict(),
          z.object({ kind: z.literal("otherReader") }).strict(),
        ])
      ),
    })
    .strict(),
]);

const part = z.object({ noteId: label, noteAmount: amount, amount, change: amount }).strict();
const gloamPlan = z.discriminatedUnion("kind", [
  z.object({ kind: z.literal("single"), parts: z.array(part).length(1) }).strict(),
  z.object({ kind: z.literal("multi"), parts: z.array(part).min(2), exposes: z.array(label) }).strict(),
  z.object({ kind: z.literal("short"), short: amount }).strict(),
  z.object({ kind: z.literal("tooMany"), needed: z.number().int(), maxParts: z.number().int() }).strict(),
]);

export const multiNoteVerdict = z.discriminatedUnion("kind", [
  z.object({ surface: z.literal("multiNote"), kind: z.literal("plan"), parts: z.array(part).min(1), gloam: gloamPlan }).strict(),
  z.object({ surface: z.literal("multiNote"), kind: z.literal("short"), short: amount, gloam: gloamPlan }).strict(),
  z.object({ surface: z.literal("multiNote"), kind: z.literal("noSafePlan"), gloam: gloamPlan }).strict(),
]);

export const capsVerdict = z.discriminatedUnion("kind", [
  /** `record` is false when the answer tells the servers nothing new, so it is the same for every limit and isn't kept. */
  z.object({ surface: z.literal("agentCaps"), kind: z.literal("answer"), group: z.array(label), record: z.boolean() }).strict(),
  z.object({ surface: z.literal("agentCaps"), kind: z.literal("decline"), group: z.array(label) }).strict(),
]);

export const fundsVerdict = z.discriminatedUnion("kind", [
  z.object({ surface: z.literal("funds"), kind: z.literal("allow"), group: z.array(label) }).strict(),
  z.object({ surface: z.literal("funds"), kind: z.literal("refuse"), group: z.array(label), safeThreshold: amount.nullable() }).strict(),
]);

const coreError = z.object({ code: z.enum(ERROR_CODES), detail: z.string().optional() }).strict();

export type PayrollVerdict = z.infer<typeof payrollVerdict>;
export type MultiNoteVerdict = z.infer<typeof multiNoteVerdict>;
export type CapsVerdict = z.infer<typeof capsVerdict>;
export type FundsVerdict = z.infer<typeof fundsVerdict>;
export type Exposure = z.infer<typeof exposure>;
export type PlanPart = z.infer<typeof part>;
export type GloamPlan = z.infer<typeof gloamPlan>;

/** Validate a checker response against the verdict schema for its surface. */
export function readVerdict<T>(response: unknown, schema: z.ZodType<T>): T {
  const envelope = z.object({ protocol: z.literal(1), verdict: z.unknown().optional(), error: coreError.optional() }).strict().safeParse(response);
  if (!envelope.success) throw new DimmerError("internal", "unreadable checker response");
  if (envelope.data.error) throw new DimmerError(envelope.data.error.code, envelope.data.error.detail);
  const verdict = schema.safeParse(envelope.data.verdict);
  if (!verdict.success) throw new DimmerError("internal", "checker verdict did not match its schema");
  return verdict.data;
}
