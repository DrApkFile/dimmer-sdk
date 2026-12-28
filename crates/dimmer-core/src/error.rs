//! The closed set of reasons a check can fail. Every one is a refusal to the
//! caller: nothing is ever allowed because a check could not finish.
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "code", content = "detail", rename_all = "snake_case")]
pub enum CoreError {
    /// The request did not match the schema or broke a rule (detail says which).
    InvalidRequest(String),
    /// The model is larger than Dimmer checks in one call.
    TooLarge,
    /// The model left Raspel's solver-free fragments; Dimmer does not guess.
    SolverNeeded,
    /// The checker could not reach a verdict.
    Inconclusive,
    /// An internal error, with Raspel's message.
    Internal(String),
}

impl CoreError {
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::InvalidRequest(message.into())
    }
}
