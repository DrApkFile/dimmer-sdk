export { Dimmer, APPROVAL_TTL_MS } from "./dimmer.js";
export type { Approval, DimmerOptions, PayrollResult, CapsResult, FundsResult, ReserveOutcome, CancelOutcome } from "./dimmer.js";
export { DimmerError, ERROR_CODES, ERROR_INFO } from "./errors.js";
export type { ErrorCode } from "./errors.js";
export { MemoryHistoryStore } from "./storage.js";
export type { HistoryStore, Stored } from "./storage.js";
export { MAX_AMOUNT } from "./inputs.js";
export type { PayrollCheck, PayrollRun, Known, Note, MultiNoteRequest, CapsQuote, CapsSettings, FundsCheck, FundsSettings, ReceiptCheck, ReceiptsSettings } from "./inputs.js";
export type { PayrollVerdict, MultiNoteVerdict, CapsVerdict, FundsVerdict, Exposure, PlanPart, GloamPlan } from "./protocol.js";
export { explain } from "./explain.js";
export { CORE_SHA256 } from "./wasm.js";
/**
 * The checker's raw JSON interface (one request, its response envelope), for
 * audits and CI that need verdicts outside the history and approval flow.
 * Applications use `Dimmer`.
 */
export { callCore as coreCheck } from "./core.js";
