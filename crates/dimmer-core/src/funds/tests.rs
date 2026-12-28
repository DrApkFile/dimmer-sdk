use super::*;

fn proof(reader: &str, threshold: u128, held: &[&str]) -> Question {
    Question::Funds(Proof {
        reader: reader.into(),
        threshold: Amount(threshold),
        nullifiers: vec![],
        held: held.iter().map(|n| (*n).into()).collect(),
    })
}

fn old_proof(reader: &str, threshold: u128, nullifiers: &[&str]) -> Question {
    Question::Funds(Proof {
        reader: reader.into(),
        threshold: Amount(threshold),
        nullifiers: nullifiers.iter().map(|n| (*n).into()).collect(),
        held: vec![],
    })
}

fn receipt(reader: &str, payment: &str, min: u128, note: Option<&str>) -> Question {
    Question::Receipt(Receipt {
        reader: reader.into(),
        payment: payment.into(),
        min: Amount(min),
        note: note.map(Into::into),
        exact: false,
    })
}

fn exact(reader: &str, payment: &str, amount: u128, note: Option<&str>) -> Question {
    Question::Receipt(Receipt {
        reader: reader.into(),
        payment: payment.into(),
        min: Amount(amount),
        note: note.map(Into::into),
        exact: true,
    })
}

fn request(proposal: Question, history: Vec<Question>, groups: Vec<Vec<String>>) -> Request {
    Request {
        proposal,
        max_balance: Amount(100_000),
        floor: Amount(10_000),
        unit: Amount(1),
        history,
        groups,
        receipts: Some(ReceiptSettings {
            max_payment: Amount(100_000),
            floor: Amount(5_000),
            unit: Amount(1),
        }),
    }
}

fn allowed(r: &Request) -> bool {
    matches!(check(r).unwrap(), Verdict::Allow { .. })
}

#[test]
fn two_readers_pinning_a_balance_are_refused_with_a_safe_threshold() {
    let r = request(
        old_proof("lender", 43_000, &["n1"]),
        vec![old_proof("landlord", 40_000, &["n1"])],
        vec![vec!["landlord".into()], vec!["lender".into()]],
    );
    assert_eq!(
        check(&r).unwrap(),
        Verdict::Refuse {
            group: vec!["landlord".into(), "lender".into()],
            safe_threshold: Some(Amount(40_000)),
        }
    );
}

#[test]
fn separate_readers_with_different_backing_notes_are_checked_apart() {
    let r = request(
        old_proof("lender", 43_000, &["n2"]),
        vec![old_proof("landlord", 40_000, &["n1"])],
        vec![vec!["landlord".into()], vec!["lender".into()]],
    );
    assert_eq!(
        check(&r).unwrap(),
        Verdict::Allow {
            group: vec!["lender".into()]
        }
    );
}

#[test]
fn without_configured_groups_everyone_is_one_group() {
    let r = request(
        proof("lender", 43_000, &[]),
        vec![proof("landlord", 40_000, &[])],
        vec![],
    );
    assert!(matches!(check(&r).unwrap(), Verdict::Refuse { .. }));
}

// The reproducer from the hunt, with every question recorded when asked.
#[test]
fn descending_questions_stop_at_the_floor_whatever_the_answers() {
    let mut history = vec![];
    let mut verdicts = vec![];
    for t in [40_000, 60_000, 55_000, 50_000, 45_000] {
        let r = request(proof("lender", t, &["n1"]), history.clone(), vec![]);
        let ok = allowed(&r);
        verdicts.push((t, ok));
        if ok {
            history.push(proof("lender", t, &["n1"]));
        }
    }
    // 55k would leave [55k, 60k) = 5,000; 50k leaves 10,000 on each side,
    // exactly the floor; 45k splits that and is refused.
    assert_eq!(
        verdicts,
        vec![
            (40_000, true),
            (60_000, true),
            (55_000, false),
            (50_000, true),
            (45_000, false)
        ]
    );
}

#[test]
fn a_question_links_through_every_note_held_when_asked() {
    // The landlord's question was asked while n1 and n2 were held; a yes
    // could have used n2, so the lender's question on n2 is in its group.
    let groups = vec![vec!["landlord".into()], vec!["lender".into()]];
    let r = request(
        proof("lender", 43_000, &["n2"]),
        vec![proof("landlord", 40_000, &["n1", "n2"])],
        groups.clone(),
    );
    assert!(!allowed(&r));
    // No common note: apart.
    let r = request(
        proof("lender", 43_000, &["n3"]),
        vec![proof("landlord", 40_000, &["n1", "n2"])],
        groups,
    );
    assert!(allowed(&r));
}

