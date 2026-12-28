/** Every way a Dimmer call can fail. Each one means nothing was allowed. */
export const ERROR_CODES = [
  "invalid_request",
  "too_large",
  "solver_needed",
  "inconclusive",
  "internal",
  "core_unavailable",
  "history_conflict",
  "approval_expired",
  "approval_stale",
  "approval_unknown",
  "reservation_in_use",
  "history_outdated",
] as const;

export type ErrorCode = (typeof ERROR_CODES)[number];

interface ErrorInfo {
  readonly message: string;
  readonly retryable: boolean;
  readonly nextAction: string;
}

export const ERROR_INFO = {
  invalid_request: {
    message: "Dimmer could not read this request. Nothing was shared.",
    retryable: false,
    nextAction: "Fix the input named in the detail and check again.",
  },
  too_large: {
    message: "This is more than Dimmer checks in one go. Nothing was shared.",
    retryable: false,
    nextAction: "Split it into smaller runs, payments or groups.",
  },
  solver_needed: {
    message: "This history is bigger than Dimmer can check on this device (for example roughly 450 linked pay levels, large multipliers in known totals, or many receipt questions on each of four or more held payments). Nothing was shared.",
    retryable: false,
    nextAction: "Prove to a reader in a separate group, keep known totals to small multipliers, or ask fewer, rounder questions.",
  },
  inconclusive: {
    message: "Dimmer couldn't finish checking. Nothing was shared.",
    retryable: true,
    nextAction: "Try again; if it repeats, share less in one step.",
  },
  internal: {
    message: "Dimmer hit an internal error. Nothing was shared.",
    retryable: false,
    nextAction: "Report it with the detail.",
  },
  core_unavailable: {
    message: "Dimmer's checker could not start on this device. Nothing was shared.",
    retryable: true,
    nextAction: "Reload and try again.",
  },
  history_conflict: {
    message: "Something else changed what this reader has received. Nothing was reserved, so do not share.",
    retryable: true,
    nextAction: "Check again, then reserve before sharing.",
  },
  approval_expired: {
    message: "This approval is more than 10 minutes old. Nothing was reserved, so do not share.",
    retryable: true,
    nextAction: "Check again before sharing.",
  },
  approval_stale: {
    message: "This reader's group received something else since the check. Nothing was reserved, so do not share.",
    retryable: true,
    nextAction: "Check again before sharing.",
  },
  approval_unknown: {
    message: "This approval did not come from this Dimmer instance. Nothing was reserved, so do not share.",
    retryable: false,
    nextAction: "Reserve only approvals returned by a check in this instance.",
  },
  reservation_in_use: {
    message: "A later proof's known facts name this run, so this reservation stays counted.",
    retryable: false,
    nextAction: "Leave it: a release counted but never sent only makes later checks stricter.",
  },
  history_outdated: {
    message: "This history was written by an older Dimmer and can't be read safely. Nothing was shared.",
    retryable: false,
    nextAction: "Don't share on this surface until the history is migrated; it cannot be converted without the original amounts.",
  },
} as const satisfies Record<ErrorCode, ErrorInfo>;

export class DimmerError extends Error {
  readonly code: ErrorCode;
  readonly retryable: boolean;
  readonly nextAction: string;
  readonly detail: string | undefined;

  constructor(code: ErrorCode, detail?: string) {
    super(detail ? `${ERROR_INFO[code].message} (${detail})` : ERROR_INFO[code].message);
    this.name = "DimmerError";
    this.code = code;
    this.retryable = ERROR_INFO[code].retryable;
    this.nextAction = ERROR_INFO[code].nextAction;
    this.detail = detail;
  }
}
