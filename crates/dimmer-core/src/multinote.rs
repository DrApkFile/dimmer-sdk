//! Payments from several notes that don't give away the notes.
//!
//! A Gloam payment spends one note, so a payment larger than any note goes
//! as several payments to the same payee. Gloam's planner (`planMultiNote-
//! Payment`, SDK 0.16) pays every note whole except the last. The payee then
//! sees the exact size of each whole note, and a note that was never split
//! equals a public deposit, which points at the wallet that deposited it.
//!
//! Dimmer's plan uses the largest notes, like Gloam, but never pays a note
//! whole: every note keeps some change. Parts are even shares of the amount
//! when every share fits under its note; otherwise each note keeps a random
//! share of the total change, so a part is a note minus an amount the payee
//! never sees. The payee learns the amount, the number of parts and that
//! each note was larger than its part, and no note's size. Raspel checks
//! both plans.
use crate::amount::{mul_div, Amount};
use crate::engine::{self, Domain, Linear, Model, Observation};
use crate::error::CoreError;
use crate::limits;
use crate::readers::validate_label;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Note {
    pub id: String,
    pub amount: Amount,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Request {
    pub payee: String,
    pub amount: Amount,
    /// The payer's notes of the payment's asset.
    pub notes: Vec<Note>,
    #[serde(default)]
    pub max_parts: Option<usize>,
    /// The least share of each note, in basis points, that stays with the
    /// payer as change (default 500, 5%; 1 to 5000). The payee can't then
    /// read a note's size off a part by guessing "the part is about the note".
    #[serde(default)]
    pub keep_share_bps: Option<u32>,
    /// 32 random bytes (64 hex digits) from a cryptographic source, used
    /// only to split the change when even shares do not fit.
    pub entropy: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    pub note_id: String,
    pub note_amount: Amount,
    pub amount: Amount,
    pub change: Amount,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum GloamPlan {
    /// One note covers it; the payee sees only the amount.
    #[serde(rename_all = "camelCase")]
    Single { parts: Vec<Part> },
    /// Several notes, all but the last paid whole; `exposes` lists the
    /// notes whose exact size the payee learns.
    #[serde(rename_all = "camelCase")]
    Multi {
        parts: Vec<Part>,
        exposes: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    Short { short: Amount },
    #[serde(rename_all = "camelCase")]
    TooMany { needed: usize, max_parts: usize },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Verdict {
    /// Pay with these parts. The payee learns the amount and the part count.
    #[serde(rename_all = "camelCase")]
    Plan { parts: Vec<Part>, gloam: GloamPlan },
    /// The notes together hold less than the amount.
    #[serde(rename_all = "camelCase")]
    Short { short: Amount, gloam: GloamPlan },
    /// No plan within `max_parts` leaves change on every note. Gloam's plan
    /// is shown with what it exposes, for an explicit choice.
    #[serde(rename_all = "camelCase")]
    NoSafePlan { gloam: GloamPlan },
}

pub(crate) struct Usable<'a> {
    pub(crate) id: &'a str,
    pub(crate) value: u128,
}

fn usable(request: &Request) -> Result<Vec<Usable<'_>>, CoreError> {
    if request.notes.len() > limits::MAX_NOTES {
        return Err(CoreError::TooLarge);
    }
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for note in &request.notes {
        validate_label("note id", &note.id)?;
        if !seen.insert(note.id.as_str()) {
            return Err(CoreError::invalid(format!(
                "note {} is listed twice",
                note.id
            )));
        }
        if note.amount.0 > 0 {
            out.push(Usable {
                id: &note.id,
                value: note.amount.0,
            });
        }
    }
    // Largest first; the same notes always in the same order (Gloam's rule).
    out.sort_by(|a, b| b.value.cmp(&a.value).then(a.id.cmp(b.id)));
    Ok(out)
}

fn part(note: &Usable<'_>, amount: u128) -> Part {
    Part {
        note_id: note.id.to_owned(),
        note_amount: Amount(note.value),
        amount: Amount(amount),
        change: Amount(note.value - amount),
    }
}

/// Gloam's planner, step for step (conformance-tested against the SDK).
pub(crate) fn gloam_plan(
    notes: &[Usable<'_>],
    amount: u128,
    max_parts: usize,
) -> (GloamPlan, Vec<Part>) {
    let available: u128 = notes.iter().map(|n| n.value).sum();
    if available < amount {
        return (
            GloamPlan::Short {
                short: Amount(amount - available),
            },
            vec![],
        );
    }
    if let Some(covering) = notes.iter().rev().find(|n| n.value >= amount) {
        let parts = vec![part(covering, amount)];
        return (
            GloamPlan::Single {
                parts: parts.clone(),
            },
            parts,
        );
    }
    let mut parts = Vec::new();
    let mut left = amount;
    for n in notes {
        if left == 0 {
            break;
        }
        let pay = n.value.min(left);
        parts.push(part(n, pay));
        left -= pay;
    }
    if parts.len() > max_parts {
        return (
            GloamPlan::TooMany {
                needed: parts.len(),
                max_parts,
            },
            vec![],
        );
    }
    (
        GloamPlan::Multi {
            parts: parts.clone(),
            exposes: vec![],
        },
        parts,
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shape {
    /// Gloam's: every note whole except the last.
    WholeExceptLast,
    /// Shares that depend only on the amount and the part count.
    Even,
    /// Each part is its note minus a random, unseen change.
    RandomChange,
}

/// The default least share of each note kept as change: 5%. Enough that no
/// part comes within 5% of its note (so none matches a public deposit amount
/// to within 1%), while most payments still go through; see the benchmark
/// sweep in evidence/bench.
pub const DEFAULT_KEEP_SHARE_BPS: u32 = 500;

/// The most of `note` a part may take, keeping at least `bps` of it (and at
/// least one unit) as change.
fn most_from(note: u128, bps: u32) -> u128 {
    // Exact even for the largest notes; bps <= 10_000 keeps the result <= note.
    let keep = mul_div(note, u128::from(bps), 10_000, true)
        .unwrap_or(note)
        .max(1);
    note.saturating_sub(keep)
}

/// The smallest note that pays the amount and still keeps its share, else
/// the fewest of the largest notes that do together: even shares if they
/// fit, otherwise a random split of what the notes can give beyond the
/// amount, so every note keeps at least `keep_bps` of itself, and more by a
/// random amount.
pub(crate) fn dimmer_plan(
    notes: &[Usable<'_>],
    amount: u128,
    max_parts: usize,
    keep_bps: u32,
    rng: &mut Rng,
) -> Option<(Vec<Part>, Shape)> {
    if let Some(n) = notes
        .iter()
        .rev()
        .find(|n| most_from(n.value, keep_bps) >= amount)
    {
        return Some((vec![part(n, amount)], Shape::Even));
    }
    for k in 2..=max_parts.min(notes.len()) {
        let chosen = &notes[..k];
        let caps: Vec<u128> = chosen
            .iter()
            .map(|n| most_from(n.value, keep_bps))
            .collect();
        if caps.contains(&0) {
            continue;
        }
        let room: u128 = caps.iter().sum();
        if room < amount {
            continue;
        }
        let count = k as u128;
        let base = amount / count;
        let extra = (amount % count) as usize;
        let shares: Vec<u128> = (0..k).map(|i| base + u128::from(i < extra)).collect();
        if base > 0 && caps.iter().zip(&shares).all(|(&c, &s)| s <= c) {
            return Some((
                chosen.iter().zip(shares).map(|(n, s)| part(n, s)).collect(),
                Shape::Even,
            ));
        }
        // Random change only hides a note's size if there is room to vary it:
        // with too little spare, each part is close to note minus its keep
        // share, and the share is public, so the payee could work the note
        // out. Ask for at least another keep share's worth across these
        // notes, else draw on one more note.
        let keeps: u128 = chosen.iter().zip(&caps).map(|(n, &c)| n.value - c).sum();
        if room - amount < keeps {
            continue;
        }
        let spare = rng.spread(room - amount, &caps);
        let parts = chosen
            .iter()
            .zip(caps.iter().zip(spare))
            .map(|(n, (&c, e))| part(n, c - e))
            .collect();
        return Some((parts, Shape::RandomChange));
    }
    None
}

/// xoshiro256** seeded from caller entropy. Its outputs only decide how
/// change is split; the payee never sees them.
pub(crate) struct Rng([u64; 4]);

impl Rng {
    pub(crate) fn from_hex(hex: &str) -> Result<Self, CoreError> {
        let bad =
            || CoreError::invalid("entropy must be 64 hex digits from a cryptographic source");
        if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(bad());
        }
        let mut words = [0u64; 4];
        for (i, w) in words.iter_mut().enumerate() {
            *w = u64::from_str_radix(&hex[i * 16..i * 16 + 16], 16).map_err(|_| bad())?;
        }
        if words.iter().all(|&w| w == 0) {
            return Err(bad());
        }
        Ok(Self(words))
    }

    fn next(&mut self) -> u64 {
        let s = &mut self.0;
        let result = s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = s[1] << 17;
        s[2] ^= s[0];
        s[3] ^= s[1];
        s[1] ^= s[2];
        s[0] ^= s[3];
        s[2] ^= t;
        s[3] = s[3].rotate_left(45);
        result
    }

    // Uniform in 0..n by rejection, for n >= 1.
    fn below(&mut self, n: u128) -> u128 {
        let zone = u128::MAX - (u128::MAX % n);
        loop {
            let x = (u128::from(self.next()) << 64) | u128::from(self.next());
            if x < zone {
                return x % n;
            }
        }
    }

    // `total` split into one amount per note, each below that note's cap
    // (so every part stays positive): a random weak composition by
    // rejection, else a split in proportion to the caps, which always fits
    // because `total` is below their sum.
    fn spread(&mut self, total: u128, caps: &[u128]) -> Vec<u128> {
        let k = caps.len();
        if total == 0 {
            return vec![0; k];
        }
        for _ in 0..256 {
            let mut cuts: Vec<u128> = (0..k - 1).map(|_| self.below(total + 1)).collect();
            cuts.sort_unstable();
            let mut out = Vec::with_capacity(k);
            let mut previous = 0;
            for &c in cuts.iter().chain([&total]) {
                out.push(c - previous);
                previous = c;
            }
            if out.iter().zip(caps).all(|(&e, &cap)| e < cap) {
                return out;
            }
        }
        let sum: u128 = caps.iter().sum();
        // total < sum, so each share is below its cap; mul_div never overflows here.
        let mut out: Vec<u128> = caps
            .iter()
            .map(|&c| mul_div(total, c, sum, false).unwrap_or(0))
            .collect();
        let mut left = total - out.iter().sum::<u128>();
        for (e, &cap) in out.iter_mut().zip(caps) {
            while left > 0 && *e + 1 < cap {
                *e += 1;
                left -= 1;
            }
        }
        out
    }
}

// The payee knows the amount (input 0). Notes are inputs 1..=m. An even
// share is a chosen value (a fresh input); a random-change part is its note
// minus a fresh unknown; a whole part is the note itself.
fn model(parts: &[Part], shape: Shape) -> (Model, Vec<String>) {
    let whole_except_last = shape == Shape::WholeExceptLast;
    let notes: Vec<String> = parts.iter().map(|p| p.note_id.clone()).collect();
    let m = notes.len();
    let mut observed = Vec::new();
    let mut inputs = 1 + m;
    for (i, _) in parts.iter().enumerate() {
        let note = 1 + i;
        if whole_except_last && i + 1 < parts.len() {
            observed.push(Observation::Value(Linear::input(note)));
        } else if whole_except_last {
            let wholes = Linear::sum(1..=i);
            observed.push(Observation::Value(Linear::input(0).minus(&wholes)));
        } else if shape == Shape::RandomChange {
            observed.push(Observation::Value(
                Linear::input(note).minus(&Linear::input(inputs)),
            ));
            inputs += 1;
        } else {
            observed.push(Observation::Value(Linear::input(inputs)));
            inputs += 1;
        }
    }
    let model = Model {
        inputs,
        domain: Domain::Unbounded,
        permitted: observed.clone(),
        known: vec![Linear::input(0)],
        observed,
        floors: (1..=m).map(|n| (n, 2)).collect(),
    };
    (model, notes)
}

fn exposed_notes(parts: &[Part], shape: Shape) -> Result<Vec<String>, CoreError> {
    let (model, notes) = model(parts, shape);
    let broken = engine::broken_floors(&model)?;
    let mut out: Vec<String> = broken
        .into_iter()
        .map(|f| notes[model.floors[f].0 - 1].clone())
        .collect();
    out.sort();
    Ok(out)
}

pub fn check(request: &Request) -> Result<Verdict, CoreError> {
    validate_label("payee", &request.payee)?;
    let amount = request.amount.0;
    if amount == 0 {
        return Err(CoreError::invalid("the amount to pay must be above zero"));
    }
    let max_parts = request
        .max_parts
        .unwrap_or(limits::MULTI_NOTE_MAX_PARTS)
        .clamp(1, limits::MULTI_NOTE_MAX_PARTS);
    let notes = usable(request)?;
    let (mut gloam, gloam_parts) = gloam_plan(&notes, amount, max_parts);
    if let GloamPlan::Multi { exposes, .. } = &mut gloam {
        *exposes = exposed_notes(&gloam_parts, Shape::WholeExceptLast)?;
    }
    if let GloamPlan::Short { short } = &gloam {
        return Ok(Verdict::Short {
            short: *short,
            gloam: gloam.clone(),
        });
    }
    let keep = request.keep_share_bps.unwrap_or(DEFAULT_KEEP_SHARE_BPS);
    if !(1..=5000).contains(&keep) {
        return Err(CoreError::invalid("keepShareBps must be 1 to 5000"));
    }
    let mut rng = Rng::from_hex(&request.entropy)?;
    match dimmer_plan(&notes, amount, max_parts, keep, &mut rng) {
        Some((parts, shape)) => {
            if !exposed_notes(&parts, shape)?.is_empty() {
                return Err(CoreError::Internal(
                    "an even-share plan exposed a note".into(),
                ));
            }
            check_plan(&parts, amount, keep)?;
            Ok(Verdict::Plan { parts, gloam })
        }
        None => Ok(Verdict::NoSafePlan { gloam }),
    }
}

/// Every plan is checked before it leaves: the parts pay exactly `amount`,
/// each takes something, and each note keeps at least its share as change.
/// A slip in the planner's arithmetic becomes a refusal, never a bad payment.
fn check_plan(parts: &[Part], amount: u128, keep_bps: u32) -> Result<(), CoreError> {
    let mut paid: u128 = 0;
    for p in parts {
        let keep = mul_div(p.note_amount.0, u128::from(keep_bps), 10_000, true)
            .ok_or_else(|| CoreError::Internal("keep share overflow".into()))?
            .max(1);
        let ok = p.amount.0 > 0
            && p.amount.0.checked_add(p.change.0) == Some(p.note_amount.0)
            && p.change.0 >= keep;
        if !ok {
            return Err(CoreError::Internal(format!(
                "planned part on {} is unsound",
                p.note_id
            )));
        }
        paid = paid
            .checked_add(p.amount.0)
            .ok_or_else(|| CoreError::Internal("plan total overflow".into()))?;
    }
    if paid != amount {
        return Err(CoreError::Internal(
            "planned parts do not add up to the amount".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // A payee knows the keep share. With no spare, each random-change part
    // is exactly note minus its share and gives the note away; such a plan
    // must not be offered.
    #[test]
    fn random_change_needs_room_to_vary_so_no_part_gives_its_note_away() {
        let notes = [("a", 1_000_003), ("b", 73_420)];
        let caps: u128 = notes
            .iter()
            .map(|&(_, v)| most_from(v, DEFAULT_KEEP_SHARE_BPS))
            .sum();
        for amount in [caps, caps - 1, caps - 100] {
            match check(&request(amount, &notes)).unwrap() {
                Verdict::Plan { parts, .. } => {
                    // Even shares depend only on the amount; otherwise the
                    // change left across the notes is at least two shares.
                    let even = parts.iter().map(|p| p.amount.0).max().unwrap()
                        - parts.iter().map(|p| p.amount.0).min().unwrap()
                        <= 1;
                    let keeps: u128 = parts
                        .iter()
                        .map(|p| mul_div(p.note_amount.0, 2000, 10_000, true).unwrap())
                        .sum();
                    let change: u128 = parts.iter().map(|p| p.change.0).sum();
                    assert!(even || change >= 2 * keeps, "{parts:?}");
                }
                Verdict::NoSafePlan { .. } => {}
                other => panic!("{other:?}"),
            }
        }
        // With enough spare a random-change plan is still offered.
        let roomy = check(&request(820_000, &[("a", 1_000_003), ("b", 400_000)])).unwrap();
        assert!(matches!(roomy, Verdict::Plan { .. }));
    }

    #[test]
    fn the_largest_amounts_plan_without_overflow() {
        use crate::amount::MAX_AMOUNT;
        let ids: Vec<String> = (0..limits::MAX_NOTES).map(|i| format!("n{i}")).collect();
        let notes: Vec<(&str, u128)> = ids.iter().map(|id| (id.as_str(), MAX_AMOUNT)).collect();
        // Every note at the cap: the sum still fits, and one note pays.
        let v = check(&request(MAX_AMOUNT / 2, &notes)).unwrap();
        assert!(matches!(v, Verdict::Plan { ref parts, .. } if parts.len() == 1));
        // Too much for any one note: several, each keeping its share.
        let v = check(&request(MAX_AMOUNT * 3, &notes)).unwrap();
        match v {
            Verdict::Plan { parts, .. } => {
                assert_eq!(
                    parts.iter().map(|p| p.amount.0).sum::<u128>(),
                    MAX_AMOUNT * 3
                );
                assert!(parts.iter().all(|p| p.change.0 * 20 >= p.note_amount.0));
            }
            other => panic!("{other:?}"),
        }
        // Short by a huge amount: reported, not overflowed.
        let few = &notes[..2];
        assert!(matches!(
            check(&request(MAX_AMOUNT, &[(few[0].0, 1), (few[1].0, 2)])).unwrap(),
            Verdict::Short { short: Amount(s), .. } if s == MAX_AMOUNT - 3
        ));
    }

    #[test]
    fn uneven_large_notes_with_random_change_always_keep_their_share() {
        use crate::amount::MAX_AMOUNT;
        for seed in 1..200u64 {
            let a = MAX_AMOUNT - u128::from(seed) * 7_919;
            let b = MAX_AMOUNT / 3 + u128::from(seed);
            let c = MAX_AMOUNT / 7 + u128::from(seed) * 13;
            let mut r = request(a / 2 + b / 2 + c / 3, &[("a", a), ("b", b), ("c", c)]);
            r.entropy = format!("{seed:064x}");
            match check(&r).unwrap() {
                Verdict::Plan { parts, .. } => {
                    assert_eq!(parts.iter().map(|p| p.amount.0).sum::<u128>(), r.amount.0)
                }
                Verdict::NoSafePlan { .. } => {}
                other => panic!("{other:?}"),
            }
        }
    }

    fn request(amount: u128, notes: &[(&str, u128)]) -> Request {
        Request {
            payee: "shop".into(),
            amount: Amount(amount),
            notes: notes
                .iter()
                .map(|(id, a)| Note {
                    id: (*id).into(),
                    amount: Amount(*a),
                })
                .collect(),
            max_parts: None,
            // The tests below are worked out for a fifth kept; the default has its own test.
            keep_share_bps: Some(2000),
            entropy: "9f".repeat(32),
        }
    }

    #[test]
    fn by_default_every_note_keeps_at_least_a_twentieth() {
        let mut r = request(1500, &[("a", 700), ("b", 600), ("c", 400)]);
        r.keep_share_bps = None;
        let Verdict::Plan { parts, .. } = check(&r).unwrap() else {
            panic!("expected a plan");
        };
        assert_eq!(amounts(&parts).iter().sum::<u128>(), 1500);
        assert!(parts.iter().all(|p| p.change.0 * 20 >= p.note_amount.0));
    }

    fn amounts(parts: &[Part]) -> Vec<u128> {
        parts.iter().map(|p| p.amount.0).collect()
    }

    #[test]
    fn gloams_plan_exposes_every_whole_note_and_dimmers_exposes_none() {
        let r = request(1000, &[("a", 700), ("b", 600), ("c", 400)]);
        let Verdict::Plan { parts, gloam } = check(&r).unwrap() else {
            panic!("expected a plan");
        };
        assert_eq!(
            gloam,
            GloamPlan::Multi {
                parts: vec![part_of("a", 700, 700), part_of("b", 600, 300)],
                exposes: vec!["a".into()],
            }
        );
        // Even shares of 334 don't fit under the 400 note's 320 cap, so the rest is split at random.
        assert_eq!(amounts(&parts).iter().sum::<u128>(), 1000);
        assert!(parts
            .iter()
            .all(|p| p.amount.0 > 0 && p.change.0 * 5 >= p.note_amount.0));
    }

    fn part_of(id: &str, note: u128, pay: u128) -> Part {
        Part {
            note_id: id.into(),
            note_amount: Amount(note),
            amount: Amount(pay),
            change: Amount(note - pay),
        }
    }

    #[test]
    fn a_single_note_that_covers_the_amount_is_used_like_gloam() {
        let r = request(300, &[("a", 900), ("b", 400)]);
        let Verdict::Plan { parts, gloam } = check(&r).unwrap() else {
            panic!("expected a plan");
        };
        assert_eq!(parts, vec![part_of("b", 400, 300)]);
        assert!(matches!(gloam, GloamPlan::Single { .. }));
    }

    #[test]
    fn uneven_notes_take_more_parts_until_every_share_fits() {
        let r = request(750, &[("a", 900), ("b", 200), ("c", 190)]);
        // Two notes can give 720 + 160 while keeping 20% each, but that leaves
        // too little room to vary the change; three notes leave enough.
        let Verdict::Plan { parts, .. } = check(&r).unwrap() else {
            panic!("expected a plan");
        };
        assert_eq!(parts.len(), 3);
        assert_eq!(amounts(&parts).iter().sum::<u128>(), 750);
        assert!(parts.iter().all(|p| p.change.0 * 5 >= p.note_amount.0));
    }

    #[test]
    fn short_and_no_safe_plan_are_reported() {
        assert!(matches!(
            check(&request(2000, &[("a", 700), ("b", 600)])).unwrap(),
            Verdict::Short { .. }
        ));
        // Enough in total, but not while every note keeps a fifth of itself.
        let Verdict::NoSafePlan { gloam } =
            check(&request(1300, &[("a", 700), ("b", 600)])).unwrap()
        else {
            panic!("expected no safe plan");
        };
        assert!(
            matches!(gloam, GloamPlan::Multi { ref exposes, .. } if exposes == &vec!["a".to_string()])
        );
    }
}

#[cfg(test)]
mod plan_tests {
    use super::*;

    #[test]
    fn even_shares_are_used_when_they_fit() {
        let notes = [
            Usable {
                id: "a",
                value: 900,
            },
            Usable {
                id: "b",
                value: 800,
            },
        ];
        let mut rng = Rng::from_hex(&"01".repeat(32)).unwrap();
        let (parts, shape) = dimmer_plan(&notes, 1200, 5, 2000, &mut rng).unwrap();
        assert_eq!(shape, Shape::Even);
        assert_eq!(
            parts.iter().map(|p| p.amount.0).collect::<Vec<_>>(),
            vec![600, 600]
        );
    }

    #[test]
    fn random_change_splits_stay_valid_over_many_seeds() {
        let notes = [
            Usable {
                id: "a",
                value: 700,
            },
            Usable {
                id: "b",
                value: 600,
            },
            Usable {
                id: "c",
                value: 400,
            },
        ];
        for seed in 1..500u64 {
            let mut rng = Rng::from_hex(&format!("{seed:064x}")).unwrap();
            let (parts, shape) = dimmer_plan(&notes, 1000, 5, 2000, &mut rng).unwrap();
            assert_eq!(shape, Shape::RandomChange);
            assert_eq!(parts.iter().map(|p| p.amount.0).sum::<u128>(), 1000);
            assert!(parts
                .iter()
                .all(|p| p.amount.0 > 0 && p.change.0 * 5 >= p.note_amount.0));
        }
    }

    #[test]
    fn a_larger_kept_share_needs_more_room_and_is_validated() {
        let notes = [
            Usable {
                id: "a",
                value: 1000,
            },
            Usable {
                id: "b",
                value: 1000,
            },
        ];
        let mut rng = Rng::from_hex(&"07".repeat(32)).unwrap();
        // Keeping half of each, two notes of 1000 can give 1000 between them, not 1100.
        assert!(dimmer_plan(&notes, 1000, 5, 5000, &mut rng).is_some());
        assert!(dimmer_plan(&notes, 1100, 5, 5000, &mut rng).is_none());
        let mut bad = Request {
            payee: "p".into(),
            amount: Amount(10),
            notes: vec![Note {
                id: "a".into(),
                amount: Amount(100),
            }],
            max_parts: None,
            keep_share_bps: Some(0),
            entropy: "9f".repeat(32),
        };
        assert!(check(&bad).is_err());
        bad.keep_share_bps = Some(5001);
        assert!(check(&bad).is_err());
    }

    #[test]
    fn entropy_must_be_64_hex_digits_and_not_all_zero() {
        assert!(Rng::from_hex("ab").is_err());
        assert!(Rng::from_hex(&"0".repeat(64)).is_err());
        assert!(Rng::from_hex(&"zz".repeat(32)).is_err());
    }
}
