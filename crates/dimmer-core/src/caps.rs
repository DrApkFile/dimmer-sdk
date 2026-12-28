//! Agent budget shield: a 402 server that names prices can learn an agent's
//! spending cap from which prices get paid. Each answered quote tells the
//! server group whether the cap covers that price. Before answering a new
//! quote, Dimmer asks Raspel whether the group would then narrow the cap
//! below the owner's floor, for every possible cap. If so the agent declines
//! the quote whatever its real cap is, so a decline reveals nothing.
//!
//! An agent usually has a daily limit too, and a server learns it the same
//! way: a quote is paid only while the day's spending plus the price stays
//! within it. Servers that pool what they are paid know (at worst) the whole
//! day's spending, so every answered quote also cuts the daily limit at
//! "spent so far + price". With `daily` set, a quote is answered only when
//! both limits keep their floors.
use crate::amount::Amount;
use crate::error::CoreError;
use crate::limits;
use crate::readers::{validate_label, Groups};
use crate::threshold::{self, Scale};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Quote {
    pub server: String,
    pub price: Amount,
    /// True when the agent's answer depended on its cap (paid, or refused as
    /// over the cap). False when Dimmer declined, which depends on nothing.
    pub answered: bool,
    /// What the agent had spent in the 24 hours before this quote, as the
    /// servers may know it. Needed for the daily limit; absent on quotes
    /// recorded before it was protected.
    #[serde(default)]
    pub spent: Option<Amount>,
}

/// The daily limit, as servers may assume it, and its floor.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Daily {
    pub max_cap: Amount,
    #[serde(default)]
    pub min_cap: Amount,
    pub floor: Amount,
    #[serde(default = "one")]
    pub unit: Amount,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Request {
    pub server: String,
    pub price: Amount,
    /// The largest cap the owner could set.
    pub max_cap: Amount,
    /// The smallest cap the owner could set (public): caps lie in
    /// minCap..=maxCap, so a price at or below minCap is paid whatever the
    /// cap is and tells nothing. Default 0.
    #[serde(default)]
    pub min_cap: Amount,
    /// How many cap values (in `unit` steps) servers must never rule out.
    pub floor: Amount,
    #[serde(default = "one")]
    pub unit: Amount,
    #[serde(default)]
    pub history: Vec<Quote>,
    /// Servers that may pool answers. With none given, every server is in one group.
    #[serde(default)]
    pub groups: Vec<Vec<String>>,
    /// Also protect the daily limit.
    #[serde(default)]
    pub daily: Option<Daily>,
    /// The agent's spending in the 24 hours before this quote. Required with `daily`.
    #[serde(default)]
    pub spent: Option<Amount>,
}