#[test]
fn two_amounts_inside_one_unit_are_not_merged() {
    // Unit 100: 10,030 and 10,070 used to round to the same step and pass,
    // leaving a 40-unit window. Steps now divide every amount asked.
    let mut r = request(
        proof("lender", 10_070, &[]),
        vec![proof("lender", 10_030, &[])],
        vec![],
    );
    r.unit = Amount(100);
    r.floor = Amount(1_000);
    r.receipts = None;
    assert!(!allowed(&r));
    // Whole units far apart still pass.
    let mut r = request(
        proof("lender", 12_000, &[]),
        vec![proof("lender", 10_000, &[])],
        vec![],
    );
    r.unit = Amount(100);
    r.floor = Amount(1_000);
    r.receipts = None;
    assert!(allowed(&r));
}

#[test]
fn amounts_too_precise_to_count_are_refused_with_a_whole_unit_offer() {
    let mut r = request(
        proof("lender", 40_000_000_000_000_000_000_001, &[]),
        vec![],
        vec![],
    );
    r.unit = Amount(1_000_000_000_000_000_000);
    r.max_balance = Amount(1_000_000_000_000_000_000_000_000_000);
    r.floor = Amount(5_000_000_000_000_000_000_000);
    r.receipts = None;
    assert_eq!(
        check(&r).unwrap(),
        Verdict::Refuse {
            group: vec!["lender".into()],
            safe_threshold: Some(Amount(40_000_000_000_000_000_000_000)),
        }
    );
}

#[test]
fn a_receipt_and_a_funds_question_together_pin_a_held_payment() {
    // Paid at least 30,000 into note n9, still held; then "at least 33,000?".
    let history = vec![receipt("lender", "pay1", 30_000, Some("n9"))];
    let r = request(
        proof("lender", 33_000, &["n1", "n9"]),
        history.clone(),
        vec![],
    );
    assert!(!allowed(&r), "would leave the payment in [30,000, 33,000)");
    // Each question alone is fine, and so is a balance question far enough
    // above: [30,000, 40,000) keeps 10,000 balances and 10,000 payments.
    assert!(allowed(&request(
        proof("lender", 33_000, &["n1", "n9"]),
        vec![],
        vec![]
    )));
    assert!(allowed(&request(
        proof("lender", 40_000, &["n1", "n9"]),
        history.clone(),
        vec![]
    )));
    // If the payment note is no longer held, the balance says nothing about it.
    assert!(allowed(&request(
        proof("lender", 33_000, &["n1"]),
        history,
        vec![]
    )));
}

#[test]
fn receipts_on_one_payment_stop_at_its_floor() {
    let mut history = vec![];
    let mut seen = vec![];
    for m in [50_000, 20_000, 30_000, 27_000] {
        let r = request(receipt("lender", "pay1", m, None), history.clone(), vec![]);
        let ok = allowed(&r);
        seen.push(ok);
        if ok {
            history.push(receipt("lender", "pay1", m, None));
        }
    }
    assert_eq!(seen, vec![true, true, true, false]);
    // Another payment is a different amount.
    assert!(allowed(&request(
        receipt("lender", "pay2", 25_000, None),
        history,
        vec![]
    )));
}

#[test]
fn readers_of_the_same_payment_are_linked() {
    let groups = vec![vec!["a".into()], vec!["b".into()]];
    let r = request(
        receipt("b", "pay1", 32_000, None),
        vec![receipt("a", "pay1", 30_000, None)],
        groups,
    );
    assert!(!allowed(&r));
}

#[test]
fn held_payments_never_held_together_are_refused() {
    let history = vec![
        receipt("lender", "pay1", 10_000, Some("n1")),
        receipt("lender", "pay2", 10_000, Some("n2")),
        proof("lender", 20_000, &["n1"]),
    ];
    let r = request(proof("lender", 20_000, &["n2"]), history.clone(), vec![]);
    assert!(!allowed(&r));
    // Held together once: fine.
    let r = request(proof("lender", 20_000, &["n1", "n2"]), history, vec![]);
    assert!(allowed(&r));
}

#[test]
fn receipts_need_settings() {
    let mut r = request(receipt("lender", "pay1", 1, None), vec![], vec![]);
    r.receipts = None;
    assert!(check(&r).is_err());
}

#[test]
fn units_with_held_payments_count_a_carry() {
    // Unit 1,000 (whole tokens of 1,000 base units): same pin as above.
    let mut r = request(
        proof("lender", 33_000_000, &["n9"]),
        vec![receipt("lender", "pay1", 30_000_000, Some("n9"))],
        vec![],
    );
    r.unit = Amount(1_000);
    r.max_balance = Amount(100_000_000);
    r.floor = Amount(1_000_000);
    r.receipts = Some(ReceiptSettings {
        max_payment: Amount(100_000_000),
        floor: Amount(5_000_000),
        unit: Amount(1_000),
    });
    assert!(!allowed(&r));
    if let Question::Funds(p) = &mut r.proposal {
        p.threshold = Amount(41_000_000);
    }
    assert!(allowed(&r));
}

