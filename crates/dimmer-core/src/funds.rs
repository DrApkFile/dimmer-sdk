//! Questions about one private balance and the payments it holds.
//!
//! A reader asks "do you hold at least X?" (a proof of funds) or "was that
//! payment at least M?" (an "at least" payment receipt). Whatever the
//! holder answers, yes with a proof or "I can't", the reader learns which
//! side of the line the amount is on. So a question is recorded when it is
//! asked, before anyone knows the answer, and the check here never looks at
//! the answer: a refusal reveals nothing about the amounts.
//!
//! Readers who may compare notes are one group: those configured together,
//! and, automatically, readers of questions that could be linked. A funds
//! proof publishes its backing notes' spend markers, and a "yes" could use
//! any note the holder held when asked, so a question carries every note
//! held then (`held`), not only the notes a yes used: linking by the notes
//! actually used would make other readers' verdicts depend on the answer.
//! Receipts name their payment, so readers of the same payment are linked.
//!
//! A payment the holder still holds (its note was held at a funds question
//! of the group) is part of the balance: balance = rest + held payments.
//! "At least" on a payment and on the balance together can pin the payment
//! (a receipt of at least 30,000 and an "I can't" at 33,000 leave it in
//! [30,000, 33,000)), so both are checked in one Raspel model over the sum.
//!
//! Like earlier rounds, every funds question of a group is treated as a
//! question about one balance; a balance that changes between questions is
//! counted as if it stayed. Two held payments that were never held at the
//! same funds question can't be placed in that one balance honestly, so such
//! a group is refused rather than guessed.
use crate::amount::Amount;
use crate::engine::{self, Outcome};
use crate::error::CoreError;
use crate::limits;
use crate::readers::{validate_label, Groups};
use crate::threshold::{Scale, MAX_STEPS};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

/// "I hold at least `threshold`", asked of the holder by `reader`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Proof {
    pub reader: String,
    pub threshold: Amount,
    /// Spend markers of the notes a proof used (histories before questions were recorded).
    #[serde(default)]
    pub nullifiers: Vec<String>,
    /// Spend markers of every note the holder held when the question was asked.
    #[serde(default)]
    pub held: Vec<String>,
}

/// "That payment was at least `min`", asked of the holder by `reader`; or,
/// with `exact`, a receipt or balance proof that shows the amount itself.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Receipt {
    pub reader: String,
    /// The payment or note as the proof shows it (its note commitment).
    pub payment: String,
    pub min: Amount,
    /// The note's spend marker, when the holder holds that note.
    #[serde(default)]
    pub note: Option<String>,
    /// The proof shows the amount exactly (`min` is the amount). The holder
    /// chose to show it, so that amount keeps no floor, but it still counts
    /// against the balance it is part of.
    #[serde(default)]
    pub exact: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum Question {
    Funds(Proof),
    Receipt(Receipt),
}

impl Question {
    fn reader(&self) -> &str {
        match self {
            Self::Funds(p) => &p.reader,
            Self::Receipt(r) => &r.reader,
        }
    }

