use super::*;

fn get(ids: &[&str]) -> ToolCall {
    ToolCall {
        tool: "GetReviewers".into(),
        queries: vec![],
        ids: ids.iter().map(|s| s.to_string()).collect(),
        kind: String::new(),
        group: String::new(),
    }
}

#[test]
fn prefetch_is_small_deterministic_and_covers_subject_and_method() {
    let text="# Abstract\nLabor economics: wages, employment and labor supply.\n# Identification\nWe use a difference-in-differences design with parallel trends, treatment timing, and control groups.";
    let first = RegistrySession::prefetch(text);
    let second = RegistrySession::prefetch(text);
    assert_eq!(first.prompt(), second.prompt());
    assert!(first.supplied.contains("subject_economics_labor"));
    assert!(first.supplied.contains("difference_in_differences"));
    assert!(first.supplied_cards().len() < 40);
    assert!(first.prompt().len() < 35_000);
    assert!(!first.prompt().contains("## Output"));
    assert!(directory().to_string().contains("Chemistry"));
}

#[test]
fn a_batch_can_discover_methods_outside_the_prefetched_subject() {
    let mut registry = RegistrySession::prefetch("Labor economics wages and employment.");
    let target = "crystallography_structure";
    assert!(!registry.supplied.contains(target));
    let result = registry
        .expand(&[
            ToolCall {
                tool: "SearchReviewers".into(),
                queries: vec!["X-ray crystallography structure diffraction refinement".into()],
                ids: vec![],
                kind: "method".into(),
                group: String::new(),
            },
            get(&["subject_economics_labor"]),
        ])
        .unwrap();
    assert_eq!(result["results"].as_array().unwrap().len(), 2);
    assert!(registry.supplied.contains(target));
    let mut schema =
        crate::auto_review::resolve_schema_catalogs(&crate::auto_review::orientation_schema())
            .unwrap();
    registry.restrict_schema(&mut schema);
    assert!(
        schema["properties"]["review_plan"]["properties"]["method_specialist_ids"]["items"]["enum"]
            .as_array()
            .unwrap()
            .contains(&json!(target))
    );
}

#[test]
fn invalid_batch_is_atomic_and_unseen_roles_cannot_be_selected() {
    let mut registry = RegistrySession::prefetch("Labor economics wages employment.");
    let before = registry.supplied.clone();
    assert!(registry
        .expand(&[
            get(&["crystallography_structure"]),
            get(&["uninstalled-role"])
        ])
        .is_err());
    assert_eq!(registry.supplied, before);
    assert!(registry
        .validate_selection(
            &json!({"review_plan":{"method_specialist_ids":["crystallography_structure"]}})
        )
        .is_err());
    assert!(registry
        .expand(&[ToolCall {
            tool: "SearchReviewers".into(),
            queries: vec!["x".repeat(2_001)],
            ids: vec![],
            kind: String::new(),
            group: String::new()
        }])
        .is_err());
    assert!(registry.expand(&[get(&["../../outside"])]).is_err());
    assert!(registry
        .expand(&[ToolCall {
            tool: "LaunchReviewer".into(),
            queries: vec![],
            ids: vec![],
            kind: String::new(),
            group: String::new()
        }])
        .is_err());
}

#[test]
fn snapshot_pins_only_selected_executable_modules() {
    let mut registry = RegistrySession::prefetch("Labor economics");
    registry
        .expand(&[get(&["subject_economics_labor", "formal_proofs"])])
        .unwrap();
    let orientation = json!({"review_plan":{"subject_specialist_ids":["subject_economics_labor"],"method_specialist_ids":["formal_proofs"]}});
    let snapshot = registry.snapshot(&orientation);
    assert_eq!(snapshot["catalog_revision"], catalog_revision());
    assert_eq!(snapshot["selected_modules"].as_array().unwrap().len(), 2);
    assert_eq!(
        snapshot["selected_modules"][1]["prompt"],
        crate::auto_review::copyable_specialist_step("formal_proofs")
            .unwrap()
            .prompt
    );
}

#[test]
fn methods_passages_start_at_headings_past_the_front_matter() {
    let sentence = "We use data from a model of labor supply and a method of moments.\n";
    let mut text = sentence.repeat(250);
    assert!(text.len() > 12_000);
    let body_start = text.len();
    text.push_str(&sentence.repeat(20));
    text.push_str("3. Data and Identification\n");
    text.push_str(&"Panel identification detail.\n".repeat(100));
    text.push_str("ESTIMATION\n");
    text.push_str(&"Estimator detail.\n".repeat(300));
    text.push_str("## Proofs\n");
    text.push_str(&"Proof detail.\n".repeat(500));
    text.push_str("12 models were estimated using the method above.\n");
    text.push_str("IV. Empirical Model\n");
    let queries = search::document_queries(&text);
    // Front matter, three non-overlapping heading passages, then the three
    // stratified passages. Body sentences that mention data or a model, the
    // ESTIMATION heading inside the Data passage, and a numbered sentence
    // never open a passage.
    let headings = &queries[1..queries.len() - 3];
    let starts = headings
        .iter()
        .map(|query| query.lines().next().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        starts,
        [
            "3. Data and Identification",
            "## Proofs",
            "IV. Empirical Model"
        ]
    );
    assert!(text.find("3. Data").unwrap() > body_start);
}

#[test]
fn methods_headings_are_heading_shaped_whole_words() {
    for heading in [
        "# Methods",
        "4.2 Model Setup",
        "II. Data",
        "Data and Methods",
        "EMPIRICAL STRATEGY",
    ] {
        assert!(search::is_methods_heading(heading), "{heading}");
    }
    for line in [
        "We use data from the survey.",
        "the model is estimated by",
        "# Metadata",
        "Remodeling Urban Housing",
        "Introduction",
        "Model setup is described in the appendix and the identification argument follows",
    ] {
        assert!(!search::is_methods_heading(line), "{line}");
    }
}
