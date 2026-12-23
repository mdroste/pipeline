use super::*;
use crate::pipeline::structured::{canonicalize, provider_schema};

fn output(id: &str, raw: Value) -> StepOutput {
    StepOutput {
        step_id: id.into(),
        raw_text: raw.to_string(),
        structured_json: true,
        ..Default::default()
    }
}

fn finding(id: &str, rank: usize, reviewer: &str) -> Value {
    json!({"id":id,"rank":rank,"title":id,"severity":"high","confidence":"medium","verification_status":"unverified","reviewer_ids":[reviewer],"problem":"A","consequence":"B","recommended_action":"C","evidence":[{"evidence_type":"document","page":1,"description":"First page","verification_status":"unverified"}]})
}

fn link(reviewer: &str, id: &str) -> Value {
    json!({"comment_id":format!("{reviewer}:1"),"disposition":"included","finding_ids":[id],"reason":"Distinct implication"})
}

#[test]
fn every_independent_pass_needs_a_disposition_even_when_comments_overlap() {
    let outputs = ["specialist/codex", "specialist/claude", "core"]
        .map(|name| output(name, json!({"findings":[{"title":"Issue"}]})));
    let reviewers = HashSet::from(["specialist".into(), "core".into()]);
    let inputs = inputs(outputs.iter(), &reviewers).unwrap();
    let mut result = json!({"schema_version":2,"findings":[finding("isolated",1,"specialist/codex"),finding("joint",2,"core")],
        "comment_dispositions":[link("specialist/codex","isolated"),link("specialist/claude","joint"),link("core","joint")]});
    assert!(check_comments(&inputs, &result.to_string()).is_err());
    result["findings"][1]["reviewer_ids"] = json!(["core", "specialist/claude"]);
    let valid = canonicalize(&schema(false), &result.to_string()).unwrap();
    assert_eq!(check_comments(&inputs, &valid).unwrap().len(), 3);
    for changed in [
        link("core", "missing"),
        link("specialist/claude", "joint"),
        json!({"comment_id":"core:1","disposition":"overflow","reason":"Too many","finding_ids":[]}),
    ] {
        let mut bad = result.clone();
        bad["comment_dispositions"][2] = changed;
        assert!(check_comments(&inputs, &bad.to_string()).is_err());
    }
    result["comment_dispositions"].as_array_mut().unwrap().pop();
    assert!(check_comments(&inputs, &result.to_string()).is_err());
}