// Soundness in raw units: whenever Dimmer allows, every transcript cell of
// the real (unrounded) amounts keeps both floors. Steps, carries and slack
// may make Dimmer refuse more, never less.
#[test]
fn never_allows_what_raw_amounts_would_break() {
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut next = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    let (mut allowed_n, mut refused_raw_ok, mut cases) = (0, 0, 0);
    for _ in 0..1500 {
        let unit = [1u128, 2, 3, 5][next(4) as usize];
        let max = 30 + next(40) as u128;
        let (fb, fp) = (1 + next(12) as u128, 1 + next(12) as u128);
        let held = next(2) == 0;
        let mut qs = vec![];
        for _ in 0..1 + next(4) {
            if next(2) == 0 {
                qs.push(proof(
                    "r",
                    next(max as u64 + 2) as u128,
                    if held { &["n9"] } else { &["n1"] },
                ));
            } else if next(4) == 0 {
                let a = next(max as u64 + 1) as u128;
                qs.push(exact("r", "pay", a, Some("n9")));
            } else {
                qs.push(receipt(
                    "r",
                    "pay",
                    next(max as u64 + 2) as u128,
                    Some("n9"),
                ));
            }
        }
        let proposal = qs.pop().unwrap();
        let r = Request {
            proposal,
            max_balance: Amount(max),
            floor: Amount(fb),
            unit: Amount(unit),
            history: qs,
            groups: vec![],
            receipts: Some(ReceiptSettings {
                max_payment: Amount(max),
                floor: Amount(fp),
                unit: Amount(unit),
            }),
        };
        let Ok(v) = check(&r) else { continue };
        cases += 1;
        let all: Vec<&Question> = r.history.iter().chain([&r.proposal]).collect();
        let linked = held && all.iter().any(|q| matches!(q, Question::Funds(_)));
        // Raw cells: (rest, pay) with rest + pay <= max when the payment is held.
        let mut cells: BTreeMap<Vec<bool>, (BTreeSet<u128>, BTreeSet<u128>)> = BTreeMap::new();
        // A shown amount is known to the group: only worlds with that amount.
        let shown = all.iter().find_map(|q| match q {
            Question::Receipt(x) if x.exact => Some(x.min.0),
            _ => None,
        });
        for rest in 0..=max {
            for pay in 0..=max {
                if shown.is_some_and(|a| a != pay) {
                    continue;
                }
                if linked && rest + pay > max {
                    continue;
                }
                let bal = if linked { rest + pay } else { rest };
                let key: Vec<bool> = all
                    .iter()
                    .map(|q| match q {
                        Question::Funds(p) => bal >= p.threshold.0,
                        Question::Receipt(x) if x.exact => pay == x.min.0,
                        Question::Receipt(x) => pay >= x.min.0,
                    })
                    .collect();
                let e = cells.entry(key).or_default();
                e.0.insert(bal);
                e.1.insert(pay);
            }
        }
        let has_funds = all.iter().any(|q| matches!(q, Question::Funds(_)));
        let has_receipt = all.iter().any(|q| matches!(q, Question::Receipt(_)))
            && !all
                .iter()
                .any(|q| matches!(q, Question::Receipt(x) if x.exact));
        let raw_ok = cells.values().all(|(b, p)| {
            (!has_funds || b.len() as u128 >= fb) && (!has_receipt || p.len() as u128 >= fp)
        });
        if matches!(v, Verdict::Allow { .. }) {
            allowed_n += 1;
            assert!(raw_ok, "allowed but raw cells break a floor: {r:?}");
        } else if raw_ok {
            refused_raw_ok += 1;
        }
    }
    println!("raw soundness: {cases} cases, {allowed_n} allowed, {refused_raw_ok} refused though raw amounts kept the floors");
    assert!(allowed_n > 200);
}

#[test]
fn a_shown_amount_counts_against_the_balance_it_is_part_of() {
    // A balance proof (or a receipt with the amount shown) of 30,000 on a
    // held note, then "at least 35,000?": a no pins the balance in
    // [30,000, 35,000), under the 10,000 floor.
    let history = vec![exact("lender", "note7", 30_000, Some("n7"))];
    assert!(!allowed(&request(
        proof("lender", 35_000, &["n7"]),
        history.clone(),
        vec![]
    )));
    assert!(allowed(&request(
        proof("lender", 40_000, &["n7"]),
        history.clone(),
        vec![]
    )));
    // The shown amount itself keeps no floor: the holder chose to show it.
    assert!(allowed(&request(
        exact("lender", "note8", 12_345, None),
        history,
        vec![]
    )));
}

