//! End-to-end custom workflow with no built-in IDs or adaptive planner.
use super::super::step_call::is_cancellation_error;
use super::*;
use crate::findings::review;
use serde_json::{json, Value};

fn stage(id: &str, kind: &str, source: Option<&str>) -> StepConfig {
    let mut step = make_step(
        id,
        if source.is_some() {
            Phase::Sequential
        } else {
            Phase::Parallel
        },
    );
    step.agents = vec!["local".into()];
    step.prompt = format!("Task for {id}");
    step.output_schema = Some(json!({"type":"object","x-pipeline-schema":kind}));
    if kind == review::CHECK {
        step.output_schema.as_mut().unwrap()[review::SIZE] = json!(1)
    }
    if let Some(source) = source {
        step.context.include.push(ArtifactSelector::Step {
            step: source.into(),
            parts: vec![StepArtifactPart::Report],
            glob: String::new(),
        });
        step.prompt.push_str("\n{prior_outputs}");
    }
    step
}

fn design() -> PipelineConfig {
    let mut config = crate::pipeline_config::workflow_template().unwrap().config;
    config.steps = vec![
        stage("reader", review::COMMENTS, None),
        stage("referees", review::CHECK, Some("reader")),
        stage("desk", review::RANK, Some("referees")),
    ];
    config.outputs = Default::default();
    config.outputs.primary_step = "desk".into();
    config.outputs.findings_step = "desk".into();
    config.parallel_context_template = "{step_prompt}".into();
    config.orientation_schema = None;
    config
}

fn candidate(id: &str, rank: usize) -> Value {
    json!({"id":id,"rank":rank,"title":"Transfer amount","severity":"high","confidence":"high","verification_status":"unverified","reviewer_ids":["reader"],
        "problem":"The alternative calculation works.","consequence":"Qualification","recommended_action":"Give precision.",
        "evidence":[{"evidence_type":"document","page":2,"description":"Table","verification_status":"unverified"}]})
}

fn decision(id: &str) -> Value {
    json!({"finding_id":id,"severity":"medium","topic":"Transfers","short_title":"Precision"})
}

#[test]
fn ordering_cannot_change_prose_invent_candidates_or_drop_an_objection_silently() {
    let doc = json!({"schema_version":2,"findings":[candidate("a",1),candidate("b",2)],"comment_dispositions":[
        {"comment_id":"reader:3","disposition":"deferred","finding_ids":[],"reason":"Check page 3"}
    ]});
    let candidates = ranking::Candidates::read(&doc.to_string()).unwrap();
    let prompt: Value = serde_json::from_str(&candidates.editor_input()).unwrap();
    assert_eq!(prompt["check_notes"][0]["reason"], "Check page 3");
    assert!(prompt["findings"][0].get("rank").is_none());
    assert!(!prompt.to_string().contains("reader:3"));
    let apply = |selected: Vec<Value>, omitted: Vec<Value>| {
        candidates
            .apply(&json!({"selected":selected,"omitted":omitted,"priorities":["b"]}).to_string())
    };
    for bad in [
        vec![decision("b")],
        vec![decision("b"), decision("b")],
        vec![decision("a"), decision("b")],
        vec![decision("b"), decision("x")],
    ] {
        assert!(apply(bad, vec![]).is_err());
    }
    let merged = |to: &str| json!({"finding_id":"a","disposition":"merged_into","merged_into":to,"reason":"Same calculation"});
    assert!(apply(vec![decision("b")], vec![merged("x")]).is_err());
    let product: Value =
        serde_json::from_str(&apply(vec![decision("b")], vec![merged("b")]).unwrap()).unwrap();
    assert_eq!(product["findings"][0]["rank"], 1);
    assert_eq!(
        product["findings"][0]["problem"],
        doc["findings"][1]["problem"]
    );
    assert_eq!(
        product["validation_dispositions"][2]["disposition"],
        "deferred_manual_review"
    );
    assert_eq!(product["validation_dispositions"][0]["merged_into"], "b");
}

#[test]
fn reusable_stage_inputs_and_group_size_are_checked_before_execution() {
    let mut config = design();
    crate::pipeline_config::validate_runtime_config(&config).unwrap();
    let schema = config.steps[1].output_schema.as_mut().unwrap();
    schema[review::SIZE] = json!(0);
    assert!(crate::pipeline_config::validate_runtime_config(&config).is_err());
    config.steps[1].output_schema.as_mut().unwrap()[review::SIZE] = json!(4);
    config.steps[2].context = config.steps[1].context.clone();
    assert!(crate::pipeline_config::validate_runtime_config(&config).is_err());
}