#[test]
fn miscredited_findings_follow_the_comment_decisions_instead_of_being_rejected() {
    let outputs = ["specialist/codex", "specialist/claude", "core"]
        .map(|name| output(name, json!({"findings":[{"title":"Issue"}]})));
    let reviewers = HashSet::from(["specialist".into(), "core".into()]);
    let inputs = inputs(outputs.iter(), &reviewers).unwrap();
    let answer = |credits: [Value; 2], links: Value| {
        let mut value = json!({"schema_version":2,"findings":[finding("isolated",1,"core"),finding("joint",2,"core")],
            "comment_dispositions":links});
        for (finding, credit) in value["findings"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .zip(credits)
        {
            finding["reviewer_ids"] = credit;
        }
        canonicalize(&schema(false), &value.to_string()).unwrap()
    };
    let links = json!([
        link("specialist/codex", "isolated"),
        link("specialist/claude", "joint"),
        link("core", "joint")
    ]);
    // One credit is missing and one names a reviewer who said nothing of it.
    let wrong = answer(
        [json!(["core", "specialist/codex"]), json!(["core"])],
        links.clone(),
    );
    assert!(check_comments(&inputs, &wrong).is_err());
    let fixed = credit_reviewers(&inputs, wrong).unwrap();
    assert_eq!(check_comments(&inputs, &fixed).unwrap().len(), 3);
    let value: Value = serde_json::from_str(&fixed).unwrap();
    assert_eq!(
        value["findings"][0]["reviewer_ids"],
        json!(["specialist/codex"])
    );
    assert_eq!(
        value["findings"][1]["reviewer_ids"],
        json!(["specialist/claude", "core"])
    );

    // A correct answer is returned byte for byte, whatever its order.
    let right = answer(
        [
            json!(["specialist/codex"]),
            json!(["core", "specialist/claude"]),
        ],
        links,
    );
    assert_eq!(credit_reviewers(&inputs, right.clone()).unwrap(), right);

    // A finding no comment supports still fails: there is no one to credit.
    let unsupported = answer(
        [json!(["core"]), json!(["core"])],
        json!([
            link("specialist/codex", "joint"),
            link("specialist/claude", "joint"),
            link("core", "joint")
        ]),
    );
    let checked = credit_reviewers(&inputs, unsupported).unwrap();
    assert!(check_comments(&inputs, &checked)
        .unwrap_err()
        .contains("isolated"));
}

#[test]
fn topics_annotate_survivors_without_reordering_or_requiring_consensus() {
    let mut config = crate::pipeline_config::workflow_template().unwrap().config;
    config.steps = crate::auto_review::legacy_paper_steps();
    config.outputs.findings_step = "auto_validate".into();
    config.outputs.primary_step = "auto_validate".into();
    let mut specialist = crate::auto_review::copyable_specialist_step("formal_proofs").unwrap();
    specialist.id = "specialist".into();
    config.steps.push(specialist);
    let mut outputs = Vec::new();
    let mut findings = Vec::new();
    let mut links = Vec::new();
    for (i, (author, id)) in [
        ("specialist", "unique"),
        ("auto_consistency", "proof"),
        ("auto_exposition", "conditions"),
        ("auto_contribution", "also"),
    ]
    .into_iter()
    .enumerate()
    {
        outputs.push(output(author, json!({"findings":[{"title":id}]})));
        findings.push(finding(id, i + 1, author));
        links.push(link(author, id));
    }
    outputs.push(output(
        "auto_synthesis",
        json!({"schema_version":2,"findings":findings,"comment_dispositions":links}),
    ));
    findings.pop();
    let mut validation = json!({"schema_version":2,"findings":findings,
       "validation_dispositions":[{"finding_id":"also","disposition":"merged_into","merged_into":"unique","reason":"Same defect"}],
       "topic_index":[{"finding_id":"proof","topic":"Existence","short_title":"Proof"},
       {"finding_id":"conditions","topic":"Boundary values","short_title":"Boundary"},
       {"finding_id":"unique","topic":"Boundary values","short_title":"Interior solution"}]});
    let build = |value: &Value| {
        let mut all = outputs.clone();
        all.push(output("auto_validate", value.clone()));
        crate::findings::build_run_products(&config, &all)
            .findings
            .unwrap()
    };
    let set = build(&validation);
    assert_eq!(set.taxonomy, ["Boundary values", "Existence"]);
    assert_eq!(
        set.findings[0].reviewer_ids,
        ["specialist", "auto_contribution"]
    );
    assert_eq!(
        set.paper_review
            .as_ref()
            .unwrap()
            .comments
            .as_ref()
            .unwrap()
            .len(),
        4
    );
    let markdown = crate::findings::render_markdown(&set);
    assert!(markdown.contains("**#2. proof**"));
    assert!(markdown.contains("**#3. conditions**"));
    assert!(!markdown.contains("## "));
    let order: Vec<_> = crate::findings::display_order(&set)
        .into_iter()
        .map(|(_, f)| f.id.as_str())
        .collect();
    assert_eq!(order, ["unique", "proof", "conditions"]);
    validation["topic_index"][1]["finding_id"] = json!("proof");
    let fallback = build(&validation);
    assert!(fallback.taxonomy.is_empty());
    assert_eq!(markdown, crate::findings::render_markdown(&fallback));
    validation["topic_index"] = json!({"invalid":true});
    let schema = schema(true);
    assert!(canonicalize(&schema, &validation.to_string()).is_ok());
    validation["findings"][1]["rank"] = json!(42);
    assert!(canonicalize(&schema, &validation.to_string()).is_err());
}

#[test]
fn validation_ignores_blank_optional_evidence_strings_only() {
    let schema = schema(true);
    let mut response = json!({
        "schema_version": 2, "findings": [finding("proof", 1, "core")],
        "validation_dispositions": [
            {"finding_id": "proof", "disposition": "retained", "reason": "Confirmed"}
        ]
    });
    let original = canonicalize(&schema, &response.to_string()).unwrap();
    response["findings"][0]["evidence"][0]["query_id"] = json!("");
    assert_eq!(
        canonicalize(&schema, &response.to_string()).unwrap(),
        original
    );
    response["findings"][0]["evidence"][0]["call_id"] = json!("  ");
    response["findings"][0]["evidence"][0]["quote"] = json!("");
    assert_eq!(
        canonicalize(&schema, &response.to_string()).unwrap(),
        original
    );

    response["findings"][0]["evidence"][0]["page"] = json!("");
    assert!(canonicalize(&schema, &response.to_string())
        .unwrap_err()
        .contains("expected type integer"));
    response["findings"][0]["evidence"][0]["page"] = Value::Null;
    assert!(canonicalize(&schema, &response.to_string())
        .unwrap_err()
        .contains("needs a concrete"));
    response["findings"][0]["evidence"][0]["query_id"] = json!("search-1");
    let canonical = canonicalize(&schema, &response.to_string()).unwrap();
    assert!(canonical.contains("search-1"));
    response["findings"][0]["evidence"][0]["description"] = json!("");
    assert!(canonicalize(&schema, &response.to_string())
        .unwrap_err()
        .contains("description"));
}

#[test]
fn both_contracts_fit_all_transports_and_have_no_category_requirement() {
    for validation in [true, false] {
        let schema = schema(validation);
        provider_schema(&schema).unwrap();
        assert!(schema
            .pointer("/properties/findings/items/properties/category")
            .is_none());
        assert!(schema.pointer("/properties/taxonomy").is_none());
    }
}
