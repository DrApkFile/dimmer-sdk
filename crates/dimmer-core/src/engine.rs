//! One disclosure question, asked of Raspel.
//!
//! Every surface reduces to the same shape: a set of integer inputs, a box
//! or no domain, one reader scope with no bit budget, the values the reader
//! may see, and floors on how many values each protected input must keep.
//! The model is rendered to Raspel source with generated identifiers only
//! (never user text) and proven with `raspel::api::Checker`. Dimmer's models
//! are built to stay inside Raspel's solver-free fragments, so the solver
//! hook refuses: a model that would need Z3 is reported, never guessed.
use crate::error::CoreError;
use raspel::api::{self, Integers};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// A linear form over the model's inputs: sum of coefficient * input, plus a constant.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Linear {
    pub terms: Vec<(usize, i64)>,
    pub constant: i64,
}

impl Linear {
    pub fn input(index: usize) -> Self {
        Self {
            terms: vec![(index, 1)],
            constant: 0,
        }
    }

    pub fn sum(inputs: impl IntoIterator<Item = usize>) -> Self {
        Self {
            terms: inputs.into_iter().map(|i| (i, 1)).collect(),
            constant: 0,
        }
    }

    pub fn minus(mut self, other: &Linear) -> Self {
        self.terms.extend(other.terms.iter().map(|&(i, c)| (i, -c)));
        self.constant -= other.constant;
        self
    }

    fn render(&self) -> String {
        let mut parts: Vec<String> = self
            .terms
            .iter()
            .filter(|(_, c)| *c != 0)
            .map(|&(i, c)| {
                if c == 1 {
                    format!("v{i}")
                } else {
                    format!("v{i} * {c}")
                }
            })
            .collect();
        if self.constant != 0 || parts.is_empty() {
            parts.push(self.constant.to_string());
        }
        parts.join(" + ")
    }
}

/// A value the reader sees: a linear form, or whether an input is at least a literal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Observation {
    Value(Linear),
    AtLeast { input: usize, threshold: i64 },
}

