//! Payroll Shield: can a reader work out one person's pay from the payroll
//! total proofs they have received?
//!
//! Gloam's payroll proof reveals, for each proof part, the exact total and
//! count of a slice of a run's payments (`payrollParts`: as few parts as fit
//! 32 slots, split evenly, in payment order). Readers are assumed to know
//! which payments belong to whom, which is the conservative case for an
//! accountant or tax office. A salary is one unknown per employee and pay
//! level: each payment carries an opaque `pay` key that is equal exactly when
//! the amount is equal (the SDK derives it from the amount). Pay that returns
//! to an earlier amount is the same unknown again, even when the runs between
//! were never proved, and readers are assumed to know when pay is unchanged:
//! the worst case for differencing.
//!
//! The question asked of Raspel is exact recovery: over unbounded integers,
//! can the reader's group compute any one salary from every total it holds?
//! Two proofs whose rosters differ by one person answer yes.
use crate::engine::{self, Domain, Linear, Model, Observation};
use crate::error::CoreError;
use crate::limits;
use crate::readers::{validate_label, Groups};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Payment {
    pub employee: String,
    /// Opaque pay level: equal exactly when this person's amount is equal.
    pub pay: String,
}

/// Something the reader's group may already know about pay.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum Known {
    /// This person's exact pay, at every level.
    Employee(String),
    /// The total of some payments, such as a team's pay or the size of a
    /// raise (one term times 1, the earlier one times -1).
    Total(Total),
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Total {
    pub total: Vec<Term>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Term {
    pub employee: String,
    /// The run whose payment to this person the term means.
    pub run: String,
    #[serde(default = "one")]
    pub times: i64,
}

fn one() -> i64 {
    1
}

/// Bounds on what may be declared known.
const MAX_KNOWN: usize = 256;
const MAX_TERMS: usize = 64;
const MAX_TIMES: i64 = 1_000;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Run {
    pub id: String,
    /// Orders runs in time, for example 202604 for April 2026.
    pub period: i64,
    pub payments: Vec<Payment>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Release {
    pub reader: String,
    pub run: Run,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Request {
    pub proposal: Release,
    #[serde(default)]
    pub history: Vec<Release>,
    /// Readers who may compare notes. With none given, every reader is in one group.
    #[serde(default)]
    pub groups: Vec<Vec<String>>,
    /// What the reader's group may already know: whole salaries (an
    /// accountant on the payroll knows their own) and totals. Known pay is
    /// not protected, and the check makes sure it doesn't unlock anyone
    /// else's.
    #[serde(default)]
    pub known: Vec<Known>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Exposure {
    pub employee: String,
    /// The run where this pay level started (the first run, or the run of the raise).
    pub since_run: String,
    /// Runs proved to the group that include this pay level, in time order.
    pub runs: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Alternative {
    /// Prove the run without these people's payments.
    #[serde(rename_all = "camelCase")]
    LeaveOut {
        employees: Vec<String>,
        payments: usize,
    },
    /// Prove the run to a reader outside this group.
    OtherReader,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Verdict {
    #[serde(rename_all = "camelCase")]
    Allow {
        group: Vec<String>,
        parts: Vec<usize>,
        already_exposed: Vec<Exposure>,
    },
    #[serde(rename_all = "camelCase")]
    Refuse {
        group: Vec<String>,
        parts: Vec<usize>,
        exposed: Vec<Exposure>,
        already_exposed: Vec<Exposure>,
        alternatives: Vec<Alternative>,
    },
}

/// Gloam's `payrollParts`: as few parts as fit, as even as possible.
pub fn payroll_parts(n: usize) -> Vec<usize> {
    if n == 0 {
        return Vec::new();
    }
    let parts = n.div_ceil(limits::PAYROLL_PROOF_SLOTS);
    let base = n / parts;
    let extra = n % parts;
    (0..parts).map(|i| base + usize::from(i < extra)).collect()
}

fn validate(request: &Request) -> Result<(), CoreError> {
    if request.known.len() > MAX_KNOWN {
        return Err(CoreError::TooLarge);
    }
    for k in &request.known {
        match k {
            Known::Employee(e) => validate_label("known employee", e)?,
            Known::Total(t) => {
                if t.total.is_empty() || t.total.len() > MAX_TERMS {
                    return Err(CoreError::invalid(format!(
                        "a known total has 1 to {MAX_TERMS} terms"
                    )));
                }
                for term in &t.total {
                    validate_label("known employee", &term.employee)?;
                    validate_label("run id", &term.run)?;
                    if term.times == 0 || !(-MAX_TIMES..=MAX_TIMES).contains(&term.times) {
                        return Err(CoreError::invalid(format!(
                            "times in a known total is a whole number from -{MAX_TIMES} to {MAX_TIMES}, not 0"
                        )));
                    }
                }
            }
        }
    }
    let releases = std::iter::once(&request.proposal).chain(&request.history);
    if request.history.len() + 1 > limits::MAX_RELEASES {
        return Err(CoreError::TooLarge);
    }
    let mut runs: HashMap<&str, &Run> = HashMap::new();
    for release in releases {
        validate_label("reader", &release.reader)?;
        let run = &release.run;
        validate_label("run id", &run.id)?;
        if run.payments.is_empty() {
            return Err(CoreError::invalid(format!(
                "run {} has no payments",
                run.id
            )));
        }
        if run.payments.len() > limits::MAX_RUN_PAYMENTS {
            return Err(CoreError::TooLarge);
        }
        let mut seen = HashSet::new();
        for p in &run.payments {
            validate_label("employee", &p.employee)?;
            validate_label("pay level", &p.pay)?;
            if !seen.insert(p.employee.as_str()) {
                return Err(CoreError::invalid(format!(
                    "run {} pays the same employee twice",
                    run.id
                )));
            }
        }
        if let Some(previous) = runs.insert(run.id.as_str(), run) {
            let same = previous.period == run.period
                && previous.payments.len() == run.payments.len()
                && previous
                    .payments
                    .iter()
                    .zip(&run.payments)
                    .all(|(a, b)| a.employee == b.employee && a.pay == b.pay);
            if !same {
                return Err(CoreError::invalid(format!(
                    "run {} appears twice with different contents",
                    run.id
                )));
            }
        }
    }
    Ok(())
}

// One unknown per (employee, pay level), whatever order the levels come in.
struct Levels {
    index: HashMap<(String, String), usize>,
    pay_at: HashMap<(String, String), String>,
    /// For each unknown: the employee and the first run (in time) at that level.
    started: Vec<(String, String)>,
    /// Unknowns the reader's group knows exactly.
    exact: HashSet<usize>,
    /// Known totals of two or more unknowns.
    facts: Vec<Vec<(usize, i64)>>,
}

impl Levels {
    fn new(runs: &[&Run]) -> Self {
        let mut ordered: Vec<&Run> = runs.to_vec();
        ordered.sort_by(|a, b| (a.period, &a.id).cmp(&(b.period, &b.id)));
        ordered.dedup_by(|a, b| a.id == b.id);
        let mut levels = Self {
            index: HashMap::new(),
            pay_at: HashMap::new(),
            started: Vec::new(),
            exact: HashSet::new(),
            facts: Vec::new(),
        };
        for run in ordered {
            for p in &run.payments {
                levels
                    .pay_at
                    .insert((p.employee.clone(), run.id.clone()), p.pay.clone());
                let key = (p.employee.clone(), p.pay.clone());
                if !levels.index.contains_key(&key) {
                    levels.index.insert(key, levels.started.len());
                    levels.started.push((p.employee.clone(), run.id.clone()));
                }
            }
        }
        levels
    }

    fn unknown(&self, employee: &str, run: &str) -> usize {
        let pay = &self.pay_at[&(employee.to_owned(), run.to_owned())];
        self.index[&(employee.to_owned(), pay.clone())]
    }

    /// Turn what the reader knows into exact unknowns and totals over them.
    fn learn(&mut self, known: &[Known]) -> Result<(), CoreError> {
        for k in known {
            match k {
                Known::Employee(e) => {
                    for (u, (employee, _)) in self.started.iter().enumerate() {
                        if employee == e {
                            self.exact.insert(u);
                        }
                    }
                }
                Known::Total(t) => {
                    let mut sum: BTreeMap<usize, i64> = BTreeMap::new();
                    for term in &t.total {
                        if !self
                            .pay_at
                            .contains_key(&(term.employee.clone(), term.run.clone()))
                        {
                            return Err(CoreError::invalid(format!(
                                "a known total names {} in run {}, but no proof here includes that payment",
                                term.employee, term.run
                            )));
                        }
                        let u = self.unknown(&term.employee, &term.run);
                        // |times| <= 10^6 and at most 64 terms: no overflow.
                        *sum.entry(u).or_insert(0) += term.times;
                    }
                    let terms: Vec<(usize, i64)> =
                        sum.into_iter().filter(|&(_, c)| c != 0).collect();
                    match terms.as_slice() {
                        [] => {}
                        [(u, _)] => {
                            self.exact.insert(*u);
                        }
                        _ => self.facts.push(terms),
                    }
                }
            }
        }
        Ok(())
    }
}

struct Built {
    model: Model,
    unknowns: Vec<usize>,
}

// Observations for the releases in time order; floors of 2 values on
// every unknown they touch, except those listed as already exposed.
fn build(levels: &Levels, releases: &[&Release], skip: &HashSet<usize>) -> Built {
    let mut used: BTreeMap<usize, usize> = BTreeMap::new();
    let mut observed = Vec::new();
    for release in releases {
        let run = &release.run;
        let mut offset = 0;
        for size in payroll_parts(run.payments.len()) {
            let slice = &run.payments[offset..offset + size];
            offset += size;
            let mut form = Linear::default();
            for p in slice {
                let unknown = levels.unknown(&p.employee, &run.id);
                let next = used.len();
                let local = *used.entry(unknown).or_insert(next);
                form.terms.push((local, 1));
            }
            observed.push(Observation::Value(form));
        }
    }
    // Known totals bring in any unknowns they name.
    let mut totals = Vec::new();
    for fact in &levels.facts {
        let mut form = Linear::default();
        for &(unknown, times) in fact {
            let next = used.len();
            let local = *used.entry(unknown).or_insert(next);
            form.terms.push((local, times));
        }
        totals.push(form);
    }
    let unknowns: Vec<usize> = {
        let mut v = vec![0; used.len()];
        for (&global, &local) in &used {
            v[local] = global;
        }
        v
    };
    let is_known = |g: &usize| levels.exact.contains(g);
    let mut known: Vec<Linear> = unknowns
        .iter()
        .enumerate()
        .filter(|(_, g)| is_known(g))
        .map(|(local, _)| Linear::input(local))
        .collect();
    known.extend(totals);
    let floors = unknowns
        .iter()
        .enumerate()
        .filter(|(_, g)| !skip.contains(g) && !is_known(g))
        .map(|(local, _)| (local, 2))
        .collect();
    Built {
        model: Model {
            inputs: unknowns.len(),
            domain: Domain::Unbounded,
            permitted: observed.clone(),
            known,
            observed,
            floors,
        },
        unknowns,
    }
}

fn exposed(
    levels: &Levels,
    releases: &[&Release],
    skip: &HashSet<usize>,
) -> Result<Vec<usize>, CoreError> {
    if releases.is_empty() {
        return Ok(Vec::new());
    }
    let built = build(levels, releases, skip);
    let broken = engine::broken_floors(&built.model)?;
    Ok(broken
        .into_iter()
        .map(|f| built.unknowns[built.model.floors[f].0])
        .collect())
}

fn describe(levels: &Levels, releases: &[&Release], unknowns: &[usize]) -> Vec<Exposure> {
    let mut out: Vec<Exposure> = unknowns
        .iter()
        .map(|&u| {
            let (employee, since_run) = levels.started[u].clone();
            let mut runs: Vec<(i64, String)> = releases
                .iter()
                .filter(|r| {
                    r.run.payments.iter().any(|p| {
                        p.employee == employee && levels.unknown(&p.employee, &r.run.id) == u
                    })
                })
                .map(|r| (r.run.period, r.run.id.clone()))
                .collect();
            runs.sort();
            runs.dedup();
            Exposure {
                employee,
                since_run,
                runs: runs.into_iter().map(|(_, id)| id).collect(),
            }
        })
        .collect();
    out.sort_by(|a, b| a.employee.cmp(&b.employee));
    out
}

pub fn check(request: &Request) -> Result<Verdict, CoreError> {
    validate(request)?;
    let groups = Groups::new(
        &request.groups,
        request
            .history
            .iter()
            .chain([&request.proposal])
            .map(|r| r.reader.as_str()),
    )?;
    let group = groups.members(&request.proposal.reader);
    let prior: Vec<&Release> = request
        .history
        .iter()
        .filter(|r| group.contains(&r.reader))
        .collect();
    let mut all_runs: Vec<&Run> = request.history.iter().map(|r| &r.run).collect();
    all_runs.push(&request.proposal.run);
    let mut levels = Levels::new(&all_runs);
    levels.learn(&request.known)?;

    let before: HashSet<usize> = exposed(&levels, &prior, &HashSet::new())?
        .into_iter()
        .collect();
    let mut with: Vec<&Release> = prior.clone();
    with.push(&request.proposal);
    let new = exposed(&levels, &with, &before)?;
    let parts = payroll_parts(request.proposal.run.payments.len());
    let mut before_sorted: Vec<usize> = before.iter().copied().collect();
    before_sorted.sort_unstable();
    let already_exposed = describe(&levels, &with, &before_sorted);
    let group_list: Vec<String> = group.iter().cloned().collect();
    if new.is_empty() {
        return Ok(Verdict::Allow {
            group: group_list,
            parts,
            already_exposed,
        });
    }
    let exposure = describe(&levels, &with, &new);
    let alternatives = alternatives(
        request,
        &levels,
        &prior,
        &before,
        &exposure,
        groups.explicit(),
    )?;
    Ok(Verdict::Refuse {
        group: group_list,
        parts,
        exposed: exposure,
        already_exposed,
        alternatives,
    })
}

fn alternatives(
    request: &Request,
    levels: &Levels,
    prior: &[&Release],
    before: &HashSet<usize>,
    exposure: &[Exposure],
    explicit_groups: bool,
) -> Result<Vec<Alternative>, CoreError> {
    let mut out = Vec::new();
    // Leave out the exposed people, then anyone that exposes in turn.
    let mut left_out: Vec<String> = exposure.iter().map(|e| e.employee.clone()).collect();
    for _ in 0..4 {
        let payments: Vec<Payment> = request
            .proposal
            .run
            .payments
            .iter()
            .filter(|p| !left_out.contains(&p.employee))
            .cloned()
            .collect();
        if payments.is_empty() {
            break;
        }
        let trial = Release {
            reader: request.proposal.reader.clone(),
            run: Run {
                id: request.proposal.run.id.clone(),
                period: request.proposal.run.period,
                payments,
            },
        };
        let mut with: Vec<&Release> = prior.to_vec();
        with.push(&trial);
        let more = exposed(levels, &with, before)?;
        if more.is_empty() {
            left_out.sort();
            out.push(Alternative::LeaveOut {
                employees: left_out,
                payments: trial.run.payments.len(),
            });
            break;
        }
        for e in describe(levels, &with, &more) {
            if !left_out.contains(&e.employee) {
                left_out.push(e.employee);
            }
        }
    }
    // A reader outside every configured group sees this run alone.
    if explicit_groups && exposed(levels, &[&request.proposal], &HashSet::new())?.is_empty() {
        out.push(Alternative::OtherReader);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(id: &str, period: i64, staff: &[&str], raised: &[&str]) -> Run {
        Run {
            id: id.into(),
            period,
            payments: staff
                .iter()
                .map(|e| Payment {
                    employee: (*e).into(),
                    // A raise gives a pay level of its own, unique to this run.
                    pay: if raised.contains(e) {
                        format!("raise-{id}")
                    } else {
                        "base".into()
                    },
                })
                .collect(),
        }
    }

    fn release(reader: &str, run: Run) -> Release {
        Release {
            reader: reader.into(),
            run,
        }
    }

    #[test]
    fn matches_gloams_payroll_parts() {
        assert_eq!(payroll_parts(33), vec![17, 16]);
        assert_eq!(payroll_parts(32), vec![32]);
        assert_eq!(payroll_parts(70), vec![24, 23, 23]);
        assert!(payroll_parts(0).is_empty());
    }

    #[test]
    fn a_new_hire_between_two_proofs_is_refused_with_a_safe_alternative() {
        let march = run("2026-03", 202603, &["ada", "ben", "cy"], &[]);
        let april = run("2026-04", 202604, &["ada", "ben", "cy", "dee"], &[]);
        let request = Request {
            proposal: release("acme", april),
            history: vec![release("acme", march)],
            groups: vec![],
            known: vec![],
        };
        let Verdict::Refuse {
            exposed,
            alternatives,
            ..
        } = check(&request).unwrap()
        else {
            panic!("expected a refusal");
        };
        assert_eq!(exposed.len(), 1);
        assert_eq!(exposed[0].employee, "dee");
        assert_eq!(exposed[0].runs, vec!["2026-04"]);
        assert_eq!(
            alternatives,
            vec![Alternative::LeaveOut {
                employees: vec!["dee".into()],
                payments: 3
            }]
        );
    }

    #[test]
    fn a_raise_starts_a_new_unknown_so_two_changes_hide_each_other() {
        let march = run("m", 1, &["ada", "ben", "cy"], &[]);
        let april = run("a", 2, &["ada", "ben", "cy", "dee"], &["ada"]);
        let request = Request {
            proposal: release("acme", april),
            history: vec![release("acme", march)],
            groups: vec![],
            known: vec![],
        };
        assert!(matches!(check(&request).unwrap(), Verdict::Allow { .. }));
    }

    #[test]
    fn a_salary_the_reader_already_knows_can_unlock_another_and_is_counted() {
        // Two people leave at once: the difference is ada + ben, which hides both,
        // unless the reader already knows ben's pay (ben is their own employee).
        let jan = run("j", 1, &["ada", "ben", "cy", "dee"], &[]);
        let feb = run("f", 2, &["cy", "dee"], &[]);
        let blind = Request {
            proposal: release("acme", feb.clone()),
            history: vec![release("acme", jan.clone())],
            groups: vec![],
            known: vec![],
        };
        assert!(matches!(check(&blind).unwrap(), Verdict::Allow { .. }));
        let knows_ben = Request {
            proposal: release("acme", feb),
            history: vec![release("acme", jan)],
            groups: vec![],
            known: vec![Known::Employee("ben".into())],
        };
        match check(&knows_ben).unwrap() {
            Verdict::Refuse { exposed, .. } => {
                assert_eq!(exposed.len(), 1);
                assert_eq!(exposed[0].employee, "ada");
            }
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    #[test]
    fn readers_in_one_group_pool_their_proofs_and_separate_groups_do_not() {
        let march = run("m", 1, &["ada", "ben"], &[]);
        let april = run("a", 2, &["ada", "ben", "cy"], &[]);
        let pooled = Request {
            proposal: release("tax", april.clone()),
            history: vec![release("acme", march.clone())],
            groups: vec![],
            known: vec![],
        };
        assert!(matches!(check(&pooled).unwrap(), Verdict::Refuse { .. }));
        let apart = Request {
            proposal: release("tax", april),
            history: vec![release("acme", march)],
            groups: vec![vec!["acme".into()], vec!["tax".into()]],
            known: vec![],
        };
        assert!(matches!(check(&apart).unwrap(), Verdict::Allow { .. }));
    }

    #[test]
    fn a_lone_salary_run_is_refused_and_earlier_exposure_does_not_block_new_proofs() {
        let solo = Request {
            proposal: release("acme", run("s", 1, &["ada"], &[])),
            history: vec![],
            groups: vec![],
            known: vec![],
        };
        assert!(matches!(check(&solo).unwrap(), Verdict::Refuse { .. }));
        let after = Request {
            proposal: release("acme", run("t", 2, &["ada", "ben", "cy"], &[])),
            history: vec![release("acme", run("s", 1, &["ada"], &[]))],
            groups: vec![],
            known: vec![],
        };
        match check(&after).unwrap() {
            Verdict::Allow {
                already_exposed, ..
            } => {
                assert_eq!(already_exposed.len(), 1);
                assert_eq!(already_exposed[0].employee, "ada");
            }
            other => panic!("expected allow, got {other:?}"),
        }
    }

    #[test]
    fn large_runs_are_split_like_gloam_and_a_lone_part_is_caught() {
        let staff: Vec<String> = (0..33).map(|i| format!("e{i:02}")).collect();
        let names: Vec<&str> = staff.iter().map(String::as_str).collect();
        let proposal = release("acme", run("big", 1, &names, &[]));
        let request = Request {
            proposal,
            history: vec![],
            groups: vec![],
            known: vec![],
        };
        match check(&request).unwrap() {
            Verdict::Allow { parts, .. } => assert_eq!(parts, vec![17, 16]),
            other => panic!("expected allow, got {other:?}"),
        }
    }

    #[test]
    fn inconsistent_runs_are_rejected() {
        let request = Request {
            proposal: release("acme", run("m", 1, &["ada", "ben"], &[])),
            history: vec![release("acme", run("m", 1, &["ada", "cy"], &[]))],
            groups: vec![],
            known: vec![],
        };
        assert!(matches!(check(&request), Err(CoreError::InvalidRequest(_))));
    }

    fn paid(id: &str, period: i64, staff: &[(&str, &str)]) -> Run {
        Run {
            id: id.into(),
            period,
            payments: staff
                .iter()
                .map(|(e, pay)| Payment {
                    employee: (*e).into(),
                    pay: (*pay).into(),
                })
                .collect(),
        }
    }

    fn request(history: Vec<Release>, proposal: Release, known: Vec<Known>) -> Request {
        Request {
            proposal,
            history,
            groups: vec![],
            known,
        }
    }

    // Duke's case: February (Ada raised) was never proved, and March puts
    // Ada back on January's pay. Judged against February, March would look
    // like a raise and hide the difference; matched by amount, March minus
    // January is Cy's pay, so March is refused.
    #[test]
    fn a_pay_change_inside_a_withheld_report_does_not_hide_a_difference() {
        let jan = paid(
            "jan",
            1,
            &[("ada", "3000"), ("ben", "2800"), ("cy", "3200")],
        );
        let mar = paid("mar", 3, &[("ada", "3000"), ("ben", "2800")]);
        match check(&request(
            vec![release("acct", jan.clone())],
            release("acct", mar),
            vec![],
        ))
        .unwrap()
        {
            Verdict::Refuse { exposed, .. } => {
                assert_eq!(exposed.len(), 1);
                assert_eq!(exposed[0].employee, "cy");
                assert_eq!(exposed[0].since_run, "jan");
            }
            other => panic!("expected a refusal, got {other:?}"),
        }
        // Genuinely different pay in March is a new unknown: nothing pinned.
        let mar_raised = paid("mar", 3, &[("ada", "3500"), ("ben", "2800")]);
        assert!(matches!(
            check(&request(
                vec![release("acct", jan)],
                release("acct", mar_raised),
                vec![]
            ))
            .unwrap(),
            Verdict::Allow { .. }
        ));
    }

    // A level that comes back after other levels is the same unknown, even
    // when the runs arrive out of order.
    #[test]
    fn a_returning_pay_level_is_matched_across_any_number_of_runs_and_order() {
        let a = paid("a", 1, &[("ada", "1"), ("ben", "9")]);
        let b = paid("b", 2, &[("ada", "2"), ("ben", "9")]);
        let c = paid("c", 3, &[("ada", "3"), ("ben", "9")]);
        let d = paid("d", 4, &[("ada", "1"), ("ben", "9"), ("cy", "5")]);
        // History out of time order; d minus a is Cy's pay.
        let req = request(
            vec![release("acct", c), release("acct", a), release("acct", b)],
            release("acct", d),
            vec![],
        );
        match check(&req).unwrap() {
            Verdict::Refuse { exposed, .. } => {
                assert_eq!(
                    exposed
                        .iter()
                        .map(|e| e.employee.as_str())
                        .collect::<Vec<_>>(),
                    vec!["cy"]
                )
            }
            other => panic!("{other:?}"),
        }
    }

    // A reader who knows Ada and Ben's pay as one total (a team budget)
    // learns Cy from January alone and Dee from February.
    #[test]
    fn a_known_total_of_several_people_is_counted() {
        let jan = paid("jan", 1, &[("ada", "a"), ("ben", "b"), ("cy", "c")]);
        let feb = paid("feb", 2, &[("ada", "a"), ("ben", "b"), ("dee", "d")]);
        let team = Known::Total(Total {
            total: vec![
                Term {
                    employee: "ada".into(),
                    run: "jan".into(),
                    times: 1,
                },
                Term {
                    employee: "ben".into(),
                    run: "jan".into(),
                    times: 1,
                },
            ],
        });
        assert!(matches!(
            check(&request(
                vec![release("acct", jan.clone())],
                release("acct", feb.clone()),
                vec![]
            ))
            .unwrap(),
            Verdict::Allow { .. }
        ));
        match check(&request(
            vec![release("acct", jan)],
            release("acct", feb),
            vec![team],
        ))
        .unwrap()
        {
            Verdict::Refuse {
                exposed,
                already_exposed,
                ..
            } => {
                assert_eq!(
                    exposed
                        .iter()
                        .map(|e| e.employee.as_str())
                        .collect::<Vec<_>>(),
                    vec!["dee"]
                );
                assert_eq!(
                    already_exposed
                        .iter()
                        .map(|e| e.employee.as_str())
                        .collect::<Vec<_>>(),
                    vec!["cy"]
                );
            }
            other => panic!("{other:?}"),
        }
    }

    // A known raise size (March minus January) is a total with -1.
    #[test]
    fn a_known_raise_size_links_two_levels() {
        let jan = paid("jan", 1, &[("ada", "1"), ("ben", "2"), ("cy", "3")]);
        let mar = paid("mar", 3, &[("ada", "1b"), ("ben", "2")]);
        // Without it, Ada's new level hides Cy's leaving.
        assert!(matches!(
            check(&request(
                vec![release("acct", jan.clone())],
                release("acct", mar.clone()),
                vec![]
            ))
            .unwrap(),
            Verdict::Allow { .. }
        ));
        let raise = Known::Total(Total {
            total: vec![
                Term {
                    employee: "ada".into(),
                    run: "mar".into(),
                    times: 1,
                },
                Term {
                    employee: "ada".into(),
                    run: "jan".into(),
                    times: -1,
                },
            ],
        });
        assert!(matches!(
            check(&request(
                vec![release("acct", jan)],
                release("acct", mar),
                vec![raise]
            ))
            .unwrap(),
            Verdict::Refuse { .. }
        ));
    }

    #[test]
    fn known_totals_that_name_nothing_proved_or_are_out_of_bounds_are_rejected() {
        let jan = paid("jan", 1, &[("ada", "1"), ("ben", "2")]);
        let term = |employee: &str, run: &str, times: i64| Term {
            employee: employee.into(),
            run: run.into(),
            times,
        };
        for bad in [
            vec![term("ada", "feb", 1)],
            vec![term("zed", "jan", 1)],
            vec![term("ada", "jan", 0)],
            vec![term("ada", "jan", MAX_TIMES + 1)],
            vec![term("ada", "jan", i64::MIN)],
            vec![],
        ] {
            let req = request(
                vec![],
                release("acct", jan.clone()),
                vec![Known::Total(Total { total: bad.clone() })],
            );
            assert!(
                matches!(check(&req), Err(CoreError::InvalidRequest(_))),
                "{bad:?}"
            );
        }
        // Terms that cancel out say nothing, and a lone term is a whole salary.
        let cancel = Known::Total(Total {
            total: vec![term("ada", "two", 2), term("ada", "two", -2)],
        });
        let two = paid("two", 1, &[("ada", "1"), ("ben", "2")]);
        assert!(matches!(
            check(&request(vec![], release("acct", two.clone()), vec![cancel])).unwrap(),
            Verdict::Allow { .. }
        ));
        let lone = Known::Total(Total {
            total: vec![term("ada", "two", 3)],
        });
        match check(&request(vec![], release("acct", two), vec![lone])).unwrap() {
            Verdict::Refuse { exposed, .. } => assert_eq!(exposed[0].employee, "ben"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn known_facts_parse_from_json_in_both_shapes() {
        let req: Request = serde_json::from_value(serde_json::json!({
            "proposal": { "reader": "acct", "run": { "id": "jan", "period": 1, "payments": [
                { "employee": "ada", "pay": "x" }, { "employee": "ben", "pay": "y" }, { "employee": "cy", "pay": "z" } ] } },
            "known": [ "ada", { "total": [ { "employee": "ben", "run": "jan" }, { "employee": "cy", "run": "jan", "times": 2 } ] } ]
        }))
        .unwrap();
        assert_eq!(req.known.len(), 2);
        assert!(
            matches!(&req.known[1], Known::Total(t) if t.total[0].times == 1 && t.total[1].times == 2)
        );
        // An unknown field is refused, not ignored.
        assert!(serde_json::from_value::<Request>(serde_json::json!({
            "proposal": { "reader": "acct", "run": { "id": "jan", "period": 1, "payments": [ { "employee": "ada", "pay": "x", "raised": true } ] } }
        }))
        .is_err());
    }
}