#[test]
fn empty_reports_do_not_need_a_model_and_missing_reports_are_not_empty() {
    let config = design();
    let step = &config.steps[1];
    assert!(review_groups::Plan::new(step, &[]).is_err());
    let source = StepOutput {
        step_id: "reader".into(),
        raw_text: json!({"findings":[]}).to_string(),
        ..Default::default()
    };
    let plan = review_groups::Plan::new(step, &[source]).unwrap();
    assert!(plan.groups.is_empty());
    let result = plan.assemble(step, vec![]).unwrap();
    assert!(ranking::Candidates::read(&result.raw_text)
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn two_isolated_groups_publish_one_ranked_report_under_custom_step_ids() {
    let initial = |title: &str| json!({"title":title,"in_the_paper":"Claim","problem":"Compare totals","consequence":"Totals","what_would_help":"Reconcile","evidence":candidate("a",1)["evidence"]});
    let checked = json!({"schema_version":2,"findings":[candidate("precision",1)],"comment_dispositions":[
        {"comment_id":"reader:1","disposition":"included","finding_ids":["precision"],"reason":"Checked"}
    ]});
    let replies = vec![
        json!({"findings":[initial("ALPHA"),initial("BETA")]}),
        checked.clone(),
        checked,
        json!({"selected":[decision("precision")],"omitted":[],"priorities":[]}),
        json!({"selected":[decision("group-2-2"),decision("precision")],"omitted":[],"priorities":["group-2-2"]}),
    ];
    let responses = replies
        .into_iter()
        .map(|r| {
            let message = json!({"role":"assistant","content":r.to_string()});
            (
                200,
                json!({"choices":[{"finish_reason":"stop","message":message}],
                   "usage":{"prompt_tokens":6000,"completion_tokens":3}}),
            )
        })
        .collect();
    // Withhold the first checker response until both are in flight.
    let (url, server) =
        crate::pipeline::api_common::web_tests::server_with_barrier(responses, Some(2)).await;
    let settings = crate::settings::Settings {
        preferred_provider: "local".into(),
        local_base_url: url,
        local_model: "fixture".into(),
        max_workers: 2,
        max_retries: 1,
        ..Default::default()
    };
    let config = design();
    let dir = tempfile::tempdir().unwrap();
    let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
    let scope = crate::run_scope::ActiveScope::begin("grouped-review");
    let result = crate::run_scope::scoped(scope.scope().clone(), async {
        let _guard = crate::review_run::settings::freeze_for_run(settings.clone());
        let empty = Default::default();
        execute_steps(ExecutionRequest {
            app: &app,
            config: &config,
            variables: &empty,
            extra_inputs: &empty,
            extra_input_sources: &empty,
            preloaded: &Default::default(),
            write_dir: dir.path().to_str(),
            settings: &settings,
            author_note: Some("Check totals"),
            sources: ExecutionSources {
                orientation_path: "",
                orientation_value: &Value::Null,
                paper_text_path: "",
                document_bundle_path: "",
                source_path: "",
                paper_type: "",
                survey_hint: "",
            },
        })
        .await
        .unwrap()
    })
    .await;
    assert!(result.failed_steps.is_empty(), "{:?}", result.failed_steps);
    assert_eq!(result.outputs.len(), 3);
    assert_eq!(result.outputs[1].calls.len(), 2);
    assert_eq!(result.outputs[1].output_tokens, 6);
    let products = crate::findings::build_run_products(&config, &result.outputs);
    let set = products.findings.unwrap();
    assert_eq!(set.findings[0].id, "group-2-2");
    assert_eq!(set.findings[0].priority, "medium");
    let index = set.paper_review.unwrap();
    assert_eq!(index.priorities, ["group-2-2"]);
    let comments = index.comments.unwrap();
    assert_eq!(comments[1].comment_id, "reader:2");
    assert_eq!(comments[1].finding_ids, ["group-2-2"]);
    let requests = server.await.unwrap();
    for request in &requests[1..3] {
        let prompt = request["messages"].to_string();
        assert_ne!(prompt.contains("ALPHA"), prompt.contains("BETA"));
        assert!(prompt.contains("Check totals"));
    }
    let editor = requests[3]["messages"].to_string();
    assert!(editor.contains("The alternative calculation works."));
    assert!(!editor.contains("comment_dispositions"));
    assert!(!editor.contains("reviewer_ids"));
    assert!(requests[4]["messages"]
        .to_string()
        .contains("Missing editorial decisions"));
}

fn chat(content: &Value) -> Value {
    json!({"choices":[{"finish_reason":"stop","message":{"role":"assistant","content":content.to_string()}}],
        "usage":{"prompt_tokens":6000,"completion_tokens":3}})
}

fn comment(title: &str) -> Value {
    json!({"title":title,"in_the_paper":"Claim","problem":"Compare totals","consequence":"Totals",
        "what_would_help":"Reconcile","evidence":candidate("a",1)["evidence"]})
}

fn checked() -> Value {
    json!({"schema_version":2,"findings":[candidate("precision",1)],"comment_dispositions":[
        {"comment_id":"reader:1","disposition":"included","finding_ids":["precision"],"reason":"Checked"}
    ]})
}

async fn run_design(settings: &crate::settings::Settings, key: &str) -> ExecutionResult {
    let config = design();
    let dir = tempfile::tempdir().unwrap();
    let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
    let scope = crate::run_scope::ActiveScope::begin(key);
    crate::run_scope::scoped(scope.scope().clone(), async {
        let _guard = crate::review_run::settings::freeze_for_run(settings.clone());
        let empty = Default::default();
        execute_steps(ExecutionRequest {
            app: &app,
            config: &config,
            variables: &empty,
            extra_inputs: &empty,
            extra_input_sources: &empty,
            preloaded: &Default::default(),
            write_dir: dir.path().to_str(),
            settings,
            author_note: None,
            sources: ExecutionSources {
                orientation_path: "",
                orientation_value: &Value::Null,
                paper_text_path: "",
                document_bundle_path: "",
                source_path: "",
                paper_type: "",
                survey_hint: "",
            },
        })
        .await
        .unwrap()
    })
    .await
}

/// A local provider that answers each model call by what its request
/// contains, and never answers one that contains `hang`.
fn routed_provider(replies: Vec<(&'static str, Value)>, hang: &'static str) -> String {
    use std::io::{BufRead, Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        let mut parked = Vec::new();
        for stream in listener.incoming() {
            let Ok(stream) = stream else { break };
            let mut reader = std::io::BufReader::new(stream);
            let mut first = String::new();
            if reader.read_line(&mut first).is_err() {
                continue;
            }
            let mut length = 0;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse::<usize>().unwrap_or(0);
                }
            }
            let reply = if first.starts_with("GET") {
                // vLLM is given several calls at once, as other providers are.
                json!({"data": [{"id": "fixture", "owned_by": "vllm"}]})
            } else {
                let mut body = vec![0; length];
                if reader.read_exact(&mut body).is_err() {
                    continue;
                }
                let body = String::from_utf8_lossy(&body).into_owned();
                if body.contains(hang) {
                    parked.push(reader);
                    continue;
                }
                let Some((_, reply)) = replies.iter().find(|(needle, _)| body.contains(needle))
                else {
                    continue;
                };
                chat(reply)
            }
            .to_string();
            let _ = write!(
                reader.into_inner(),
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                reply.len()
            );
        }
    });
    format!("http://{address}/v1")
}

