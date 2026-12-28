//! Limits on one check. Larger requests are refused with `too_large`.
/// Distinct private values (salaries, notes, a cap, a balance) in one model.
pub const MAX_INPUTS: usize = 2048;
/// Releases (proofs, payments, quotes) to one reader group, including the proposal.
pub const MAX_RELEASES: usize = 512;
/// Payments in one payroll run (Gloam's `PAYROLL_MAX_PAYMENTS_TOTAL` is lower).
pub const MAX_RUN_PAYMENTS: usize = 1024;
/// Gloam's payroll circuit slots per proof part (`PAYROLL_PROOF_SLOTS`).
pub const PAYROLL_PROOF_SLOTS: usize = 32;
/// Gloam's `MULTI_NOTE_MAX_PARTS`.
pub const MULTI_NOTE_MAX_PARTS: usize = 5;
/// Notes considered by the multi-note planner.
pub const MAX_NOTES: usize = 256;
