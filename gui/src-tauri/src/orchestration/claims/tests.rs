//! Refuse unsupported legacy or fabricated evidence even with a favorable assessor.
use super::*;
#[test]
fn an_unrelated_successful_check_and_a_misquoted_output_cannot_support_the_table() {
    let t = tempfile::tempdir().unwrap();
    let s = crate::orchestration::store::Store::open(t.path()).unwrap();
    let mut b = benchmark::case("supportedNull", &s);
    b.retained.get_mut("r1-execution").unwrap()["result"]["receipt"]["inputManifest"]["files"][0]
        ["contentHash"] = json!("another-sample");
    b.retained.get_mut("r1-execution").unwrap()["result"]["receipt"]["outputManifest"]["slope"] =
        json!(3);
    let r = assess(
        "v1".into(),
        ("Assessor", "child"),
        &[b.claim],
        &[b.input],
        &b.retained,
        vec![],
        true,
    )
    .unwrap();
    assert!(!r.supported);
    assert!(r.describe().contains("links the inspected data"));
    assert!(r
        .describe()
        .contains("disagrees with the cited execution output"));
}
#[test]
fn an_interpretation_needs_a_source_version_and_an_inspected_passage() {
    let mut input:Submission=serde_json::from_value(json!({"subject":0,"kind":"interpretation","claim":"The letter qualified the proposed reform.","scope":"This letter alone","verdict":"supported","inspections":[{"role":"passage","evidenceId":"r1-source1","location":"paragraph 2","observed":"The writer explicitly excepted existing leases."}],"objections":[]})).unwrap();
    let retained = BTreeMap::from([
        (
            "r1-source1".into(),
            json!({"kind":"researchSource","reference":{"kind":"source","id":"letter","revision":"rev1"},"object":{"access":"full","text":"Except existing leases."}}),
        ),
        (
            "r1-memo".into(),
            json!({"kind":"artifact","hash":"investigator-memo"}),
        ),
    ]);
    let grade = |input: &Submission| {
        assess(
            "round-1".into(),
            ("Challenger", "child"),
            std::slice::from_ref(&input.claim),
            std::slice::from_ref(input),
            &retained,
            vec![],
            true,
        )
    };
    assert!(grade(&input).unwrap().supported);
    let mut metadata = retained.clone();
    metadata.get_mut("r1-source1").unwrap()["object"]["access"] = json!("metadata");
    assert!(
        !assess(
            "round-1".into(),
            ("Challenger", "child"),
            std::slice::from_ref(&input.claim),
            std::slice::from_ref(&input),
            &metadata,
            vec![],
            true
        )
        .unwrap()
        .supported
    );
    input.inspections[0].evidence_id = "r1-memo".into();
    assert!(!grade(&input).unwrap().supported);
    input.inspections[0].evidence_id = "another-project".into();
    assert!(grade(&input).is_err());
    let mut forged = serde_json::to_value(&input).unwrap();
    forged["acceptedAt"] = json!(10);
    assert!(serde_json::from_value::<Submission>(forged).is_err());
}

#[test]
fn a_transcription_cannot_bridge_a_table_and_a_different_execution_result() {
    let t = tempfile::tempdir().unwrap();
    let s = crate::orchestration::store::Store::open(t.path()).unwrap();
    let mut b = benchmark::case("supportedNull", &s);
    for sign in [-1.0, 1.0] {
        b.input.comparison = Some(Comparison {
            reported: 0.0,
            reproduced: sign * 0.004,
            decimal_places: 2,
        });
        // The existing half-unit tolerance includes the boundary itself.
        for (captured, supported) in [
            (0.0049, true),
            (0.005, true),
            (0.0051, false),
            (0.008, false),
        ] {
            b.retained.get_mut("r1-execution").unwrap()["result"]["receipt"]["outputManifest"]
                ["slope"] = json!(sign * captured);
            let r = assess(
                "v1".into(),
                ("Assessor", "child"),
                std::slice::from_ref(&b.claim),
                std::slice::from_ref(&b.input),
                &b.retained,
                vec![],
                true,
            )
            .unwrap();
            assert_eq!(r.supported, supported, "{}", r.describe());
            if !supported {
                assert!(r
                    .describe()
                    .contains("differs from the cited execution output"));
            }
        }
    }
}

#[test]
fn an_imported_receipt_cannot_satisfy_the_checked_output() {
    let t = tempfile::tempdir().unwrap();
    let s = crate::orchestration::store::Store::open(t.path()).unwrap();
    let mut b = benchmark::case("supportedNull", &s);
    let grade = |b: &benchmark::Case| {
        assess(
            "v1".into(),
            ("Assessor", "child"),
            std::slice::from_ref(&b.claim),
            std::slice::from_ref(&b.input),
            &b.retained,
            vec![],
            true,
        )
        .unwrap()
    };
    assert!(grade(&b).supported);
    // The same completed receipt, copied from a coauthor's package.
    b.retained.get_mut("r1-execution").unwrap()["imported"] = json!(true);
    let r = grade(&b);
    assert!(!r.supported);
    let output = r.claims[0]
        .evidence
        .iter()
        .find(|e| e.inspection.role == Role::Output)
        .unwrap();
    assert_eq!(output.origin, Origin::ImportedExecution);
    assert!(!usable(Role::Output, Origin::ImportedExecution));
    let text = r.describe();
    assert!(
        text.contains("Missing inspection: checked output."),
        "{text}"
    );
    assert!(text.contains("No completed check links"), "{text}");
    // A local receipt that says so keeps counting.
    b.retained.get_mut("r1-execution").unwrap()["imported"] = json!(false);
    assert!(grade(&b).supported);
}