/// A group that fails stops the step, and the step keeps the usage of the
/// groups that finished as well as the one that failed.
#[tokio::test]
async fn a_failed_comment_group_fails_the_step_and_keeps_every_groups_usage() {
    let responses = [
        json!({"findings":[comment("ALPHA"),comment("BETA")]}),
        checked(),
        json!({"unexpected":true}),
        // The same answer, asked for once more in its format.
        json!({"unexpected":true}),
    ]
    .iter()
    .map(|reply| (200, chat(reply)))
    .collect();
    let (url, server) =
        crate::pipeline::api_common::web_tests::server_with_barrier(responses, None).await;
    let settings = crate::settings::Settings {
        preferred_provider: "local".into(),
        local_base_url: url,
        local_model: "fixture".into(),
        // One group at a time, so the first finishes before the second fails.
        max_workers: 1,
        max_retries: 0,
        ..Default::default()
    };
    let result = run_design(&settings, "failed-group-usage").await;
    assert_eq!(result.outputs.len(), 1, "only the reader produced output");
    let [failure, _unstarted] = &result.failed_steps[..] else {
        panic!("{:?}", result.failed_steps);
    };
    assert_eq!(failure.step_id, "referees");
    assert!(!is_cancellation_error(&failure.error), "{}", failure.error);
    assert_eq!(failure.calls.len(), 2);
    assert_eq!(
        failure.calls.iter().map(|c| c.output_tokens).sum::<u64>(),
        9
    );
    // The ranking step never ran.
    assert_eq!(server.await.unwrap().len(), 4);
}