impl Observation {
    fn render(&self) -> String {
        match self {
            Self::Value(form) => form.render(),
            Self::AtLeast { input, threshold } => format!("v{input} >= {threshold}"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Domain {
    /// Unbounded mathematical integers: the question is whether a value can be computed exactly.
    Unbounded,
    /// Every input lies in `0..=max`, as signed 64-bit integers.
    Bounded { max: i64 },
}

#[derive(Clone, Debug)]
pub struct Model {
    pub inputs: usize,
    pub domain: Domain,
    /// Facts the reader may hold (and check out against): permitted, never counted.
    pub permitted: Vec<Observation>,
    pub known: Vec<Linear>,
    pub observed: Vec<Observation>,
    /// (input, minimum number of values it must keep possible).
    pub floors: Vec<(usize, u64)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Kept,
    /// Index into `floors` of the first floor that breaks.
    Broken(usize),
}

struct Rendered {
    policy: String,
    program: String,
    floor_lines: Vec<usize>,
}

fn render(model: &Model) -> Rendered {
    render_with(model, true)
}

fn render_with(model: &Model, chain_sums: bool) -> Rendered {
    let mut policy = String::new();
    let mut program = String::new();
    let mut line = 0;
    let push = |text: &mut String, s: String, count: &mut usize| {
        *count += 1;
        text.push_str(&s);
        text.push('\n');
    };
    for i in 0..model.inputs {
        push(&mut policy, format!("input v{i}: Int;"), &mut line);
        writeln!(program, "input v{i}: Int;").unwrap();
    }
    if let Domain::Bounded { max } = model.domain {
        for i in 0..model.inputs {
            push(
                &mut policy,
                format!("assume v{i} >= 0 && v{i} <= {max};"),
                &mut line,
            );
        }
    }
    push(
        &mut policy,
        "observer reader budget unlimited;".into(),
        &mut line,
    );
    for fact in &model.known {
        push(
            &mut policy,
            format!("knows reader {};", fact.render()),
            &mut line,
        );
    }
    // Permitted totals are compiled into the same dense rows, so they are
    // chained the same way (see below), as policy bindings.
    let chain = chain_sums && matches!(model.domain, Domain::Unbounded);
    let mut allowed: Vec<BTreeMap<usize, i64>> = Vec::new();
    for fact in &model.permitted {
        let Some(form) = chain.then(|| plain_form(fact)).flatten() else {
            push(
                &mut policy,
                format!("allow reader {};", fact.render()),
                &mut line,
            );
            continue;
        };
        let k = allowed.len();
        let expression = shortest(&allowed, &form, "p");
        push(&mut policy, format!("let p{k} = {expression};"), &mut line);
        push(&mut policy, format!("allow reader p{k};"), &mut line);
        allowed.push(form);
    }
    let mut floor_lines = Vec::new();
    for &(input, count) in &model.floors {
        push(
            &mut policy,
            format!("retain reader {count} values of v{input};"),
            &mut line,
        );
        floor_lines.push(line);
    }
    // Unbounded models (payroll) observe long sums that mostly repeat the
    // one before (a month's totals share all but a few pay levels). Raspel
    // keeps a dense row per program instruction, so each total is written as
    // the nearest earlier one plus its difference when that is shorter. The
    // linear forms, and so Raspel's answer, are exactly the same.
    let mut named: Vec<BTreeMap<usize, i64>> = Vec::new();
    for o in &model.observed {
        let Some(form) = chain.then(|| plain_form(o)).flatten() else {
            writeln!(program, "reveal {} to reader;", o.render()).unwrap();
            continue;
        };
        let k = named.len();
        let expression = shortest(&named, &form, "o");
        writeln!(program, "let o{k} = {expression};").unwrap();
        writeln!(program, "reveal o{k} to reader;").unwrap();
        named.push(form);
    }
    Rendered {
        policy,
        program,
        floor_lines,
    }
}

/// How many earlier totals to compare against when writing a total as a difference.
const CHAIN_LOOKBACK: usize = 16;

/// A linear value with no constant, as merged coefficients, if it can be chained.
fn plain_form(o: &Observation) -> Option<BTreeMap<usize, i64>> {
    match o {
        Observation::Value(f) if f.constant == 0 => coefficients(f),
        _ => None,
    }
}

/// `form` written as the nearest of the last few `earlier` forms (named
/// `{prefix}{index}`) plus its difference, or in full when that is no shorter.
fn shortest(earlier: &[BTreeMap<usize, i64>], form: &BTreeMap<usize, i64>, prefix: &str) -> String {
    let base = earlier
        .iter()
        .enumerate()
        .rev()
        .take(CHAIN_LOOKBACK)
        .filter_map(|(b, e)| difference(e, form).map(|d| (b, d)))
        .min_by_key(|(_, d)| d.len());
    match base {
        Some((b, diff)) if diff.len() < form.len() => chained(&format!("{prefix}{b}"), &diff),
        _ => chained("", form),
    }
}

/// The form's terms merged by input, or None if a coefficient would leave
/// i64 or be i64::MIN (whose magnitude has no literal): such a form is
/// written out as summed instead.
fn coefficients(form: &Linear) -> Option<BTreeMap<usize, i64>> {
    let mut map = BTreeMap::new();
    for &(i, c) in &form.terms {
        let entry = map.entry(i).or_insert(0i64);
        *entry = entry.checked_add(c)?;
    }
    map.retain(|_, c| *c != 0);
    map.values().all(|&c| c != i64::MIN).then_some(map)
}

/// later - earlier, term by term (zeros dropped), or None under the same rule.
fn difference(
    earlier: &BTreeMap<usize, i64>,
    later: &BTreeMap<usize, i64>,
) -> Option<BTreeMap<usize, i64>> {
    let mut diff = later.clone();
    for (&i, &c) in earlier {
        let entry = diff.entry(i).or_insert(0);
        *entry = entry.checked_sub(c)?;
    }
    diff.retain(|_, c| *c != 0);
    diff.values().all(|&c| c != i64::MIN).then_some(diff)
}

/// `start` (a name, or nothing) followed by each term, written with + and -.
fn chained(start: &str, terms: &BTreeMap<usize, i64>) -> String {
    let mut out = start.to_string();
    for (&i, &c) in terms {
        let magnitude = c.unsigned_abs();
        let term = if magnitude == 1 {
            format!("v{i}")
        } else {
            format!("v{i} * {magnitude}")
        };
        if out.is_empty() {
            out = if c < 0 { format!("0 - {term}") } else { term };
        } else {
            out.push_str(if c < 0 { " - " } else { " + " });
            out.push_str(&term);
        }
    }
    if out.is_empty() {
        out.push('0');
    }
    out
}

fn integers(domain: Domain) -> Integers {
    match domain {
        Domain::Unbounded => Integers::Mathematical,
        Domain::Bounded { .. } => Integers::Machine,
    }
}

fn classify(message: String) -> CoreError {
    if message.contains("solver unavailable") || message.contains("cannot start Z3") {
        CoreError::SolverNeeded
    } else if message.starts_with("INCONCLUSIVE") || message.contains("INCONCLUSIVE") {
        CoreError::Inconclusive
    } else {
        CoreError::Internal(message)
    }
}

/// Ask Raspel whether every floor holds after the reader sees `observed`.
pub fn check(model: &Model) -> Result<Outcome, CoreError> {
    if model.inputs == 0 || model.inputs > crate::limits::MAX_INPUTS {
        return Err(CoreError::TooLarge);
    }
    if model.observed.is_empty() {
        return Ok(Outcome::Kept);
    }
    if let Domain::Bounded { .. } = model.domain {
        return check_bounded(model);
    }
    let rendered = render(model);
    explain(
        &rendered.policy,
        &rendered.program,
        integers(model.domain),
        &rendered.floor_lines,
    )
}

/// Ask Raspel about a model written out already, over bounded mathematical
/// integers, and trace a denial to the floor on `floor_lines`.
pub fn check_source(
    policy: &str,
    program: &str,
    floor_lines: &[usize],
) -> Result<Outcome, CoreError> {
    explain(policy, program, Integers::Mathematical, floor_lines)
}

fn explain(
    policy: &str,
    program: &str,
    integers: Integers,
    floor_lines: &[usize],
) -> Result<Outcome, CoreError> {
    let no_solver = |_: &str| -> Result<String, String> { Err("solver unavailable".into()) };
    let report = api::Checker::new(policy, integers)
        .and_then(|checker| checker.explain(program, &no_solver))
        .map_err(classify)?;
    if report.verdict == api::Verdict::Verified {
        return Ok(Outcome::Kept);
    }
    for line in &report.lines {
        if !line.starts_with("DENY reader | retain") {
            continue;
        }
        let at = line
            .split_once("(policy line ")
            .and_then(|(_, rest)| rest.split_once(')'))
            .and_then(|(n, _)| n.parse::<usize>().ok());
        if let Some(index) = at.and_then(|n| floor_lines.iter().position(|&l| l == n)) {
            return Ok(Outcome::Broken(index));
        }
    }
    Err(CoreError::Internal(format!(
        "unexpected denial: {}",
        report.lines.join(" / ")
    )))
}

/// Bounded inputs go to Raspel's local machine prover, which needs no solver
/// but answers only verified or denied. A denial is traced to the first floor
/// that fails on its own; if none fails alone, the floors only fail together
/// and the first is reported.
fn check_bounded(model: &Model) -> Result<Outcome, CoreError> {
    let verdict = |m: &Model| -> Result<api::Verdict, CoreError> {
        let rendered = render(m);
        api::Checker::new(&rendered.policy, Integers::Machine)
            .and_then(|checker| checker.check_machine(&rendered.program))
            .map_err(classify)
    };
    if verdict(model)? == api::Verdict::Verified {
        return Ok(Outcome::Kept);
    }
    let unfloored = Model {
        floors: vec![],
        ..model.clone()
    };
    if model.floors.is_empty() || verdict(&unfloored)? == api::Verdict::Denied {
        // The reader would see something it was never permitted: no floor to blame.
        return Err(CoreError::Internal("denied outside the floors".into()));
    }
    for k in 0..model.floors.len() {
        let one = Model {
            floors: vec![model.floors[k]],
            ..model.clone()
        };
        if verdict(&one)? == api::Verdict::Denied {
            return Ok(Outcome::Broken(k));
        }
    }
    Ok(Outcome::Broken(0))
}

/// Every floor that the observations break, found by removing the first
/// broken floor and asking again until the rest hold.
///
/// Over unbounded integers, whether a value can be worked out depends only
/// on the inputs linked to it by some observation or known fact, so the
/// model is split into linked parts first and each part asked on its own.
/// That keeps each question inside Raspel's solver-free limits (512 inputs)
/// for histories whose parts are smaller than the whole.
pub fn broken_floors(model: &Model) -> Result<Vec<usize>, CoreError> {
    match model.domain {
        Domain::Unbounded => {
            let mut broken = Vec::new();
            for (part, floor_index) in linked_parts(model) {
                broken.extend(broken_in(&part)?.into_iter().map(|k| floor_index[k]));
            }
            broken.sort_unstable();
            Ok(broken)
        }
        Domain::Bounded { .. } => broken_in(model),
    }
}

fn broken_in(model: &Model) -> Result<Vec<usize>, CoreError> {
    let mut remaining: Vec<usize> = (0..model.floors.len()).collect();
    let mut broken = Vec::new();
    loop {
        let trial = Model {
            floors: remaining.iter().map(|&i| model.floors[i]).collect(),
            ..model.clone()
        };
        match check(&trial)? {
            Outcome::Kept => return Ok(broken),
            Outcome::Broken(k) => broken.push(remaining.remove(k)),
        }
    }
}

fn inputs_of(o: &Observation) -> Vec<usize> {
    match o {
        Observation::Value(f) => f.terms.iter().map(|&(i, _)| i).collect(),
        Observation::AtLeast { input, .. } => vec![*input],
    }
}

fn renumber(f: &Linear, local: &[usize]) -> Linear {
    Linear {
        terms: f.terms.iter().map(|&(i, c)| (local[i], c)).collect(),
        constant: f.constant,
    }
}

fn renumber_obs(o: &Observation, local: &[usize]) -> Observation {
    match o {
        Observation::Value(f) => Observation::Value(renumber(f, local)),
        Observation::AtLeast { input, threshold } => Observation::AtLeast {
            input: local[*input],
            threshold: *threshold,
        },
    }
}

/// The model's linked parts, each with the original index of its floors.
/// Parts with no floor are dropped: nothing in them is asked about.
fn linked_parts(model: &Model) -> Vec<(Model, Vec<usize>)> {
    let n = model.inputs;
    let mut parent: Vec<usize> = (0..n).collect();
    fn root(parent: &mut [usize], mut x: usize) -> usize {
        while parent[x] != x {
            parent[x] = parent[parent[x]];
            x = parent[x];
        }
        x
    }
    let mut link = |ids: &[usize]| {
        for w in ids.windows(2) {
            let (a, b) = (root(&mut parent, w[0]), root(&mut parent, w[1]));
            parent[a] = b;
        }
    };
    for o in model.permitted.iter().chain(&model.observed) {
        link(&inputs_of(o));
    }
    for k in &model.known {
        link(&k.terms.iter().map(|&(i, _)| i).collect::<Vec<_>>());
    }
    let roots: Vec<usize> = (0..n).map(|i| root(&mut parent, i)).collect();
    let mut by_root: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, &r) in roots.iter().enumerate() {
        by_root.entry(r).or_default().push(i);
    }
    let mut parts = Vec::new();
    for members in by_root.values() {
        let floor_index: Vec<usize> = model
            .floors
            .iter()
            .enumerate()
            .filter(|(_, (input, _))| roots[*input] == roots[members[0]])
            .map(|(k, _)| k)
            .collect();
        if floor_index.is_empty() {
            continue;
        }
        let mut local = vec![usize::MAX; n];
        for (j, &i) in members.iter().enumerate() {
            local[i] = j;
        }
        let here = |o: &Observation| {
            inputs_of(o)
                .first()
                .is_some_and(|&i| roots[i] == roots[members[0]])
        };
        let part = Model {
            inputs: members.len(),
            domain: model.domain,
            permitted: model
                .permitted
                .iter()
                .filter(|o| here(o))
                .map(|o| renumber_obs(o, &local))
                .collect(),
            known: model
                .known
                .iter()
                .filter(|k| {
                    k.terms
                        .first()
                        .is_some_and(|&(i, _)| roots[i] == roots[members[0]])
                })
                .map(|k| renumber(k, &local))
                .collect(),
            observed: model
                .observed
                .iter()
                .filter(|o| here(o))
                .map(|o| renumber_obs(o, &local))
                .collect(),
            floors: floor_index
                .iter()
                .map(|&k| (local[model.floors[k].0], model.floors[k].1))
                .collect(),
        };
        parts.push((part, floor_index));
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_generated_identifiers_only() {
        let model = Model {
            inputs: 2,
            domain: Domain::Unbounded,
            permitted: vec![Observation::Value(Linear::sum([0, 1]))],
            known: vec![],
            observed: vec![Observation::Value(Linear::sum([0, 1]))],
            floors: vec![(0, 2), (1, 2)],
        };
        let r = render(&model);
        assert_eq!(
            r.policy,
            "input v0: Int;\ninput v1: Int;\nobserver reader budget unlimited;\nlet p0 = v0 + v1;\nallow reader p0;\nretain reader 2 values of v0;\nretain reader 2 values of v1;\n"
        );
        assert_eq!(r.floor_lines, vec![6, 7]);
        assert!(r
            .program
            .ends_with("let o0 = v0 + v1;\nreveal o0 to reader;\n"));
    }

    #[test]
    fn a_difference_of_two_totals_breaks_the_floor_without_a_solver() {
        let march = Linear::sum([0, 1]);
        let april = Linear::sum([0, 1, 2]);
        let model = Model {
            inputs: 3,
            domain: Domain::Unbounded,
            permitted: vec![
                Observation::Value(march.clone()),
                Observation::Value(april.clone()),
            ],
            known: vec![],
            observed: vec![Observation::Value(march), Observation::Value(april)],
            floors: vec![(0, 2), (1, 2), (2, 2)],
        };
        assert_eq!(check(&model), Ok(Outcome::Broken(2)));
        assert_eq!(broken_floors(&model), Ok(vec![2]));
    }

    #[test]
    fn thresholds_on_a_bounded_input_need_no_solver() {
        let mut model = Model {
            inputs: 1,
            domain: Domain::Bounded { max: 1000 },
            permitted: vec![Observation::Value(Linear::input(0))],
            known: vec![],
            observed: vec![
                Observation::AtLeast {
                    input: 0,
                    threshold: 500,
                },
                Observation::AtLeast {
                    input: 0,
                    threshold: 250,
                },
            ],
            floors: vec![(0, 250)],
        };
        assert_eq!(check(&model), Ok(Outcome::Kept));
        model.observed.push(Observation::AtLeast {
            input: 0,
            threshold: 375,
        });
        assert_eq!(check(&model), Ok(Outcome::Broken(0)));
    }

    #[test]
    fn an_unpermitted_observation_is_refused_not_blamed_on_a_floor() {
        let model = Model {
            inputs: 2,
            domain: Domain::Bounded { max: 10 },
            permitted: vec![Observation::AtLeast {
                input: 0,
                threshold: 1,
            }],
            known: vec![],
            observed: vec![Observation::Value(Linear::sum([0, 1]))],
            floors: vec![],
        };
        assert!(matches!(check(&model), Err(CoreError::Internal(_))));
    }

    // Exact rank over the rationals by fraction-free elimination; the
    // models here are small enough that i128 never comes near overflow.
    fn rank(mut rows: Vec<Vec<i128>>) -> usize {
        let cols = rows.first().map_or(0, Vec::len);
        let mut r = 0;
        for c in 0..cols {
            let Some(p) = (r..rows.len()).find(|&i| rows[i][c] != 0) else {
                continue;
            };
            rows.swap(r, p);
            for i in 0..rows.len() {
                if i != r && rows[i][c] != 0 {
                    let (a, b) = (rows[r][c], rows[i][c]);
                    let pivot = rows[r].clone();
                    for (v, p) in rows[i].iter_mut().zip(&pivot) {
                        *v = *v * a - p * b;
                    }
                    let g = rows[i].iter().fold(0i128, |g, &v| gcd(g, v.abs()));
                    if g > 1 {
                        rows[i].iter_mut().for_each(|v| *v /= g);
                    }
                }
            }
            r += 1;
        }
        r
    }

    fn gcd(a: i128, b: i128) -> i128 {
        if b == 0 {
            a
        } else {
            gcd(b, a % b)
        }
    }

    /// Raspel's verdict on random linear models (literal multipliers from
    /// -3 to 3, many observations, known facts) matches an independent exact
    /// answer: a value is pinned exactly when its unit vector lies in the
    /// span of everything the reader sees or knows.
    #[test]
    fn pinned_values_match_an_independent_rank_computation() {
        let mut x: u64 = 0x2545_f491_4f6c_dd1d;
        let mut next = |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x % n
        };
        let (mut checked, mut pinned, mut kept) = (0, 0, 0);
        for _ in 0..2000 {
            let inputs = 2 + next(5) as usize;
            let form = |next: &mut dyn FnMut(u64) -> u64| {
                let mut f = Linear::default();
                for i in 0..inputs {
                    let c = next(7) as i64 - 3;
                    if c != 0 && next(2) == 0 {
                        f.terms.push((i, c));
                    }
                }
                if f.terms.is_empty() {
                    f.terms
                        .push((next(inputs as u64) as usize, 1 + next(3) as i64));
                }
                f
            };
            let observed: Vec<Observation> = (0..1 + next(6))
                .map(|_| Observation::Value(form(&mut next)))
                .collect();
            let known: Vec<Linear> = (0..next(3)).map(|_| form(&mut next)).collect();
            let model = Model {
                inputs,
                domain: Domain::Unbounded,
                permitted: observed.clone(),
                known: known.clone(),
                observed: observed.clone(),
                floors: (0..inputs).map(|i| (i, 2)).collect(),
            };
            let row = |f: &Linear| {
                let mut v = vec![0i128; inputs];
                for &(i, c) in &f.terms {
                    v[i] += i128::from(c);
                }
                v
            };
            let mut seen: Vec<Vec<i128>> = known.iter().map(row).collect();
            let before = rank(seen.clone());
            let knowledge_pins: Vec<bool> = (0..inputs)
                .map(|i| {
                    let mut with = seen.clone();
                    with.push((0..inputs).map(|k| i128::from(k == i)).collect());
                    rank(with) == before
                })
                .collect();
            for o in &observed {
                if let Observation::Value(f) = o {
                    seen.push(row(f));
                }
            }
            let base = rank(seen.clone());
            let expected: Vec<usize> = (0..inputs)
                .filter(|&i| {
                    let mut with = seen.clone();
                    with.push((0..inputs).map(|k| i128::from(k == i)).collect());
                    rank(with) == base
                })
                .collect();
            // Raspel counts what the reader already knew against the floor too;
            // skip models where knowledge alone pins a value, which Dimmer
            // never asks (known values carry no floor).
            if knowledge_pins.iter().any(|&p| p) {
                continue;
            }
            let mut got = broken_floors(&model).unwrap();
            got.sort_unstable();
            assert_eq!(got, expected, "{}", render(&model).policy);
            checked += 1;
            if expected.is_empty() {
                kept += 1
            } else {
                pinned += 1
            }
        }
        // The draw must exercise both answers, not skip its way to a pass.
        assert!(
            checked >= 1000 && pinned >= 200 && kept >= 200,
            "{checked} {pinned} {kept}"
        );
    }

    // 600 inputs in two unlinked parts of 300: over Raspel's 512-input
    // solver-free limit as one model, decided when split. In each part,
    // pairwise sums plus one lone value pin everything in that part.
    #[test]
    fn unlinked_parts_are_decided_apart_beyond_the_single_model_limit() {
        let block = 300;
        let mut observed = Vec::new();
        for b in 0..2 {
            let base = b * block;
            for i in 0..block - 1 {
                observed.push(Observation::Value(Linear::sum([base + i, base + i + 1])));
            }
        }
        // Only the second part gets the value that unlocks it.
        observed.push(Observation::Value(Linear::input(block)));
        let model = Model {
            inputs: 2 * block,
            domain: Domain::Unbounded,
            permitted: observed.clone(),
            known: vec![],
            observed,
            floors: (0..2 * block).map(|i| (i, 2)).collect(),
        };
        let broken = broken_floors(&model).unwrap();
        assert_eq!(broken, (block..2 * block).collect::<Vec<_>>());
    }

    /// Totals that drift a few terms at a time, like monthly payroll, are
    /// written as differences; Raspel's answer must be the same as for the
    /// sums written out in full.
    #[test]
    fn totals_written_as_differences_get_the_same_answer() {
        let mut seed: u64 = 0x5eed_d1ff;
        let mut next = |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        let mut chained = 0;
        for _ in 0..300 {
            let inputs = 4 + next(40) as usize;
            let mut current: BTreeMap<usize, i64> = (0..inputs)
                .filter(|_| next(3) > 0)
                .map(|i| (i, 1))
                .collect();
            let mut observed = Vec::new();
            for _ in 0..1 + next(12) {
                for _ in 0..next(4) {
                    let i = next(inputs as u64) as usize;
                    let c = [-3i64, -1, 1, 2, 5][next(5) as usize];
                    *current.entry(i).or_insert(0) += c;
                }
                current.retain(|_, c| *c != 0);
                let terms: Vec<(usize, i64)> = current.iter().map(|(&i, &c)| (i, c)).collect();
                observed.push(Observation::Value(Linear { terms, constant: 0 }));
            }
            let model = Model {
                inputs,
                domain: Domain::Unbounded,
                permitted: observed.clone(),
                known: vec![],
                observed,
                floors: (0..inputs).map(|i| (i, 2)).collect(),
            };
            let answer = |r: &Rendered| {
                let no_solver =
                    |_: &str| -> Result<String, String> { Err("solver unavailable".into()) };
                api::Checker::new(&r.policy, Integers::Mathematical)
                    .and_then(|c| c.explain(&r.program, &no_solver))
                    .map(|report| {
                        (
                            report.verdict,
                            report
                                .lines
                                .into_iter()
                                .filter(|l| l.starts_with("DENY"))
                                .collect::<Vec<_>>(),
                        )
                    })
                    .map_err(|e| format!("{e:?}"))
            };
            let short = render_with(&model, true);
            let full = render_with(&model, false);
            if short.program.contains(" = o") && short.policy.contains(" = p") {
                chained += 1;
            }
            // Denials name policy lines, which move when totals are bound to
            // names; compare which floor each names.
            let floors = |r: &Rendered, lines: &Vec<String>| {
                lines
                    .iter()
                    .filter_map(|l| {
                        l.split_once("(policy line ")
                            .and_then(|(_, t)| t.split_once(')'))
                    })
                    .filter_map(|(n, _)| n.parse::<usize>().ok())
                    .map(|n| r.floor_lines.iter().position(|&f| f == n))
                    .collect::<Vec<_>>()
            };
            match (answer(&short), answer(&full)) {
                (Ok((va, la)), Ok((vb, lb))) => {
                    assert_eq!(va, vb, "{}", short.program);
                    assert_eq!(floors(&short, &la), floors(&full, &lb));
                }
                (a, b) => assert_eq!(a.is_ok(), b.is_ok(), "{a:?} / {b:?}"),
            }
        }
        assert!(chained >= 150, "only {chained} models used differences");
    }

    #[test]
    fn a_hundred_staff_for_three_years_is_decided_without_a_solver() {
        // Monthly runs, one raise a year per person (in a month depending on
        // them), one hire a quarter: one level per person per year.
        let staff = 100;
        let months = 36;
        let mut index: BTreeMap<(usize, usize), usize> = BTreeMap::new();
        let mut observed = Vec::new();
        for m in 0..months {
            let n = staff + m / 3;
            let mut terms = Vec::new();
            for k in 0..n {
                let key = (k, (m + k) / 12);
                let next_index = index.len();
                terms.push((*index.entry(key).or_insert(next_index), 1));
            }
            observed.push(Observation::Value(Linear { terms, constant: 0 }));
        }
        let inputs = index.len();
        let model = Model {
            inputs,
            domain: Domain::Unbounded,
            permitted: observed.clone(),
            known: vec![],
            observed,
            floors: (0..inputs).map(|i| (i, 2)).collect(),
        };
        assert!(broken_floors(&model).is_ok(), "{inputs} inputs");
    }
}
