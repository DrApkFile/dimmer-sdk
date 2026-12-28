//! "At least" questions about one private amount: whether an agent's cap
//! covers a price, whether a balance reaches a threshold.
//!
//! Each answer tells the reader's group which side of a cut the amount is
//! on. Raspel checks that, after every answer the group holds, the amount
//! still has at least `floor` possible values. Amounts are counted in
//! `unit` steps (for example one cent), so the floor fits Raspel's count.
use crate::amount::Amount;
use crate::engine::{self, Domain, Linear, Model, Observation, Outcome};
use crate::error::CoreError;

/// The most steps a range may have.
pub const MAX_STEPS: i64 = 1 << 62;

/// A private amount in `0..=max`, counted in steps of `unit`.
pub struct Scale {
    pub unit: u128,
    pub max_steps: i64,
    pub floor_steps: u64,
}

fn gcd(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

impl Scale {
    /// A scale in steps of `unit`, for tests and callers whose amounts are
    /// all whole units. Prefer [`Scale::aligned`].
    pub fn new(unit: &Amount, max: &Amount, floor: &Amount) -> Result<Self, CoreError> {
        Self::with_step(unit.0, max, floor)
    }

    /// The largest step that divides `unit` and every amount the reader is
    /// asked about, so every "at least" question lands exactly on a step.
    /// Two different amounts inside one whole unit (10,030 and 10,070 with a
    /// unit of 100) would otherwise round to the same step and leave the
    /// window between them unchecked. `Ok(None)` when that step makes the
    /// range longer than 2^62 steps: the amounts are too precise to check.
    pub fn aligned(
        unit: &Amount,
        max: &Amount,
        floor: &Amount,
        amounts: impl IntoIterator<Item = u128>,
    ) -> Result<Option<Self>, CoreError> {
        if unit.0 == 0 {
            return Err(CoreError::invalid("unit must be at least 1"));
        }
        // An amount of zero or above the largest balance gets the same
        // answer for every balance; it tells the reader nothing.
        let step = amounts
            .into_iter()
            .filter(|&a| a > 0 && a <= max.0)
            .fold(unit.0, gcd);
        // Raspel counts at most 2^32 - 1 values in a floor.
        let too_fine =
            max.0 / step > MAX_STEPS as u128 || floor.0.div_ceil(step) + 2 > u128::from(u32::MAX);
        if step < unit.0 && too_fine {
            return Ok(None);
        }
        Self::with_step(step, max, floor).map(Some)
    }

    fn with_step(unit: u128, max: &Amount, floor: &Amount) -> Result<Self, CoreError> {
        if unit == 0 {
            return Err(CoreError::invalid("unit must be at least 1"));
        }
        // At most 2^62 steps, so `max_steps + 1` and every cut plus or minus a
        // floor stays well inside i64 and inside Raspel's signed 64-bit inputs.
        let max_steps = i64::try_from(max.0 / unit)
            .ok()
            .filter(|&m| m <= MAX_STEPS)
            .ok_or_else(|| {
                CoreError::invalid("the range is more than 2^62 units; choose a larger unit")
            })?;
        if max_steps < 1 {
            return Err(CoreError::invalid(
                "the largest possible amount must be at least one unit",
            ));
        }
        // Cuts land on whole steps, but the largest balance need not, and an
        // amount is any integer inside its step; count two extra steps when
        // a step is more than one unit.
        let slack = if unit > 1 { 2 } else { 0 };
        let floor_steps = u64::try_from(floor.0.div_ceil(unit))
            .ok()
            .map(|f| f + slack)
            .filter(|&f| (1..=u64::from(u32::MAX)).contains(&f))
            .ok_or_else(|| CoreError::invalid("floor must be 1 to 4294967295 units"))?;
        if floor_steps > max_steps as u64 + 1 {
            return Err(CoreError::invalid("floor is larger than the whole range"));
        }
        Ok(Self {
            unit,
            max_steps,
            floor_steps,
        })
    }

    /// The cut, in steps, for "amount >= threshold" (rounded up to a step).
    pub fn cut(&self, threshold: &Amount) -> i64 {
        let steps = threshold.0.div_ceil(self.unit);
        i64::try_from(steps)
            .unwrap_or(i64::MAX)
            .min(self.max_steps + 1)
    }

    pub fn amount(&self, steps: i64) -> Amount {
        // steps <= max_steps + 1, so this is at most max + unit; checked anyway.
        Amount(u128::try_from(steps).unwrap_or(0).saturating_mul(self.unit))
    }
}

pub fn model(scale: &Scale, cuts: &[i64]) -> Model {
    Model {
        inputs: 1,
        domain: Domain::Bounded {
            max: scale.max_steps,
        },
        permitted: vec![Observation::Value(Linear::input(0))],
        known: vec![],
        observed: cuts
            .iter()
            .map(|&threshold| Observation::AtLeast {
                input: 0,
                threshold,
            })
            .collect(),
        floors: vec![(0, scale.floor_steps)],
    }
}

pub fn keeps_floor(scale: &Scale, cuts: &[i64]) -> Result<bool, CoreError> {
    Ok(engine::check(&model(scale, cuts))? == Outcome::Kept)
}

/// The greatest cut at or below `wanted` that keeps the floor with `cuts`,
/// confirmed by Raspel; repeating an earlier cut is always free.
pub fn greatest_safe_at_or_below(
    scale: &Scale,
    cuts: &[i64],
    wanted: i64,
) -> Result<Option<i64>, CoreError> {
    let floor = scale.floor_steps as i64;
    let lo = cuts
        .iter()
        .copied()
        .filter(|&c| c <= wanted)
        .max()
        .unwrap_or(0);
    let hi = cuts
        .iter()
        .copied()
        .filter(|&c| c > wanted)
        .min()
        .unwrap_or(scale.max_steps + 1);
    let mut candidates = Vec::new();
    let best = wanted.min(hi - floor);
    if best >= lo + floor {
        candidates.push(best);
    }
    if lo > 0 {
        candidates.push(lo);
    }
    for candidate in candidates {
        let mut trial = cuts.to_vec();
        trial.push(candidate);
        if keeps_floor(scale, &trial)? {
            return Ok(Some(candidate));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scale(max: u128, floor: u128) -> Scale {
        Scale::new(&Amount(1), &Amount(max), &Amount(floor)).unwrap()
    }

    #[test]
    fn bisection_stops_at_the_floor() {
        let s = scale(1000, 250);
        assert!(keeps_floor(&s, &[500]).unwrap());
        assert!(keeps_floor(&s, &[500, 250]).unwrap());
        assert!(!keeps_floor(&s, &[500, 250, 375]).unwrap());
    }

    #[test]
    fn the_greatest_safe_threshold_is_offered_and_confirmed() {
        let s = scale(100_000, 10_000);
        // After "at least 40,000", asking "at least 43,000" leaves only 3,000 values below.
        assert!(!keeps_floor(&s, &[40_000, 43_000]).unwrap());
        assert_eq!(
            greatest_safe_at_or_below(&s, &[40_000], 43_000).unwrap(),
            Some(40_000)
        );
        assert_eq!(
            greatest_safe_at_or_below(&s, &[40_000], 55_000).unwrap(),
            Some(55_000)
        );
        assert_eq!(
            greatest_safe_at_or_below(&s, &[], 95_000).unwrap(),
            Some(90_001)
        );
    }

    #[test]
    fn units_scale_large_amounts_into_countable_steps() {
        let s = Scale::new(
            &Amount(1_000_000),
            &Amount(1_000_000_000_000),
            &Amount(5_000_000_000),
        )
        .unwrap();
        assert_eq!(s.max_steps, 1_000_000);
        assert_eq!(s.floor_steps, 5_002);
        assert_eq!(s.cut(&Amount(40_000_500_000)), 40_001);
        assert!(Scale::new(&Amount(1), &Amount(10), &Amount(0)).is_err());
    }

    #[test]
    fn ranges_at_the_edge_of_signed_64_bit_are_decided_or_refused_never_wrapped() {
        // Exactly 2^62 steps: accepted, and cuts at both ends are decided.
        let s = Scale::new(&Amount(1), &Amount(MAX_STEPS as u128), &Amount(1_000)).unwrap();
        assert_eq!(s.cut(&Amount(u128::MAX)), MAX_STEPS + 1);
        assert!(keeps_floor(&s, &[MAX_STEPS - 5_000]).unwrap());
        assert!(!keeps_floor(&s, &[MAX_STEPS - 500]).unwrap());
        assert!(keeps_floor(&s, &[2_000]).unwrap());
        assert!(!keeps_floor(&s, &[1]).unwrap());
        assert_eq!(
            greatest_safe_at_or_below(&s, &[], MAX_STEPS + 1).unwrap(),
            Some(MAX_STEPS + 1 - 1_000)
        );
        assert_eq!(s.amount(MAX_STEPS + 1), Amount(MAX_STEPS as u128 + 1));
        // One step more, the full u64 range, and the largest amount: refused.
        for max in [
            MAX_STEPS as u128 + 1,
            u128::from(u64::MAX),
            crate::amount::MAX_AMOUNT,
        ] {
            assert!(
                Scale::new(&Amount(1), &Amount(max), &Amount(1)).is_err(),
                "{max}"
            );
        }
        // The largest amount with a unit that brings it into range.
        let big = Scale::new(
            &Amount(1_000_000_000_000_000_000),
            &Amount(crate::amount::MAX_AMOUNT),
            &Amount(1_000_000_000_000_000_000_000),
        )
        .unwrap();
        assert_eq!(big.max_steps, 1_000_000_000_000_000_000);
        assert!(keeps_floor(&big, &[big.max_steps / 2]).unwrap());
        assert_eq!(
            big.amount(big.max_steps + 1),
            Amount(crate::amount::MAX_AMOUNT + 1_000_000_000_000_000_000)
        );
    }

    // Unit 100, floor 1,000: "at least 10,099" then "at least 11,001" leave
    // [10,099, 11,001), 902 values. Counting two extra steps refuses it.
    #[test]
    fn rounding_to_whole_steps_never_undershoots_the_floor() {
        let s = Scale::new(&Amount(100), &Amount(1_000_000), &Amount(1_000)).unwrap();
        let (a, b) = (s.cut(&Amount(10_099)), s.cut(&Amount(11_001)));
        assert!(keeps_floor(&s, &[a]).unwrap());
        assert!(!keeps_floor(&s, &[a, b]).unwrap());
        // A pair that really leaves 1,000+ values in raw units still passes.
        let (c, d) = (s.cut(&Amount(10_000)), s.cut(&Amount(11_200)));
        assert!(keeps_floor(&s, &[c, d]).unwrap());
    }
}