/// The first failing group cancels the step's pass, so a group still waiting
/// on its provider stops instead of holding the run open.
#[tokio::test]
async fn a_failed_comment_group_stops_the_groups_still_running() {
    let url = routed_provider(
        vec![
            (
                "Task for reader",
                json!({"findings":[comment("ALPHA"),comment("BETA")]}),
            ),
            ("ALPHA", json!({"unexpected":true})),
        ],
        "BETA",
    );
    let settings = crate::settings::Settings {
        preferred_provider: "local".into(),
        local_base_url: url,
        local_model: "fixture".into(),
        max_workers: 2,
        max_retries: 0,
        ..Default::default()
    };
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(60),
        run_design(&settings, "failed-group-stops-others"),
    )
    .await
    .expect("a failed group must stop the others");
    let [failure, _unstarted] = &result.failed_steps[..] else {
        panic!("{:?}", result.failed_steps);
    };
    assert_eq!(failure.step_id, "referees");
    // The reported error is the failure, not the stop it caused.
    assert!(!is_cancellation_error(&failure.error), "{}", failure.error);
    // Its answer and the request for it in the right format.
    assert!(failure.calls.iter().any(|call| call.output_tokens == 6));
}

/// The ranking editor sees checked candidates without reviewer credits,
/// provisional ranks or comment decisions, so no readable file may hold them.
#[test]
fn the_ranking_view_holds_no_copy_of_the_checked_report() {
    let config = design();
    let rank = &config.steps[2];
    let checked = StepOutput {
        step_id: "referees".into(),
        step_label: "Referees".into(),
        phase: "sequential".into(),
        structured_json: true,
        raw_text: checked().to_string(),
        ..Default::default()
    };
    let outputs = Arc::new(vec![checked]);
    let resolved = resolve_artifact_context(
        rank,
        ArtifactRuntime {
            orientation_path: "",
            paper_text_path: "",
            document_bundle_path: "",
            source_path: "",
            extra_inputs: &Default::default(),
            extra_input_sources: &Default::default(),
            outputs: &outputs,
            run_artifact_dir: None,
            context_pool: &Default::default(),
        },
    )
    .unwrap();
    // The host still reads the original for attribution and manual checks.
    assert!(resolved.prior_outputs[0].raw_text.contains("reviewer_ids"));
    assert!(!resolved.manifest.contains("Upstream report"));
    fn files(dir: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                files(&path, found);
            } else {
                found.push(path);
            }
        }
    }
    let mut found = Vec::new();
    files(resolved._view.path(), &mut found);
    for path in found {
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(
            !text.contains("reviewer_ids") && !text.contains("comment_dispositions"),
            "{}",
            path.display()
        );
    }
}

fn minor(i: usize) -> Value {
    let word = [
        "apple",
        "orange",
        "pineapple",
        "lemon",
        "cherry",
        "raspberry",
    ][i];
    json!({"title":format!("Clarify {word}"),"risk":"local","counterevidence":"The following paragraph defines this term.","remaining_check":"",
        "problem":"The label is ambiguous.","consequence":"The reader has to search for its definition.","what_would_help":"Define it earlier.","in_the_paper":"The opening sentence names a series.",
        "evidence":[{"evidence_type":"document","page":i+1,"quote":format!("The original series is named {word} in this sentence."),"description":"Opening sentence","verification_status":"unverified"}]})
}

