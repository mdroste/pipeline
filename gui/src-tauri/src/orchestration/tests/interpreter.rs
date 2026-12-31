use super::*;

#[test]
fn strict_chain_roundtrip() {
    let c = chain(vec![delay("a")]);
    validate(&c).unwrap();
    let json = serde_json::to_string(&c).unwrap();
    let decoded: Chain = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, c);
}

#[test]
fn limits_match_the_builder_ranges() {
    // The automation builder offers these same maximums.
    let mut c = chain(vec![delay("a")]);
    c.limits.max_actions = 1024;
    c.limits.deadline_hours = 8760;
    validate(&c).unwrap();
    c.limits.max_actions = 1025;
    assert!(validate(&c).is_err());
    c.limits.max_actions = 1024;
    c.limits.deadline_hours = 8761;
    assert!(validate(&c).is_err());
}

#[test]
fn missing_findings_are_unknown() {
    let condition = Condition::LessThan {
        left: output("review", "/highPriorityCount"),
        right: 1.,
    };
    assert_eq!(condition.evaluate(&json!({}), &json!({})), Truth::Unknown);
    assert_eq!(
        condition.evaluate(&json!({"review":{"highPriorityCount":0}}), &json!({})),
        Truth::True
    );
}

#[test]
fn stopped_loop_never_dispatches_an_extra_revision() {
    let c = chain(vec![step(
        "loop",
        Action::Repeat {
            max_iterations: 3,
            until: Condition::Equals {
                left: output("review", "/complete"),
                right: json!(true),
            },
            steps: vec![delay("review")],
        },
    )]);
    let mut p = state::Progress::default();
    let Advance::Ready(first) = state::advance(&c, &mut p, &json!({})) else {
        panic!()
    };
    assert_eq!(first[0].address, "loop/0/review");
    done(&mut p, &first[0], json!({"complete":true}));
    assert!(matches!(
        state::advance(&c, &mut p, &json!({})),
        Advance::Finished
    ));
    assert_eq!(p.receipts.len(), 1);
}

#[test]
fn loop_limit_is_recorded_and_replay_does_not_rerun() {
    let c = chain(vec![step(
        "loop",
        Action::Repeat {
            max_iterations: 2,
            until: Condition::Equals {
                left: output("review", "/complete"),
                right: json!(true),
            },
            steps: vec![delay("review")],
        },
    )]);
    let mut p = state::Progress::default();
    for i in 0..2 {
        let Advance::Ready(ready) = state::advance(&c, &mut p, &json!({})) else {
            panic!()
        };
        assert_eq!(ready[0].address, format!("loop/{i}/review"));
        done(&mut p, &ready[0], json!({"complete":false}));
    }
    assert!(matches!(
        state::advance(&c, &mut p, &json!({})),
        Advance::Finished
    ));
    assert!(p.limit_reached);
    assert!(matches!(
        state::advance(&c, &mut p, &json!({})),
        Advance::Finished
    ));
}

fn while_limit_after_final_pass(result: Value) -> bool {
    let c = chain(vec![step(
        "loop",
        Action::While {
            max_iterations: 2,
            condition: Condition::Equals {
                left: output("review", "/open"),
                right: json!(true),
            },
            steps: vec![delay("review")],
        },
    )]);
    let inputs = json!({});
    // The first entry has nothing to read yet, so a seeded output opens the loop.
    let mut p = state::Progress {
        outputs: json!({"review":{"open":true}}),
        ..Default::default()
    };
    let Advance::Ready(first) = state::advance(&c, &mut p, &inputs) else {
        panic!()
    };
    done(&mut p, &first[0], json!({"open":true}));
    let Advance::Ready(second) = state::advance(&c, &mut p, &inputs) else {
        panic!()
    };
    assert_eq!(second[0].address, "loop/1/review");
    done(&mut p, &second[0], result);
    assert!(matches!(
        state::advance(&c, &mut p, &inputs),
        Advance::Finished
    ));
    let flagged = p.limit_reached;
    // Asking again spends nothing: no new step, and the result does not change.
    assert_eq!(p.actions, 0);
    assert!(matches!(
        state::advance(&c, &mut p, &inputs),
        Advance::Finished
    ));
    assert_eq!(p.limit_reached, flagged);
    flagged
}

#[test]
fn a_while_loop_reports_its_limit_only_when_the_last_pass_left_the_condition_open() {
    assert!(!while_limit_after_final_pass(json!({"open":false})));
    assert!(while_limit_after_final_pass(json!({"open":true})));
    // A condition that can't be read says nothing about having finished, and a
    // run that used to finish here still does.
    assert!(while_limit_after_final_pass(json!({})));
}