fn one() -> Amount {
    Amount(1)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Verdict {
    /// Answer truthfully: pay if the price is within the cap. `record` is
    /// false when the answer tells the servers nothing new (the price is at
    /// or below the smallest limit, or repeats a cut they already have), so
    /// it needn't be kept: it is the same for every limit.
    #[serde(rename_all = "camelCase")]
    Answer { group: Vec<String>, record: bool },
    /// Decline this price whatever the cap is.
    #[serde(rename_all = "camelCase")]
    Decline { group: Vec<String> },
}

/// One limit as servers see it: cuts at amounts above its public minimum.
struct Limit {
    scale: Scale,
    min: u128,
}

impl Limit {
    fn new(
        min: &Amount,
        max: &Amount,
        floor: &Amount,
        unit: &Amount,
        what: &str,
        amounts: &[u128],
    ) -> Result<Option<Self>, CoreError> {
        if min.0 >= max.0 {
            return Err(CoreError::invalid(format!(
                "{what}: the smallest limit must be below the largest"
            )));
        }
        // Steps that every asked amount lands on exactly (see Scale::aligned).
        let relative = amounts.iter().filter_map(|&a| a.checked_sub(min.0));
        Ok(
            Scale::aligned(unit, &Amount(max.0 - min.0), floor, relative)?
                .map(|scale| Self { scale, min: min.0 }),
        )
    }

    /// The cut "limit >= amount", or None when every limit covers the amount.
    fn cut(&self, amount: u128) -> Option<i64> {
        amount
            .checked_sub(self.min)
            .filter(|&a| a > 0)
            .map(|a| self.scale.cut(&Amount(a)))
    }

    fn keeps(&self, cuts: &BTreeSet<i64>, next: Option<i64>) -> Result<bool, CoreError> {
        let Some(c) = next else { return Ok(true) };
        let mut with: Vec<i64> = cuts.iter().copied().collect();
        with.push(c);
        threshold::keeps_floor(&self.scale, &with)
    }
}

/// The most quotes a history may hold. Only distinct cuts are checked (at
/// most `limits::MAX_RELEASES`), so a long run of cheap or repeated prices
/// never blocks an agent; this only bounds the work of reading them.
const MAX_QUOTES: usize = 1 << 16;

pub fn check(request: &Request) -> Result<Verdict, CoreError> {
    validate_label("server", &request.server)?;
    if request.history.len() + 1 > MAX_QUOTES {
        return Err(CoreError::TooLarge);
    }
    for q in &request.history {
        validate_label("server", &q.server)?;
    }
    if request.daily.is_some() && request.groups.len() > 1 {
        // A day's spending is one total across every server. With servers in
        // separate groups, one group's answers would depend on payments the
        // other group got, which in turn depend on the limits.
        return Err(CoreError::invalid(
            "the daily limit can only be protected with every server in one group",
        ));
    }
    let groups = Groups::new(
        &request.groups,
        request
            .history
            .iter()
            .map(|q| q.server.as_str())
            .chain([request.server.as_str()]),
    )?;
    let group = groups.members(&request.server);
    let answered: Vec<&Quote> = request
        .history
        .iter()
        .filter(|q| q.answered && group.contains(&q.server))
        .collect();
    // The day's spending plus the price, for each answered quote. A sum of
    // two amounts each at most 10^36 fits in a u128.
    let reach = |q_spent: Option<Amount>, price: &Amount| -> Result<u128, CoreError> {
        let spent = q_spent.ok_or_else(|| {
            CoreError::invalid("an answered quote has no record of the day's spending, so the daily limit can't be protected")
        })?;
        Ok(spent.0 + price.0)
    };
    let prices: Vec<u128> = answered.iter().map(|q| q.price.0).collect();
    let with_price = [prices.as_slice(), &[request.price.0]].concat();
    let Some(per_payment) = Limit::new(
        &request.min_cap,
        &request.max_cap,
        &request.floor,
        &request.unit,
        "per payment",
        &with_price,
    )?
    else {
        // A price this precise can't be checked; declining says nothing about the cap.
        return Ok(Verdict::Decline {
            group: group.into_iter().collect(),
        });
    };
    let daily = match &request.daily {
        None => None,
        Some(d) => {
            let mut totals = Vec::with_capacity(answered.len() + 1);
            for q in &answered {
                totals.push(reach(q.spent, &q.price)?);
            }
            totals.push(reach(request.spent, &request.price)?);
            match Limit::new(&d.min_cap, &d.max_cap, &d.floor, &d.unit, "daily", &totals)? {
                Some(limit) => Some(limit),
                None => {
                    return Ok(Verdict::Decline {
                        group: group.into_iter().collect(),
                    })
                }
            }
        }
    };
    let cuts: BTreeSet<i64> = answered
        .iter()
        .filter_map(|q| per_payment.cut(q.price.0))
        .collect();
    let next = per_payment.cut(request.price.0);
    let mut record = next.is_some_and(|c| !cuts.contains(&c));
    let mut distinct = cuts.len();
    let mut keeps = per_payment.keeps(&cuts, next)?;
    if let Some(daily) = &daily {
        let mut day_cuts = BTreeSet::new();
        for q in &answered {
            if let Some(c) = daily.cut(reach(q.spent, &q.price)?) {
                day_cuts.insert(c);
            }
        }
        let next = daily.cut(reach(request.spent, &request.price)?);
        record = record || next.is_some_and(|c| !day_cuts.contains(&c));
        distinct += day_cuts.len();
        keeps = keeps && daily.keeps(&day_cuts, next)?;
    }
    if distinct + 1 > limits::MAX_RELEASES {
        return Err(CoreError::TooLarge);
    }
    let group: Vec<String> = group.into_iter().collect();
    Ok(if keeps {
        Verdict::Answer { group, record }
    } else {
        Verdict::Decline { group }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(price: u128, history: &[(u128, bool)]) -> Verdict {
        check(&Request {
            server: "shop".into(),
            price: Amount(price),
            max_cap: Amount(1000),
            min_cap: Amount(0),
            floor: Amount(250),
            unit: Amount(1),
            history: history
                .iter()
                .map(|&(p, answered)| Quote {
                    server: "shop".into(),
                    price: Amount(p),
                    answered,
                    spent: None,
                })
                .collect(),
            groups: vec![],
            daily: None,
            spent: None,
        })
        .unwrap()
    }

    #[test]
    fn a_bisecting_server_is_stopped_at_the_floor() {
        assert!(matches!(ask(500, &[]), Verdict::Answer { .. }));
        assert!(matches!(ask(250, &[(500, true)]), Verdict::Answer { .. }));
        assert!(matches!(
            ask(375, &[(500, true), (250, true)]),
            Verdict::Decline { .. }
        ));
        // A declined quote told the server nothing, so it narrows nothing.
        assert!(matches!(
            ask(750, &[(500, true), (250, true), (375, false)]),
            Verdict::Answer { .. }
        ));
    }

    #[test]
    fn two_prices_inside_one_unit_are_not_merged() {
        // Unit 100: 10,030 then 10,070 used to round to one step, and the
        // second answer was treated as telling nothing new.
        let quote = |p: u128| Quote {
            server: "shop".into(),
            price: Amount(p),
            answered: true,
            spent: None,
        };
        let ask = |price: u128, history: Vec<Quote>| {
            check(&Request {
                server: "shop".into(),
                price: Amount(price),
                max_cap: Amount(1_000_000),
                min_cap: Amount(0),
                floor: Amount(1_000),
                unit: Amount(100),
                history,
                groups: vec![],
                daily: None,
                spent: None,
            })
            .unwrap()
        };
        assert!(matches!(
            ask(10_030, vec![]),
            Verdict::Answer { record: true, .. }
        ));
        assert!(matches!(
            ask(10_070, vec![quote(10_030)]),
            Verdict::Decline { .. }
        ));
        assert!(matches!(
            ask(12_000, vec![quote(10_000)]),
            Verdict::Answer { .. }
        ));
    }

    fn ask_with_min(price: u128, history: &[u128]) -> Verdict {
        check(&Request {
            server: "shop".into(),
            price: Amount(price),
            max_cap: Amount(1000),
            min_cap: Amount(100),
            floor: Amount(250),
            unit: Amount(1),
            history: history
                .iter()
                .map(|&p| Quote {
                    server: "shop".into(),
                    price: Amount(p),
                    answered: true,
                    spent: None,
                })
                .collect(),
            groups: vec![],
            daily: None,
            spent: None,
        })
        .unwrap()
    }

    #[test]
    fn prices_at_or_below_the_smallest_cap_are_answered_and_narrow_nothing() {
        assert!(matches!(ask_with_min(100, &[]), Verdict::Answer { .. }));
        assert!(matches!(
            ask_with_min(5, &[100, 50, 99]),
            Verdict::Answer { .. }
        ));
        // Just above minCap: the cell minCap..price is under the floor.
        assert!(matches!(ask_with_min(150, &[]), Verdict::Decline { .. }));
        // Cheap answers in the history do not count against later ones.
        assert!(matches!(
            ask_with_min(550, &[100, 20, 60]),
            Verdict::Answer { .. }
        ));
    }

    #[test]
    fn min_cap_must_be_below_max_cap() {
        let r = check(&Request {
            server: "shop".into(),
            price: Amount(10),
            max_cap: Amount(100),
            min_cap: Amount(100),
            floor: Amount(10),
            unit: Amount(1),
            history: vec![],
            groups: vec![],
            daily: None,
            spent: None,
        });
        assert!(r.is_err());
    }

    #[test]
    fn repeated_prices_are_free() {
        assert!(matches!(
            ask(500, &[(500, true), (250, true)]),
            Verdict::Answer { .. }
        ));
    }

    /// Per-payment caps 0..=1000 (floor 1, so it never binds here); daily
    /// limits 0..=20000 with a floor of 2500.
    fn ask_daily(price: u128, spent: u128, history: &[(u128, u128)]) -> Result<Verdict, CoreError> {
        check(&Request {
            server: "shop".into(),
            price: Amount(price),
            max_cap: Amount(1000),
            min_cap: Amount(0),
            floor: Amount(1),
            unit: Amount(1),
            history: history
                .iter()
                .map(|&(p, s)| Quote {
                    server: "shop".into(),
                    price: Amount(p),
                    answered: true,
                    spent: Some(Amount(s)),
                })
                .collect(),
            groups: vec![],
            daily: Some(Daily {
                max_cap: Amount(20_000),
                min_cap: Amount(0),
                floor: Amount(2500),
                unit: Amount(1),
            }),
            spent: Some(Amount(spent)),
        })
    }

    #[test]
    fn the_daily_limit_is_protected_from_a_server_that_watches_the_day_add_up() {
        // Spent 5000 today: a 100 price asks "is the daily limit at least 5100?".
        assert!(matches!(
            ask_daily(100, 5000, &[]).unwrap(),
            Verdict::Answer { .. }
        ));
        // After that, asking at 7600 total would leave 5100..7600 = 2500: still allowed.
        assert!(matches!(
            ask_daily(100, 7500, &[(100, 5000)]).unwrap(),
            Verdict::Answer { .. }
        ));
        // But a third cut between them (6300) would split that cell below the floor.
        assert!(matches!(
            ask_daily(100, 6200, &[(100, 5000), (100, 7500)]).unwrap(),
            Verdict::Decline { .. }
        ));
        // Without the daily limit the same three quotes are all answered:
        // only the day's running total gives the limit away.
        let per_payment_only = check(&Request {
            server: "shop".into(),
            price: Amount(100),
            max_cap: Amount(1000),
            min_cap: Amount(0),
            floor: Amount(1),
            unit: Amount(1),
            history: vec![
                Quote {
                    server: "shop".into(),
                    price: Amount(100),
                    answered: true,
                    spent: Some(Amount(5000)),
                },
                Quote {
                    server: "shop".into(),
                    price: Amount(100),
                    answered: true,
                    spent: Some(Amount(7500)),
                },
            ],
            groups: vec![],
            daily: None,
            spent: Some(Amount(6200)),
        })
        .unwrap();
        assert!(matches!(per_payment_only, Verdict::Answer { .. }));
    }

    #[test]
    fn the_daily_limit_needs_the_days_spending_on_every_answered_quote() {
        let r = check(&Request {
            server: "shop".into(),
            price: Amount(100),
            max_cap: Amount(1000),
            min_cap: Amount(0),
            floor: Amount(1),
            unit: Amount(1),
            history: vec![Quote {
                server: "shop".into(),
                price: Amount(100),
                answered: true,
                spent: None,
            }],
            groups: vec![],
            daily: Some(Daily {
                max_cap: Amount(10_000),
                min_cap: Amount(0),
                floor: Amount(2500),
                unit: Amount(1),
            }),
            spent: Some(Amount(0)),
        });
        assert!(r.is_err());
        assert!(ask_daily(100, 0, &[]).is_ok());
    }

    #[test]
    fn spending_below_the_smallest_daily_limit_tells_nothing() {
        let r = check(&Request {
            server: "shop".into(),
            price: Amount(50),
            max_cap: Amount(1000),
            min_cap: Amount(0),
            floor: Amount(1),
            unit: Amount(1),
            history: (0..40)
                .map(|i| Quote {
                    server: "shop".into(),
                    price: Amount(50),
                    answered: true,
                    spent: Some(Amount(i * 50)),
                })
                .collect(),
            groups: vec![],
            daily: Some(Daily {
                max_cap: Amount(100_000),
                min_cap: Amount(5_000),
                floor: Amount(2500),
                unit: Amount(1),
            }),
            spent: Some(Amount(2_000)),
        })
        .unwrap();
        assert!(matches!(r, Verdict::Answer { .. }));
    }

    #[test]
    fn the_largest_amounts_do_not_overflow() {
        let max = Amount(crate::amount::MAX_AMOUNT);
        let r = check(&Request {
            server: "shop".into(),
            price: max,
            max_cap: max,
            min_cap: Amount(0),
            floor: Amount(1_000_000_000_000_000_000),
            unit: Amount(1_000_000_000_000_000_000),
            history: vec![],
            groups: vec![],
            daily: Some(Daily {
                max_cap: max,
                min_cap: Amount(0),
                floor: Amount(1_000_000_000_000_000_000),
                unit: Amount(1_000_000_000_000_000_000),
            }),
            spent: Some(max),
        });
        assert!(r.is_ok());
    }

    #[test]
    fn cheap_and_repeated_prices_need_no_record_and_never_fill_the_history() {
        // At or below the smallest limit, and a repeat of an earlier cut: nothing to keep.
        assert!(matches!(
            ask_with_min(100, &[]),
            Verdict::Answer { record: false, .. }
        ));
        assert!(matches!(
            ask_with_min(550, &[550]),
            Verdict::Answer { record: false, .. }
        ));
        assert!(matches!(
            ask_with_min(550, &[]),
            Verdict::Answer { record: true, .. }
        ));
        // Thousands of quotes that repeat a few cuts are fine.
        let many: Vec<u128> = (0..5_000).map(|i| [550u128, 50, 100][i % 3]).collect();
        assert!(matches!(
            ask_with_min(550, &many),
            Verdict::Answer { record: false, .. }
        ));
    }

    #[test]
    fn the_daily_limit_needs_every_server_in_one_group() {
        let r = check(&Request {
            server: "a".into(),
            price: Amount(100),
            max_cap: Amount(1000),
            min_cap: Amount(0),
            floor: Amount(1),
            unit: Amount(1),
            history: vec![],
            groups: vec![vec!["a".into()], vec!["b".into()]],
            daily: Some(Daily {
                max_cap: Amount(20_000),
                min_cap: Amount(0),
                floor: Amount(2500),
                unit: Amount(1),
            }),
            spent: Some(Amount(0)),
        });
        assert!(r.is_err());
    }
}