#[test]
fn selective_review_keeps_lineage_and_audits_minor_repairs() {
    let mut workflow = design();
    let step = &mut workflow.steps[1];
    step.output_schema.as_mut().unwrap()[review::MODE] = json!("selective");
    let raw = (0..6).map(minor).collect::<Vec<_>>();
    let input = raw
        .iter()
        .enumerate()
        .map(|(i, v)| {
            format!(
                "<!-- PAGE {} -->\n{}\n",
                i + 1,
                v["evidence"][0]["quote"].as_str().unwrap()
            )
        })
        .collect::<String>();
    let index = crate::pipeline::review_context::Index::build(&input);
    let source = StepOutput {
        step_id: "reader".into(),
        raw_text: json!({"findings":raw}).to_string(),
        ..Default::default()
    };
    let plan =
        review_groups::Plan::prepare(step, std::slice::from_ref(&source), Some(&index)).unwrap();
    assert_eq!((plan.groups.len(), plan.retained.len()), (1, 5));
    assert!(plan.groups[0][0].raw_text.contains("cherry"));
    let result=plan.assemble(step,vec![StepOutput{raw_text:json!({"schema_version":2,"findings":[candidate("local-1",1)],"comment_dispositions":[{"comment_id":"reader:1","disposition":"included","finding_ids":["local-1"],"reason":"Checked"}]}).to_string(),..Default::default()}]).unwrap();
    let output: Value = serde_json::from_str(&result.raw_text).unwrap();
    assert_eq!(output["comment_dispositions"][0]["comment_id"], "reader:5");
    assert_eq!(output["findings"].as_array().unwrap().len(), 6);
    assert!(ranking::Candidates::read(&result.raw_text).is_ok());
    let legacy = review_groups::Plan::new(step, &[source]).unwrap();
    assert!(legacy.retained.is_empty());
}

#[test]
fn mismatches_risks_and_unresolved_items_always_get_independent_checks() {
    let index = crate::pipeline::review_context::Index::build(
        "<!-- PAGE 1 -->\nThe original series is named apple in this sentence.",
    );
    let mut step = design().steps[1].clone();
    step.output_schema.as_mut().unwrap()[review::MODE] = json!("selective");
    for key in ["risk", "remaining_check", "quote", "arithmetic", "asset_id"] {
        let mut row = minor(0);
        match key {
            "quote" | "asset_id" => row["evidence"][0][key] = json!("mismatch"),
            "risk" => row[key] = json!("material"),
            _ => row[key] = json!("1 - 1 = 1"),
        }
        let source=StepOutput{step_id:"reader".into(),raw_text:json!({"findings":[row],"sources":[{"evidence_type":"external","doi":"10.00/example","quote":"Contrary evidence."}]}).to_string(),..Default::default()};
        let plan = review_groups::Plan::prepare(&step, &[source], Some(&index)).unwrap();
        assert!(plan.retained.is_empty());
        assert!(plan.packets[0].contains("Contrary evidence."));
        if key == "arithmetic" {
            assert!(plan.packets[0].contains("arithmetic differs"));
        }
    }
}

#[test]
fn portable_modes_validate_and_resolve_without_extra_provider_keywords() {
    let mut config = design();
    for (n, mode) in [
        (0, "challenge"),
        (0, "sources"),
        (0, "compact"),
        (1, "selective"),
        (1, "focused"),
    ] {
        config.steps[n].output_schema.as_mut().unwrap()[review::MODE] = json!(mode);
        crate::pipeline_config::validate_runtime_config(&config).unwrap();
        let resolved = super::super::outputs::effective_output_schema(&config.steps[n])
            .unwrap()
            .unwrap();
        assert!(resolved.get(review::MODE).is_none());
        if n == 0 {
            assert!(resolved
                .pointer("/properties/findings/items/properties/counterevidence")
                .is_some());
            assert_eq!(
                resolved.pointer("/properties/sources").is_some(),
                mode == "sources"
            );
        }
    }
    config.steps[1].output_schema.as_mut().unwrap()[review::MODE] = json!("compact");
    assert!(crate::pipeline_config::validate_runtime_config(&config).is_err());
}