    /// What a reader can match against another reader's question.
    fn links(&self) -> Vec<String> {
        match self {
            Self::Funds(p) => p
                .nullifiers
                .iter()
                .chain(&p.held)
                .map(|n| format!("n:{n}"))
                .collect(),
            Self::Receipt(r) => vec![format!("p:{}", r.payment)],
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ReceiptSettings {
    /// The largest payment possible; payments lie in 0..=maxPayment.
    pub max_payment: Amount,
    /// How many payment amounts every group must still allow.
    pub floor: Amount,
    #[serde(default = "one")]
    pub unit: Amount,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Request {
    pub proposal: Question,
    /// The largest balance possible; balances lie in 0..=maxBalance.
    pub max_balance: Amount,
    /// How many balances (in `unit` steps) every group must still allow.
    pub floor: Amount,
    #[serde(default = "one")]
    pub unit: Amount,
    #[serde(default)]
    pub history: Vec<Question>,
    #[serde(default)]
    pub groups: Vec<Vec<String>>,
    /// Needed when the proposal or history has receipts.
    #[serde(default)]
    pub receipts: Option<ReceiptSettings>,
}

fn one() -> Amount {
    Amount(1)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Verdict {
    #[serde(rename_all = "camelCase")]
    Allow { group: Vec<String> },
    #[serde(rename_all = "camelCase")]
    Refuse {
        group: Vec<String>,
        /// The greatest amount at or below the one asked that keeps every floor.
        safe_threshold: Option<Amount>,
    },
}

// Configured groups (or everyone), merged with readers whose questions link.
fn group_of(request: &Request, proposal: &Question) -> Result<BTreeSet<String>, CoreError> {
    let questions: Vec<&Question> = request.history.iter().chain([proposal]).collect();
    let groups = Groups::new(&request.groups, questions.iter().map(|q| q.reader()))?;
    let mut group = groups.members(proposal.reader());
    loop {
        let keys: BTreeSet<String> = questions
            .iter()
            .filter(|q| group.contains(q.reader()))
            .flat_map(|q| q.links())
            .collect();
        let mut grew = false;
        for q in &questions {
            if !group.contains(q.reader()) && q.links().iter().any(|k| keys.contains(k)) {
                for member in groups.members(q.reader()) {
                    grew |= group.insert(member);
                }
            }
        }
        if !grew {
            return Ok(group);
        }
    }
}

/// The group's questions as one Raspel model, in steps that every asked
/// amount lands on exactly.
struct Model {
    policy: String,
    program: String,
    floor_lines: Vec<usize>,
}

enum Built {
    Model(Model),
    /// The amounts are too precise to count in steps Raspel takes.
    TooPrecise,
    /// Two payments still held were never held at the same question.
    HeldApart,
}

fn steps_of(amount: u128, step: u128) -> i64 {
    // Asked amounts are multiples of `step` (or beyond the range, where the cut
    // is constant). A shown amount need not be: it keeps its whole steps here,
    // and its part below a step is one of the carries. Clamp so the literal
    // stays inside i64.
    i64::try_from(amount / step)
        .unwrap_or(i64::MAX)
        .min(MAX_STEPS + 1)
}

fn gcd(a: u128, b: u128) -> u128 {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

fn build(request: &Request, questions: &[&Question]) -> Result<Built, CoreError> {
    let funds: Vec<&Proof> = questions
        .iter()
        .filter_map(|q| match q {
            Question::Funds(p) => Some(p),
            Question::Receipt(_) => None,
        })
        .collect();
    let receipts: Vec<&Receipt> = questions
        .iter()
        .filter_map(|q| match q {
            Question::Receipt(r) => Some(r),
            Question::Funds(_) => None,
        })
        .collect();
    let settings = match (&request.receipts, receipts.is_empty()) {
        (Some(s), _) => Some(s),
        (None, true) => None,
        (None, false) => return Err(CoreError::invalid("receipt settings were not given")),
    };
    // Each payment once, with the note that holds it: one question that names
    // it is enough, so a later receipt that leaves it out (the note was spent
    // by then) still counts against the balances that held it.
    let mut payments: BTreeMap<&str, Option<&str>> = BTreeMap::new();
    for r in &receipts {
        let note = r.note.as_deref();
        let entry = payments.entry(&r.payment).or_insert(None);
        match (*entry, note) {
            (Some(a), Some(b)) if a != b => {
                return Err(CoreError::invalid(format!(
                    "payment {} is given with two different notes",
                    r.payment
                )))
            }
            (None, Some(b)) => *entry = Some(b),
            _ => {}
        }
    }
    let held_sets: Vec<BTreeSet<&str>> = funds
        .iter()
        .map(|p| {
            p.held
                .iter()
                .chain(&p.nullifiers)
                .map(String::as_str)
                .collect()
        })
        .collect();
    let held: Vec<&str> = payments
        .iter()
        .filter(|(_, note)| note.is_some_and(|n| held_sets.iter().any(|s| s.contains(n))))
        .map(|(&p, _)| p)
        .collect();
    // A shown amount is known to the group exactly: a constant, not an unknown.
    let mut shown: BTreeMap<&str, u128> = BTreeMap::new();
    for r in receipts.iter().filter(|r| r.exact) {
        if shown
            .insert(&r.payment, r.min.0)
            .is_some_and(|a| a != r.min.0)
        {
            return Err(CoreError::invalid(format!(
                "payment {} is shown with two amounts",
                r.payment
            )));
        }
    }
    if held.len() > 1
        && !held_sets.iter().any(|s| {
            held.iter()
                .all(|p| s.contains(payments[p].unwrap_or_default()))
        })
    {
        return Ok(Built::HeldApart);
    }

    // One step for every amount: they are added together.
    // Shown amounts are constants: they need not land on a step (their part
    // below a step is one more carry), so ordinary amounts never make the
    // step too fine, and a refusal never depends on their low digits.
    let mut amounts: Vec<u128> = funds.iter().map(|p| p.threshold.0).collect();
    amounts.extend(receipts.iter().filter(|r| !r.exact).map(|r| r.min.0));
    let unit = [Some(request.unit.0), settings.map(|s| s.unit.0)]
        .iter()
        .flatten()
        .copied()
        .fold(0u128, gcd);
    let max_payment = settings.map_or(request.max_balance, |s| s.max_payment);
    let biggest = Amount(request.max_balance.0.max(max_payment.0));
    let smallest_floor = Amount(match settings {
        Some(s) => request.floor.0.min(s.floor.0),
        None => request.floor.0,
    });
    let Some(scale) = Scale::aligned(
        &Amount(unit),
        &biggest,
        &smallest_floor,
        amounts.iter().copied(),
    )?
    else {
        return Ok(Built::TooPrecise);
    };
    let step = scale.unit;
    // An amount is any integer inside its step, and a balance made of parts
    // can carry up to one step per part: allow for both.
    let unknown_held = held.iter().filter(|p| !shown.contains_key(*p)).count();
    // Parts of the balance whose amount below a step is unknown or nonzero.
    let shown_rem = held
        .iter()
        .filter(|p| shown.get(*p).is_some_and(|a| a % step != 0))
        .count();
    // Carries from adding the parts below a step: at most one per part after the first.
    let carries = unknown_held + shown_rem;
    let slack = if step > 1 { 2 + carries as u64 } else { 0 };
    let floor_steps = |floor: &Amount, max: &Amount| -> Result<Option<u64>, CoreError> {
        let f = u64::try_from(floor.0.div_ceil(step))
            .ok()
            .map(|f| f + slack)
            .filter(|&f| (1..=u64::from(u32::MAX)).contains(&f));
        match f {
            Some(f) if f <= (max.0 / step) as u64 + 1 => Ok(Some(f)),
            Some(_) => Err(CoreError::invalid("floor is larger than the whole range")),
            None if step < unit => Ok(None),
            None => Err(CoreError::invalid("floor must be 1 to 4294967295 units")),
        }
    };
    let max_b = steps_of(request.max_balance.0, step);
    let max_p = steps_of(max_payment.0, step);

    let mut policy = String::new();
    let mut program = String::new();
    let mut line = 0usize;
    let mut push = |text: &mut String, s: String| {
        line += 1;
        text.push_str(&s);
        text.push('\n');
        line
    };
    let index: BTreeMap<&str, usize> = payments
        .keys()
        .filter(|p| !shown.contains_key(*p))
        .enumerate()
        .map(|(i, &p)| (p, i + 1))
        .collect();
    let carry = carries > 0 && step > 1;
    let mut inputs = vec!["v0".to_string()];
    inputs.extend(index.values().map(|i| format!("v{i}")));
    if carry {
        inputs.push("c".into());
    }
    for name in &inputs {
        push(&mut policy, format!("input {name}: Int;"));
        writeln!(program, "input {name}: Int;").unwrap();
    }
    push(&mut policy, format!("assume v0 >= 0 && v0 <= {max_b};"));
    for i in index.values() {
        push(&mut policy, format!("assume v{i} >= 0 && v{i} <= {max_p};"));
    }
    if carry {
        push(&mut policy, format!("assume c >= 0 && c <= {carries};"));
    }
    let mut balance = "v0".to_string();
    for p in &held {
        match shown.get(p) {
            Some(&a) => write!(balance, " + {}", steps_of(a, step)).unwrap(),
            None => write!(balance, " + v{}", index[p]).unwrap(),
        }
    }
    if carry {
        balance.push_str(" + c");
    }
    if !held.is_empty() {
        push(&mut policy, format!("assume {balance} <= {max_b};"));
    }
    push(&mut policy, "observer reader budget unlimited;".into());
    for name in &inputs {
        push(&mut policy, format!("allow reader {name};"));
    }
    let mut floor_lines = Vec::new();
    if !funds.is_empty() {
        let Some(f) = floor_steps(&request.floor, &request.max_balance)? else {
            return Ok(Built::TooPrecise);
        };
        floor_lines.push(push(
            &mut policy,
            format!("retain reader {f} values of {balance};"),
        ));
    }
    if let Some(s) = settings {
        let Some(f) = floor_steps(&s.floor, &max_payment)? else {
            return Ok(Built::TooPrecise);
        };
        for i in index.values() {
            floor_lines.push(push(
                &mut policy,
                format!("retain reader {f} values of v{i};"),
            ));
        }
    }
    for p in &funds {
        writeln!(
            program,
            "reveal {balance} >= {} to reader;",
            steps_of(p.threshold.0, step)
        )
        .unwrap();
    }
    // Questions about a shown amount have a known answer and add nothing.
    for r in receipts
        .iter()
        .filter(|r| !shown.contains_key(r.payment.as_str()))
    {
        writeln!(
            program,
            "reveal v{} >= {} to reader;",
            index[r.payment.as_str()],
            steps_of(r.min.0, step)
        )
        .unwrap();
    }
    Ok(Built::Model(Model {
        policy,
        program,
        floor_lines,
    }))
}

/// The questions split into parts that share no unknown amount. A payment
/// that no balance question held is its own unknown: its questions involve only
/// it and its own floor. Everything else (balance questions and receipts of
/// held payments) is one part. The parts are independent, so every floor holds
/// in the whole model exactly when it holds in each part, and checking them one
/// by one gives the same verdict. Without this, each such payment doubled the
/// work, and a reader who asked about a few dozen unrelated payments made every
/// later check fail.
fn parts<'a>(questions: &[&'a Question]) -> Vec<Vec<&'a Question>> {
    let mut notes: BTreeMap<&str, &str> = BTreeMap::new();
    for q in questions {
        if let Question::Receipt(r) = q {
            if let Some(n) = r.note.as_deref() {
                notes.entry(&r.payment).or_insert(n);
            }
        }
    }
    let held_notes: BTreeSet<&str> = questions
        .iter()
        .filter_map(|q| match q {
            Question::Funds(p) => Some(p),
            Question::Receipt(_) => None,
        })
        .flat_map(|p| p.held.iter().chain(&p.nullifiers).map(String::as_str))
        .collect();
    let is_held = |payment: &str| notes.get(payment).is_some_and(|n| held_notes.contains(n));
    let mut balance: Vec<&Question> = Vec::new();
    let mut apart: BTreeMap<&str, Vec<&Question>> = BTreeMap::new();
    for &q in questions {
        match q {
            Question::Receipt(r) if !is_held(&r.payment) => {
                apart.entry(&r.payment).or_default().push(q);
            }
            _ => balance.push(q),
        }
    }
    let mut out: Vec<Vec<&Question>> = Vec::new();
    if !balance.is_empty() {
        out.push(balance);
    }
    out.extend(apart.into_values());
    out
}

fn kept(request: &Request, questions: &[&Question]) -> Result<bool, CoreError> {
    for part in parts(questions) {
        if !kept_together(request, &part)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Every question in one model.
fn kept_together(request: &Request, questions: &[&Question]) -> Result<bool, CoreError> {
    match build(request, questions)? {
        Built::TooPrecise | Built::HeldApart => Ok(false),
        // Every answer is already known (only shown amounts): nothing new.
        Built::Model(m) if !m.program.contains("reveal ") => Ok(true),
        Built::Model(m) => {
            Ok(engine::check_source(&m.policy, &m.program, &m.floor_lines)? == Outcome::Kept)
        }
    }
}

fn validate(q: &Question) -> Result<(), CoreError> {
    validate_label("reader", q.reader())?;
    match q {
        Question::Funds(p) => {
            if p.nullifiers.len() + p.held.len() > limits::MAX_NOTES {
                return Err(CoreError::TooLarge);
            }
            for n in p.nullifiers.iter().chain(&p.held) {
                validate_label("note", n)?;
            }
        }
        Question::Receipt(r) => {
            validate_label("payment", &r.payment)?;
            if let Some(n) = &r.note {
                validate_label("note", n)?;
            }
        }
    }
    Ok(())
}

/// The proposal and the earlier questions of the group it falls in.
fn with_group<'a>(
    request: &'a Request,
    proposal: &'a Question,
) -> Result<(BTreeSet<String>, Vec<&'a Question>), CoreError> {
    let group = group_of(request, proposal)?;
    let mut qs: Vec<&Question> = request
        .history
        .iter()
        .filter(|q| group.contains(q.reader()))
        .collect();
    qs.push(proposal);
    Ok((group, qs))
}

pub fn check(request: &Request) -> Result<Verdict, CoreError> {
    if request.history.len() + 1 > limits::MAX_RELEASES {
        return Err(CoreError::TooLarge);
    }
    for q in request.history.iter().chain([&request.proposal]) {
        validate(q)?;
    }
    // Settings are checked even before anything is asked.
    Scale::new(&request.unit, &request.max_balance, &request.floor)?;
    if let Some(s) = &request.receipts {
        Scale::new(&s.unit, &s.max_payment, &s.floor)?;
    }
    let (group, questions) = with_group(request, &request.proposal)?;
    let members: Vec<String> = group.into_iter().collect();
    if kept(request, &questions)? {
        return Ok(Verdict::Allow { group: members });
    }
    let exact = matches!(&request.proposal, Question::Receipt(r) if r.exact);
    Ok(Verdict::Refuse {
        group: members,
        safe_threshold: if exact { None } else { safe_amount(request)? },
    })
}

/// The greatest amount at or below the one asked that keeps every floor,
/// confirmed by the same check. Repeating an earlier amount is always tried.
fn safe_amount(request: &Request) -> Result<Option<Amount>, CoreError> {
    let (group, _) = with_group(request, &request.proposal)?;
    let earlier = request
        .history
        .iter()
        .filter(|q| group.contains(q.reader()));
    let (wanted, unit, floor, same): (u128, u128, u128, Vec<u128>) = match &request.proposal {
        Question::Funds(p) => (
            p.threshold.0,
            request.unit.0,
            request.floor.0,
            earlier
                .filter_map(|q| match q {
                    Question::Funds(e) => Some(e.threshold.0),
                    Question::Receipt(_) => None,
                })
                .collect(),
        ),
        Question::Receipt(r) => {
            let s = request
                .receipts
                .as_ref()
                .ok_or_else(|| CoreError::invalid("receipt settings were not given"))?;
            (
                r.min.0,
                s.unit.0,
                s.floor.0,
                earlier
                    .filter_map(|q| match q {
                        Question::Receipt(e) if e.payment == r.payment => Some(e.min.0),
                        _ => None,
                    })
                    .collect(),
            )
        }
    };
    let lo = same
        .iter()
        .copied()
        .filter(|&c| c <= wanted)
        .max()
        .unwrap_or(0);
    let hi = same.iter().copied().filter(|&c| c > wanted).min();
    // Whole units only, so an offer never needs more precision than settings.
    let down = |a: u128| a - a % unit;
    let mut best = wanted;
    if let Some(h) = hi {
        // The floor plus a margin for rounding to steps.
        best = best.min(h.saturating_sub(floor.saturating_add(4 * unit)));
    }
    // The nearest first, then further down in steps of the floor: the gap that
    // breaks may be on either side, or in another amount (a held payment).
    let mut candidates: Vec<u128> = vec![down(best)];
    for k in 1..=8u128 {
        candidates.push(down(wanted.saturating_sub(k.saturating_mul(floor))));
    }
    candidates.retain(|&c| c > lo && c <= wanted);
    candidates.dedup();
    if lo > 0 {
        candidates.push(lo);
    }
    for c in candidates {
        let trial = match &request.proposal {
            Question::Funds(p) => Question::Funds(Proof {
                threshold: Amount(c),
                ..p.clone()
            }),
            Question::Receipt(r) => Question::Receipt(Receipt {
                min: Amount(c),
                ..r.clone()
            }),
        };
        let (_, qs) = with_group(request, &trial)?;
        if kept(request, &qs)? {
            return Ok(Some(Amount(c)));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests;