#[test]
fn parallel_branches_join_before_next_step() {
    let c = chain(vec![
        step(
            "parallel",
            Action::Parallel {
                branches: vec![vec![delay("a")], vec![delay("b")]],
            },
        ),
        delay("after"),
    ]);
    let mut p = state::Progress::default();
    let Advance::Ready(first) = state::advance(&c, &mut p, &json!({})) else {
        panic!()
    };
    assert_eq!(first.len(), 2);
    done(&mut p, &first[0], json!({}));
    let Advance::Ready(second) = state::advance(&c, &mut p, &json!({})) else {
        panic!()
    };
    assert_eq!(second.len(), 1);
    assert_eq!(second[0].step.id, "b");
    done(&mut p, &second[0], json!({}));
    let Advance::Ready(last) = state::advance(&c, &mut p, &json!({})) else {
        panic!()
    };
    assert_eq!(last[0].step.id, "after");
}

#[test]
fn condition_choice_is_persisted() {
    let c = chain(vec![step(
        "branch",
        Action::If {
            condition: Condition::Equals {
                left: Binding::Input {
                    key: "answer".into(),
                },
                right: json!(true),
            },
            then_steps: vec![delay("yes")],
            else_steps: vec![delay("no")],
        },
    )]);
    let mut p = state::Progress::default();
    assert!(matches!(
        state::advance(&c, &mut p, &json!({})),
        Advance::Attention(_)
    ));
    let Advance::Ready(a) = state::advance(&c, &mut p, &json!({"answer":true})) else {
        panic!()
    };
    assert_eq!(a[0].step.id, "yes");
    let Advance::Ready(b) = state::advance(&c, &mut p, &json!({"answer":false})) else {
        panic!()
    };
    assert_eq!(b[0].step.id, "yes");
}

#[test]
fn while_can_skip_its_body() {
    let c = chain(vec![step(
        "loop",
        Action::While {
            max_iterations: 2,
            condition: Condition::Equals {
                left: Binding::Input {
                    key: "continue".into(),
                },
                right: json!(true),
            },
            steps: vec![delay("work")],
        },
    )]);
    assert!(matches!(
        state::advance(
            &c,
            &mut state::Progress::default(),
            &json!({"continue":false})
        ),
        Advance::Finished
    ));
}

#[test]
fn foreach_binds_each_input_once() {
    let c = chain(vec![step(
        "items",
        Action::ForEach {
            input: Binding::Input {
                key: "papers".into(),
            },
            max_items: 2,
            steps: vec![delay("work")],
        },
    )]);
    let mut p = state::Progress::default();
    for (i, item) in ["a", "b"].iter().enumerate() {
        let Advance::Ready(ready) = state::advance(&c, &mut p, &json!({"papers":["a","b"]})) else {
            panic!()
        };
        assert_eq!(ready[0].inputs["item"], *item);
        assert_eq!(ready[0].inputs["index"], i);
        done(&mut p, &ready[0], json!({}));
    }
    assert!(matches!(
        state::advance(&c, &mut p, &json!({"papers":["changed"]})),
        Advance::Finished
    ));
}

#[test]
fn occurrence_session_is_a_valid_user_conditional_in_manual_and_scheduled_runs() {
    for occurrence_session in [None, Some("scheduled-session".into())] {
        for condition in [false, true] {
            let plan = chain(vec![step(
                "occurrenceSession",
                Action::If {
                    condition: Condition::Equals {
                        left: Binding::Literal {
                            value: json!(condition),
                        },
                        right: json!(true),
                    },
                    then_steps: vec![delay("yes")],
                    else_steps: vec![delay("no")],
                },
            )]);
            validate(&plan).unwrap();
            let mut progress = state::Progress {
                occurrence_session: occurrence_session.clone(),
                ..Default::default()
            };
            let Advance::Ready(ready) = state::advance(&plan, &mut progress, &json!({})) else {
                panic!("Expected branch")
            };
            assert_eq!(ready[0].step.id, if condition { "yes" } else { "no" });
        }
    }
}

#[test]
fn items_over_the_maximum_are_left_out_and_counted_once() {
    let c = chain(vec![step(
        "each",
        Action::ForEach {
            input: Binding::Input {
                key: "papers".into(),
            },
            max_items: 8,
            steps: vec![delay("read")],
        },
    )]);
    let inputs = json!({"papers":[1,2,3,4,5,6,7,8,9]});
    let mut p = state::Progress::default();
    for i in 0..8 {
        let Advance::Ready(ready) = state::advance(&c, &mut p, &inputs) else {
            panic!()
        };
        assert_eq!(ready[0].address, format!("each/{i}/read"));
        assert_eq!(ready[0].inputs["item"], i + 1);
        done(&mut p, &ready[0], json!({}));
    }
    assert!(matches!(
        state::advance(&c, &mut p, &inputs),
        Advance::Finished
    ));
    assert_eq!(p.items_left_out, 1);
    // A restart reads the shortened list back.
    let saved = serde_json::to_value(&p).unwrap();
    let mut p: state::Progress = serde_json::from_value(saved).unwrap();
    assert!(matches!(
        state::advance(&c, &mut p, &inputs),
        Advance::Finished
    ));
    assert_eq!(p.items_left_out, 1);
}