/// Offline replay fixture: a private temporary folder containing a captured
/// bundle, its exact extraction, orientation, and selected reviewer outputs.
/// The caller can measure the projections with the provider's tokenizer.
#[test]
#[ignore = "Needs a local, user-selected document and reviewer outputs"]
fn replay_review_evidence() {
    let root = std::path::PathBuf::from(std::env::var_os("PIPELINE_REVIEW_SAMPLE").unwrap());
    let read = |name: &str| std::fs::read_to_string(root.join(name)).unwrap();
    let save = |name: &str, text: &str| {
        use std::io::Write;
        std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(root.join(name))
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap()
    };
    let bundle: crate::document_bundle::DocumentBundle =
        serde_json::from_str(&read("bundle.json")).unwrap();
    bundle.validate().unwrap();
    // Optionally replay the saved publication's quote locators. Compare
    // statuses only. No model output is edited or source file opened.
    if root.join("citations.json").is_file() {
        use crate::pipeline::analyzers::quotes::{verify_evidence, DocumentIndex};
        let index = DocumentIndex::from_bundle(&bundle);
        let citations: Vec<crate::models::FindingEvidence> =
            serde_json::from_str(&read("citations.json")).unwrap();
        let statuses: Vec<_> = citations
            .iter()
            .map(|e| verify_evidence(&index, e, &mut |_| None).status)
            .collect();
        save("statuses.json", &json!(statuses).to_string());
    }
    let document = bundle.to_markdown_with_text(&read("paper.md"));
    let survey: Value = serde_json::from_str(&read("orientation.json")).unwrap();
    let outputs: Vec<StepOutput> = serde_json::from_str(&read("reviewers.json")).unwrap();
    let mut step = design().steps[1].clone();
    step.context.include = outputs
        .iter()
        .map(|o| ArtifactSelector::Step {
            step: o.step_id.clone(),
            parts: vec![StepArtifactPart::Report],
            glob: String::new(),
        })
        .collect();
    step.context.include.push(ArtifactSelector::Primary {
        parts: vec![
            crate::pipeline_config::PrimaryArtifactPart::Text,
            crate::pipeline_config::PrimaryArtifactPart::Visuals,
            crate::pipeline_config::PrimaryArtifactPart::Structure,
        ],
    });
    let schema = step.output_schema.as_mut().unwrap();
    schema[review::SIZE] = json!(14);
    schema[review::MODE] = json!("selective");
    let pool = crate::pipeline::context_cache::PreparedContextPool::default();
    save("captured.md", &document);
    let file = root.join("captured.md");
    let path = file.to_str().unwrap();
    let index = pool.review_index(path).unwrap();
    let anchors = crate::pipeline::review_context::Anchors::from_bundle(&bundle);
    let plan = review_groups::Plan::with_anchors(&step, &outputs, Some(index), &anchors).unwrap();
    save(
        "before.txt",
        pool.prepare(&document, &survey).unwrap().content(),
    );
    save(
        "compact.txt",
        pool.compact_review(path, &survey, false).unwrap().content(),
    );
    save(
        "research.txt",
        pool.compact_review(path, &survey, true).unwrap().content(),
    );
    save("packets.json", &json!(plan.packets).to_string());
    save("groups.json", &json!(plan.groups).to_string());
}

#[test]
fn confirmation_reuses_the_exact_record_and_rejects_an_open_question() {
    let first = minor(0);
    let mut second = minor(1);
    second["remaining_check"] = json!("What does the appendix show?");
    let source = StepOutput {
        step_id: "critic".into(),
        raw_text: json!({"findings":[first,second]}).to_string(),
        ..Default::default()
    };
    let pool = super::super::evidence::Confirmations::new(&[source]);
    assert!(pool.instructions().contains("critic:1"));
    assert!(!pool.instructions().contains("critic:2"));
    let wire = |id: &str| {
        json!({"schema_version":2,"findings":[],"comment_dispositions":[
        {"comment_id":id,"disposition":"confirmed","finding_ids":[],"reason":"Confirmed on the cited page."}
    ]}).to_string()
    };
    let accepted = crate::pipeline::structured::canonicalize(
        &review::check_response(Some("focused")),
        &wire("critic:1"),
    )
    .unwrap();
    let value: Value = serde_json::from_str(&pool.expand(&accepted).unwrap()).unwrap();
    assert_eq!(value["findings"][0]["evidence"], first["evidence"]);
    assert_eq!(value["findings"][0]["reviewer_ids"][0], "critic");
    assert!(value["findings"][0]["problem"]
        .as_str()
        .unwrap()
        .contains("following paragraph"));
    assert_eq!(value["comment_dispositions"][0]["disposition"], "included");
    assert!(pool.expand(&wire("critic:2")).is_err());
    assert!(pool.expand(&wire("other:1")).is_err());
    assert!(crate::pipeline::structured::canonicalize(&review::group_schema(), &accepted).is_err());
}

