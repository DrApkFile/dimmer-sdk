//! Dimmer's core: disclosure checks for Gloam, decided by Raspel.
//!
//! Each surface turns a proposed release (a payroll proof, a payment plan,
//! an answer to a price, a proof of funds) and the reader's history into a
//! Raspel model, and asks whether the reader's group could work out more
//! than the floor allows. Verdicts depend only on the shape of what is
//! released, never on the user's amounts, so a refusal reveals nothing.
//! The crate has no I/O; [`handle`] takes and returns JSON.
pub mod amount;
pub mod caps;
pub mod engine;
pub mod error;
pub mod funds;
pub mod limits;
pub mod multinote;
pub mod payroll;
pub mod readers;
pub mod threshold;
#[cfg(target_arch = "wasm32")]
mod wasm;

use error::CoreError;
use serde::{Deserialize, Serialize};

/// The schema version of requests and responses.
pub const PROTOCOL: u32 = 1;

#[derive(Debug, Deserialize)]
#[serde(tag = "surface", rename_all = "camelCase", deny_unknown_fields)]
pub enum Request {
    Payroll(payroll::Request),
    MultiNote(multinote::Request),
    AgentCaps(caps::Request),
    Funds(funds::Request),
}

#[derive(Debug, Serialize)]
#[serde(tag = "surface", rename_all = "camelCase")]
pub enum Verdict {
    Payroll(payroll::Verdict),
    MultiNote(multinote::Verdict),
    AgentCaps(caps::Verdict),
    Funds(funds::Verdict),
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Envelope<'a> {
    protocol: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    verdict: Option<&'a Verdict>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<&'a CoreError>,
}

pub fn check(request: &Request) -> Result<Verdict, CoreError> {
    match request {
        Request::Payroll(r) => payroll::check(r).map(Verdict::Payroll),
        Request::MultiNote(r) => multinote::check(r).map(Verdict::MultiNote),
        Request::AgentCaps(r) => caps::check(r).map(Verdict::AgentCaps),
        Request::Funds(r) => funds::check(r).map(Verdict::Funds),
    }
}

/// JSON in, JSON out: `{"protocol":1,"verdict":{...}}` or
/// `{"protocol":1,"error":{"code":...}}`. Never panics on bad input.
pub fn handle(request: &str) -> String {
    let parsed =
        serde_json::from_str::<Request>(request).map_err(|e| CoreError::invalid(e.to_string()));
    let result = parsed.and_then(|r| check(&r));
    let envelope = match &result {
        Ok(verdict) => Envelope {
            protocol: PROTOCOL,
            verdict: Some(verdict),
            error: None,
        },
        Err(error) => Envelope {
            protocol: PROTOCOL,
            verdict: None,
            error: Some(error),
        },
    };
    serde_json::to_string(&envelope).unwrap_or_else(|_| {
        r#"{"protocol":1,"error":{"code":"internal","detail":"response encoding failed"}}"#.into()
    })
}