#[test]
fn a_step_that_reads_an_input_nobody_gave_is_refused_before_it_runs() {
    use crate::orchestration::commands::check_inputs;
    let ask = |prompt: &str| {
        chain(vec![step(
            "ask",
            Action::Workspace {
                prompt: prompt.into(),
                model: None,
                effort: None,
            },
        )])
    };
    let topic = ask("Summarise new work on {{input:topic}}");
    let refused = check_inputs(&topic, &Trigger::Now, &json!({})).unwrap_err();
    assert!(refused.contains("“topic”"), "{refused}");
    check_inputs(&topic, &Trigger::Now, &json!({"topic":"monopsony"})).unwrap();

    // An event schedule's runs get what happened; any other timing has none.
    let event = ask("Explain {{input:event#/summary}} for {{input:topic}}");
    let builds = Trigger::Event {
        on: EventMatch::Commits {},
        settle_seconds: 60,
    };
    let topic = json!({"topic":"monopsony"});
    check_inputs(&event, &builds, &topic).unwrap();
    assert!(check_inputs(&event, &builds, &json!({})).is_err());
    assert!(check_inputs(&event, &Trigger::Now, &topic).is_err());

    // For each item gives its steps `item`, and a checked input may be missing.
    let input = |key: &str| Binding::Input { key: key.into() };
    let guarded = chain(vec![
        step(
            "each",
            Action::ForEach {
                input: output("found", ""),
                max_items: 8,
                steps: ask("Read {{input:item}}").steps,
            },
        ),
        step(
            "maybe",
            Action::If {
                condition: Condition::Exists {
                    value: input("extra"),
                },
                then_steps: vec![step(
                    "send",
                    Action::Deliver {
                        input: input("extra"),
                    },
                )],
                else_steps: Vec::new(),
            },
        ),
    ]);
    check_inputs(&guarded, &Trigger::Now, &json!({})).unwrap();
}

/// The setup page asks for the names in the same cases, so it never leaves out
/// one that this check then refuses to start without.
#[test]
fn the_setup_page_and_the_start_check_need_the_same_inputs() {
    #[derive(serde::Deserialize)]
    struct Case {
        name: String,
        steps: Vec<Step>,
        required: std::collections::BTreeSet<String>,
    }
    let cases: Vec<Case> =
        serde_json::from_str(include_str!("../fixtures/named-inputs.json")).unwrap();
    for case in cases {
        let chain = chain(case.steps);
        validate(&chain).unwrap_or_else(|error| panic!("{}: {error}", case.name));
        assert_eq!(
            required_inputs(&chain).unwrap(),
            case.required,
            "{}",
            case.name
        );
    }
}

#[test]
fn input_guards_and_iteration_names_apply_only_where_they_hold() {
    use crate::orchestration::commands::check_inputs;
    let input = |key: &str| Binding::Input { key: key.into() };
    let exists = || Condition::Exists {
        value: input("paper"),
    };
    let ask = || {
        step(
            "ask",
            Action::Workspace {
                prompt: "Read {{input:paper}}".into(),
                model: None,
                effort: None,
            },
        )
    };
    let optional = step(
        "maybe",
        Action::If {
            condition: exists(),
            then_steps: vec![delay("wait")],
            else_steps: vec![],
        },
    );
    let missing = chain(vec![optional, ask()]);
    validate(&missing).unwrap();
    assert!(check_inputs(&missing, &Trigger::Now, &json!({})).is_err());
    let fallback = step(
        "send",
        Action::Deliver {
            input: Binding::FirstAvailable {
                values: vec![
                    input("paper"),
                    Binding::Literal {
                        value: json!("draft"),
                    },
                ],
            },
        },
    );
    assert!(check_inputs(&chain(vec![fallback, ask()]), &Trigger::Now, &json!({})).is_err());
    let guarded = chain(vec![step(
        "maybe",
        Action::If {
            condition: Condition::Not {
                condition: Box::new(exists()),
            },
            then_steps: vec![],
            else_steps: vec![ask()],
        },
    )]);
    check_inputs(&guarded, &Trigger::Now, &json!({})).unwrap();
    let any = chain(vec![step(
        "either",
        Action::If {
            condition: Condition::Any {
                conditions: vec![
                    exists(),
                    Condition::Exists {
                        value: input("other"),
                    },
                ],
            },
            then_steps: vec![ask()],
            else_steps: vec![],
        },
    )]);
    assert!(check_inputs(&any, &Trigger::Now, &json!({"other":1})).is_err());
    for name in ["item", "index"] {
        let outside = chain(vec![step("send", Action::Deliver { input: input(name) })]);
        assert!(check_inputs(&outside, &Trigger::Now, &json!({})).is_err());
    }
}