#[tokio::test]
async fn compact_reader_focused_check_and_id_only_ranking_preserve_full_evidence() {
    for reuse in [true, false] {
        exercise_reader(reuse).await;
    }
}
async fn exercise_reader(reuse: bool) {
    let mut config = design();
    config.context_cache.enabled = reuse;
    for (step, mode) in config.steps.iter_mut().zip(["compact", "selective"]) {
        step.context.include = vec![ArtifactSelector::Primary {
            parts: vec![crate::pipeline_config::PrimaryArtifactPart::Text],
        }];
        step.output_schema.as_mut().unwrap()[review::MODE] = json!(mode);
    }
    config.steps[0]
        .context
        .include
        .push(ArtifactSelector::Survey);
    config.steps[1]
        .context
        .include
        .push(ArtifactSelector::Step {
            step: "reader".into(),
            parts: vec![StepArtifactPart::Report],
            glob: String::new(),
        });
    config.use_orientation = true;
    config.steps[0].prompt.push_str("\n\n{orientation}");
    crate::pipeline_config::validate_runtime_config(&config).unwrap();
    let mut comment = minor(0);
    comment["risk"] = json!("material");
    let replies = [
        json!({"findings":[comment]}),
        json!({"schema_version":2,"findings":[],"comment_dispositions":[{"comment_id":"reader:1","disposition":"confirmed","finding_ids":[],"reason":"The first paragraph supports the objection."}]}),
        json!({"selected":[decision("confirmed-1")],"omitted":[],"priorities":["confirmed-1"]}),
    ];
    let responses=replies.into_iter().map(|r|(200,json!({"choices":[{"finish_reason":"stop","message":{"role":"assistant","content":r.to_string()}}],"usage":{"prompt_tokens":42_000,"completion_tokens":3}}))).collect();
    let (url, server) =
        crate::pipeline::api_common::web_tests::server_with_barrier(responses, None).await;
    let settings = crate::settings::Settings {
        preferred_provider: "local".into(),
        local_base_url: url,
        local_model: "fixture".into(),
        max_workers: 1,
        max_retries: 0,
        ..Default::default()
    };
    let dir = tempfile::tempdir().unwrap();
    let paper = dir.path().join("input.md");
    let text = (1..=36)
        .map(|p| {
            format!(
                "<!-- PAGE {p} -->\n{} <td style='text-align: center;'>data</td> {}\n",
                if p == 1 {
                    "The original series is named apple in this sentence."
                } else if p == 36 {
                    "DISTANT_PASSAGE"
                } else {
                    "Other content"
                },
                "x".repeat(3000)
            )
        })
        .collect::<String>();
    std::fs::write(&paper, &text).unwrap();
    let survey = json!({"sections":["Mapped section"]});
    let survey_path = dir.path().join("orientation.json");
    std::fs::write(&survey_path, survey.to_string()).unwrap();
    let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
    let scope = crate::run_scope::ActiveScope::begin("focused-evidence");
    let result = crate::run_scope::scoped(scope.scope().clone(), async {
        let _guard = crate::review_run::settings::freeze_for_run(settings.clone());
        let empty = Default::default();
        execute_steps(ExecutionRequest {
            app: &app,
            config: &config,
            variables: &empty,
            extra_inputs: &empty,
            extra_input_sources: &empty,
            preloaded: &Default::default(),
            write_dir: dir.path().to_str(),
            settings: &settings,
            author_note: Some("Track the units"),
            sources: ExecutionSources {
                orientation_path: survey_path.to_str().unwrap(),
                orientation_value: &survey,
                paper_text_path: paper.to_str().unwrap(),
                document_bundle_path: "",
                source_path: "",
                paper_type: "",
                survey_hint: "Read it for the map.",
            },
        })
        .await
        .unwrap()
    })
    .await;
    assert!(result.failed_steps.is_empty(), "{:?}", result.failed_steps);
    let published = crate::findings::build_run_products(&config, &result.outputs)
        .findings
        .unwrap();
    assert_eq!(published.findings.len(), 1);
    assert_eq!(published.findings[0].evidence[0].page, Some(1));
    assert_eq!(result.outputs[1].calls[0].peak_input_tokens, Some(42_000));
    let requests = server.await.unwrap();
    assert_eq!(requests.len(), 3);
    let reader = requests[0]["messages"].to_string();
    let checker = requests[1]["messages"].to_string();
    assert!(reader.contains("DISTANT_PASSAGE") && !reader.contains("text-align"));
    assert!(reader.contains("strongest answer"));
    assert_eq!(reader.contains("SHARED INPUT CONTEXT"), reuse);
    // Either way the reader has the complete text, so it isn't sent back to
    // the original for anything but its visual keys.
    assert!(!reader.contains("omitted passages") && !reader.contains("missing details"));
    assert!(reader.contains("look up a visual key"));
    assert_eq!(reader.contains("only for visual key lookups"), reuse);
    // A map already in the shared context isn't read again from its file.
    assert_eq!(reader.contains("Mapped section"), reuse);
    assert_eq!(reader.contains("already holds this map"), reuse);
    assert_eq!(reader.contains("Read it for the map."), !reuse);
    assert!(!reader.contains("Do not read its staged file again"));
    assert_eq!(reader.matches("Track the units").count(), 1);
    assert!(
        checker.contains("FOCUSED REVIEW")
            && checker.contains("PAGE 1")
            && !checker.contains("DISTANT_PASSAGE")
    );
    assert!(checker.contains("Track the units") && checker.contains("reader:1"));
    assert_eq!(std::fs::read_to_string(paper).unwrap(), text);
}