// Review H1: a receipt for a payment that was held at an earlier funds
// question, asked after the note was spent (no note given), still counts.
#[test]
fn a_receipt_without_its_note_still_counts_where_another_question_named_it() {
    let history = vec![
        receipt("lender", "pay1", 10_000, Some("n9")),
        proof("lender", 33_000, &["n1", "n9"]),
    ];
    let r = request(receipt("lender", "pay1", 30_000, None), history, vec![]);
    assert!(!allowed(&r), "would leave the payment in [30,000, 33,000)");
}

// Review M3: ordinary shown amounts with Gloam's settings are not refused.
#[test]
fn shown_amounts_need_not_land_on_a_step() {
    let usdc = 1_000_000u128;
    let gloam = |proposal: Question, history: Vec<Question>| Request {
        proposal,
        max_balance: Amount(1_000_000_000 * usdc),
        floor: Amount(5_000 * usdc),
        unit: Amount(usdc),
        history,
        groups: vec![],
        receipts: Some(ReceiptSettings {
            max_payment: Amount(1_000_000_000 * usdc),
            floor: Amount(5_000 * usdc),
            unit: Amount(usdc),
        }),
    };
    assert!(allowed(&gloam(
        exact("r", "note1", 1_234_567_891, Some("n1")),
        vec![]
    )));
    // And it still counts against the balance: "at least 1,240?" would pin it.
    let history = vec![exact("r", "note1", 1_234_567_891, Some("n1"))];
    assert!(!allowed(&gloam(
        proof("r", 1_240 * usdc, &["n1"]),
        history.clone()
    )));
    assert!(allowed(&gloam(proof("r", 7_000 * usdc, &["n1"]), history)));
}

#[test]
fn an_offer_is_found_further_down_when_the_nearest_one_breaks() {
    // After "at least 33,000?" with a held payment, a receipt of 30,000 would
    // pin the payment; an offer at or below 28,000 keeps it.
    let history = vec![proof("lender", 33_000, &["n1", "n9"])];
    let r = request(
        receipt("lender", "pay1", 30_000, Some("n9")),
        history,
        vec![],
    );
    match check(&r).unwrap() {
        Verdict::Refuse {
            safe_threshold: Some(Amount(a)),
            ..
        } => assert!(a <= 28_000, "{a}"),
        v => panic!("{v:?}"),
    }
}

// Second review: payments no balance question held are checked on their own,
// so asking about many unrelated payments neither locks the group nor blows up.
#[test]
fn many_unrelated_payments_are_checked_one_by_one() {
    let mut history: Vec<Question> = (0..60)
        .map(|i| receipt("lender", &format!("pay{i}"), 20_000 + i as u128, None))
        .collect();
    history.push(proof("lender", 40_000, &["n1"]));
    let started = std::time::Instant::now();
    assert!(allowed(&request(
        receipt("lender", "pay61", 20_000, None),
        history.clone(),
        vec![]
    )));
    assert!(allowed(&request(
        proof("lender", 40_000, &["n1"]),
        history.clone(),
        vec![]
    )));
    // Each payment still keeps its own floor.
    assert!(!allowed(&request(
        receipt("lender", "pay3", 21_000, None),
        history,
        vec![]
    )));
    assert!(started.elapsed().as_secs() < 20);
}

// Checking an unheld payment on its own gives the same verdict as one model
// with everything in it, on small random histories.
#[test]
fn unheld_payments_apart_agree_with_one_model() {
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    let mut compared = 0;
    for _ in 0..300 {
        let mut history = Vec::new();
        for _ in 0..next(5) {
            let pay = format!("pay{}", next(3));
            let note = if pay == "pay0" && next(2) == 0 {
                Some("n9")
            } else {
                None
            };
            history.push(receipt("r", &pay, 1_000 * (5 + next(90) as u128), note));
        }
        for _ in 0..next(3) {
            let held: &[&str] = if next(2) == 0 { &["n1", "n9"] } else { &["n1"] };
            history.push(proof("r", 1_000 * (10 + next(90) as u128), held));
        }
        let proposal = if next(2) == 0 {
            receipt(
                "r",
                &format!("pay{}", next(3)),
                1_000 * (5 + next(90) as u128),
                None,
            )
        } else {
            proof("r", 1_000 * (10 + next(90) as u128), &["n1", "n9"])
        };
        let req = request(proposal.clone(), history.clone(), vec![]);
        let mut qs: Vec<&Question> = req.history.iter().collect();
        qs.push(&req.proposal);
        let (Ok(apart), Ok(together)) = (kept(&req, &qs), kept_together(&req, &qs)) else {
            continue;
        };
        assert_eq!(apart, together, "{:?}", req.history);
        compared += 1;
    }
    assert!(compared > 200, "{compared}");
}