#[test]
fn comments_over_the_checking_limit_are_deferred_to_manual_review() {
    let mut config = design();
    config.steps[1]
        .context
        .include
        .push(ArtifactSelector::Step {
            step: "second".into(),
            parts: vec![StepArtifactPart::Report],
            glob: String::new(),
        });
    let step = &config.steps[1];
    let report = |id: &str, count: usize| {
        StepOutput {
        step_id: id.into(),
        step_label: id.into(),
        structured_json: true,
        raw_text: json!({"findings": (0..count)
            .map(|i| json!({"title": format!("Comment {i}"), "problem": "Compare totals", "evidence": []}))
            .collect::<Vec<_>>()})
        .to_string(),
        ..Default::default()
    }
    };
    let plan =
        review_groups::Plan::new(step, &[report("reader", 200), report("second", 100)]).unwrap();
    // Every report's first comments are checked before any report's later ones.
    assert_eq!(plan.deferred.len(), 300 - review::MAX_CHECKED_COMMENTS);
    assert_eq!(plan.deferred.first().unwrap(), "reader:157");
    assert_eq!(plan.deferred.last().unwrap(), "reader:200");
    let count = |output: &StepOutput| {
        serde_json::from_str::<Value>(&output.raw_text).unwrap()["findings"]
            .as_array()
            .unwrap()
            .len()
    };
    assert_eq!(
        plan.groups.iter().flatten().map(count).sum::<usize>(),
        review::MAX_CHECKED_COMMENTS
    );

    let results = plan
        .groups
        .iter()
        .map(|group| {
            let decisions = group
                .iter()
                .flat_map(|output| {
                    (0..count(output)).map(|i| {
                        json!({"comment_id": crate::findings::paper::comment_id(&output.step_id, i),
                            "disposition": "excluded", "finding_ids": [], "reason": "Not supported"})
                    })
                })
                .collect::<Vec<_>>();
            StepOutput {
                raw_text: json!({"schema_version":2,"findings":[],"comment_dispositions":decisions})
                    .to_string(),
                ..Default::default()
            }
        })
        .collect();
    let checked = plan.assemble(step, results).unwrap();
    let candidates = ranking::Candidates::read(&checked.raw_text).unwrap();
    let ranked: Value = serde_json::from_str(
        &candidates
            .apply(r#"{"selected":[],"omitted":[],"priorities":[]}"#)
            .unwrap(),
    )
    .unwrap();
    let deferred = ranked["validation_dispositions"].as_array().unwrap();
    assert_eq!(deferred.len(), 300 - review::MAX_CHECKED_COMMENTS);
    assert!(deferred
        .iter()
        .all(|d| d["disposition"] == "deferred_manual_review"));
    assert_eq!(deferred[0]["finding_id"], "comment/reader:157");
    assert_eq!(
        deferred[0]["reason"],
        super::super::review_groups::DEFERRED_OVER_LIMIT
    );
}
