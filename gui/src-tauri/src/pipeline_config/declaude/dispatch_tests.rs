//! Exercise the actual graphs and supervised retry boundary against a local
//! fixture provider: the current workflow, and the first one, which copies of
//! it still run. No remote model, credentials, or user data are used.
use super::*;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::sync::{Arc, Mutex};

const SOURCE: &str = "Importantly, output may rise by \\(x\\).";
const REPLACEMENT: &str = "Output may rise by \\(x\\).";

fn candidate(stage: &str, id: &str, hash: &str) -> Value {
    json!({
        "stage":stage, "source_hash":hash,
        "coverage":{"reviewed":["Introduction"],"limitations":[],"incomplete":false},
        "unresolved":[], "edits":[{
            "id":id, "location":"Introduction", "anchor":{"original":SOURCE,"prefix":"","suffix":""},
            "replacement":REPLACEMENT,"operation":"replace","reason":"Removes empty emphasis.",
            "priority":"recommended","meaning":[{"source_claim":"Output may rise by x.","preserved_as":"Output may rise by x."}],
            "referee_ids":["general_topic"],"source_ids":[],"requires":[],"deletion_basis":"not_deletion","retained_at":[]
        }]
    })
}

fn provider() -> (String, Arc<Mutex<Vec<String>>>) {
    use std::io::{BufRead, Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let prompts = Arc::new(Mutex::new(Vec::new()));
    let recorded = prompts.clone();
    std::thread::spawn(move || {
        let mut proposal_attempt = 0;
        let mut verification_attempt = 0;
        let hash = format!("{:x}", Sha256::digest(SOURCE.as_bytes()));
        for stream in listener.incoming() {
            let mut reader = std::io::BufReader::new(stream.unwrap());
            let mut first = String::new();
            reader.read_line(&mut first).unwrap();
            let mut length = 0;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse::<usize>().unwrap();
                }
            }
            let response = if first.starts_with("GET") {
                json!({"data":[{"id":"fixture"}]})
            } else {
                let mut bytes = vec![0; length]; reader.read_exact(&mut bytes).unwrap();
                let body: Value = serde_json::from_slice(&bytes).unwrap();
                let prompt = body["messages"].as_array().unwrap().iter()
                    .filter(|message| message["role"] == "user")
                    .map(|message| match &message["content"] {
                        Value::String(text) => text.clone(),
                        Value::Array(parts) => parts.iter().filter_map(|part| part["text"].as_str()).collect::<Vec<_>>().join("\n"),
                        _ => panic!("unexpected prompt shape"),
                    }).collect::<Vec<_>>().join("\n");
                let mut artifact;
                if prompt.contains("Return stage candidates-v1 and source_hash") {
                    proposal_attempt += 1;
                    artifact = candidate("candidates-v1", "declaude_referee_1:1", &hash);
                    if proposal_attempt == 1 { artifact["edits"][0]["anchor"]["original"] = json!("FABRICATED_QUOTATION"); }
                } else if prompt.contains("Return stage consolidated-v1 and source_hash") {
                    assert!(!prompt.contains("FABRICATED_QUOTATION"));
                    artifact = candidate("consolidated-v1", "declaude_editor:1", &hash);
                    artifact["edits"][0]["source_ids"] = json!(["declaude_referee_1:1"]);
                } else {
                    verification_attempt += 1;
                    assert!(prompt.contains("Return stage verified-v1 and source_hash"));
                    let preview = prompt.split("private copy at ").last().unwrap().split(". Read the affected").next().unwrap();
                    assert_eq!(std::fs::read_to_string(preview).unwrap(), REPLACEMENT);
                    artifact = json!({"stage":"verified-v1", "source_hash":hash,
                        "coverage":{"reviewed":["Introduction"],"limitations":[],"incomplete":false},"unresolved":[],
                        "decisions":[{"candidate_id":"declaude_editor:1","decision":"accept","reason":"Preserves possibility and x.",
                            "meaning":[{"source_claim":"Output may rise by x.","preserved_as":"Output may rise by x."}],
                            "interaction_check":"The complete revision preserves the modal claim."}]});
                    if verification_attempt == 1 { artifact["decisions"] = json!([]); }
                }
                recorded.lock().unwrap().push(prompt);
                json!({"choices":[{"message":{"role":"assistant","content":artifact.to_string()},"finish_reason":"stop"}]})
            }.to_string();
            let _ = write!(reader.into_inner(), "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}", response.len());
            if verification_attempt == 2 {
                break;
            }
        }
    });
    (url, prompts)
}

/// Serve `answer` for each model request, given its prompt, until the test ends.
fn serve(answer: impl Fn(&str) -> Value + Send + 'static) -> (String, Arc<Mutex<Vec<String>>>) {
    use std::io::{BufRead, Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let prompts = Arc::new(Mutex::new(Vec::new()));
    let recorded = prompts.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut reader = std::io::BufReader::new(stream.unwrap());
            let mut first = String::new();
            reader.read_line(&mut first).unwrap();
            let mut length = 0;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse::<usize>().unwrap();
                }
            }
            let response = if first.starts_with("GET") {
                json!({"data":[{"id":"fixture"}]})
            } else {
                let mut bytes = vec![0; length];
                reader.read_exact(&mut bytes).unwrap();
                let body: Value = serde_json::from_slice(&bytes).unwrap();
                let prompt = body["messages"].to_string();
                recorded.lock().unwrap().push(prompt.clone());
                json!({"choices":[{"message":{"role":"assistant","content":answer(&prompt).to_string()},"finish_reason":"stop"}]})
            }
            .to_string();
            let _ = write!(reader.into_inner(), "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}", response.len());
        }
    });
    (url, prompts)
}

#[tokio::test]
async fn a_copy_of_the_second_workflow_scans_edits_by_part_and_checks() {
    let filler = "Firms in the sample report wages, sales, and tax in every year. ".repeat(130);
    let source = format!(
        "## 1. Introduction\n\nOwners bear most of the tax and workers little of it. {filler}\n\n## 2. Data\n\nOwners bear most of the tax and workers little of it. Importantly, records are complete. {filler}\n\n## 3. Conclusion\n\nRates matter. {filler}\n"
    );
    let (url, prompts) = serve(|prompt| {
        let change = |original: &str, replacement: &str, location: &str| json!({"location":location,"original":original,"point":"Rates fell.","prefix":"","suffix":"Importantly,","replacement":replacement,"keeps":[],"said_elsewhere":[]});
        let edits = |title: &str, change: Value| {
            json!({"stage":"edits-v2","coverage":{"reviewed":["All"],"not_read":[],"caveats":["Figures not read."]},
                "leads":[],"questions":[],
                "edits":[{"title":title,"kind":"Repetition","priority":"recommended","reason":"Once is enough.","leads":["L1"],"together":false,"changes":[change]}]})
        };
        if prompt.contains("CHANGES TO CHECK") {
            json!({"stage":"verified-v2","caveats":[],"decisions":[
                {"change":"opening-1.1","decision":"accept","reason":"The introduction still says it."},
                {"change":"body-1.1","decision":"reject","reason":"Loses the claim about records."}]})
        } else if prompt.contains("from the heading “2. Data”") {
            edits(
                "Flags",
                change("Importantly, records are complete.", "", "Data"),
            )
        } else {
            edits(
                "Repeats the claim",
                change(
                    "Owners bear most of the tax and workers little of it.",
                    "",
                    "Data",
                ),
            )
        }
    });
    let settings = crate::settings::Settings {
        preferred_provider: "local".into(),
        local_base_url: url,
        local_model: "fixture".into(),
        max_retries: 1,
        ..Default::default()
    };
    let run = crate::run_scope::ActiveScope::begin("deslopify-fixture");
    let result = crate::run_scope::scoped(run.scope().clone(), async {
        let _settings = crate::settings::freeze_for_run(settings.clone());
        let temp = tempfile::tempdir().unwrap();
        let paper = temp.path().join("paper.txt");
        std::fs::write(&paper, &source).unwrap();
        let survey = temp.path().join("orientation.json");
        let mut brief =
            json!({"document":{"title":"A title","audience":"Economists"},"style_target":"Plain."});
        let schema = second_declaude_profile().orientation_schema.unwrap();
        crate::pipeline::editorial::attach_scan(Some(&schema), &source, &mut brief).unwrap();
        std::fs::write(&survey, brief.to_string()).unwrap();
        let artifacts = temp.path().join("artifacts");
        std::fs::create_dir(&artifacts).unwrap();
        let config: PipelineConfig = second_declaude_profile().into();
        let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
        let empty = Default::default();
        crate::pipeline::executor::execute_steps(crate::pipeline::executor::ExecutionRequest {
            app: &app,
            config: &config,
            variables: &empty,
            extra_inputs: &empty,
            extra_input_sources: &empty,
            preloaded: &Default::default(),
            write_dir: Some(artifacts.to_str().unwrap()),
            settings: &settings,
            author_note: None,
            sources: crate::pipeline::executor::ExecutionSources {
                orientation_path: survey.to_str().unwrap(),
                orientation_value: &brief,
                paper_text_path: paper.to_str().unwrap(),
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
    let output = |id: &str| result.outputs.iter().find(|output| output.step_id == id);
    // A paper without exhibits or appendices has no third editor.
    assert!(output("declaude_edit_back").unwrap().skipped);
    assert!(result
        .outputs
        .iter()
        .all(|output| output.attempt_count <= 1));
    let report = output(super::v2::CHECKER)
        .unwrap()
        .rendered_markdown
        .as_ref()
        .unwrap();
    assert!(report.contains("### 1. Repeats the claim"));
    assert!(!report.contains("Flags"));

    let prompts = prompts.lock().unwrap();
    assert_eq!(prompts.len(), 3);
    let checker = prompts
        .iter()
        .find(|prompt| prompt.contains("CHANGES TO CHECK"))
        .unwrap();
    // The checker gets the passages, not another copy of the document.
    assert!(checker.len() < source.len());
    assert!(
        prompts
            .iter()
            .filter(|prompt| prompt.contains("YOUR LEADS"))
            .count()
            >= 1
    );
}

#[tokio::test]
async fn the_current_workflow_searches_rewrites_and_checks_in_separate_calls() {
    let filler = "Firms in the sample report wages, sales, and tax in every year. ".repeat(24);
    let source = format!(
        "## 1. Data\n\nWages also reflect hours, skill, and \\(\\tau\\) “bonuses.” {filler}\n\n{}## 2. Results\n\nThe tax margin governs the response. {filler}\n",
        format!("{filler}\n\n").repeat(10)
    );
    let (url, prompts) = serve(|prompt| {
        if prompt.contains("THE PARAGRAPHS") {
            // The reader sees the document's own characters, not escaped ones.
            let mark = |pattern: &str, paragraph: &str, quote: &str, words: &str| json!({"paragraph":paragraph,"quote":quote,"words":words,"pattern":pattern,"strength":"likely","why":"Names a part.","says":"Pay has parts."});
            let wages = "Wages also reflect hours, skill, and \\(\\tau\\) “bonuses.”";
            let marks = if prompt.contains("YOUR KIND: DEFENSIVE WRITING") {
                vec![mark("Stranded caveat", "P1", wages, "also reflect hours")]
            } else if prompt.contains("YOUR KIND: NEEDLESS JARGON") {
                vec![
                    mark("Packed label", "P1", wages, "hours, skill"),
                    mark(
                        "Stand-in word",
                        "P12",
                        "The tax margin governs the response.",
                        "margin governs",
                    ),
                ]
            } else {
                Vec::new()
            };
            json!({ "marks": marks })
        } else if prompt.contains("MARKED SENTENCES") {
            let version = |kind: &str, text: &str| json!({"kind":kind,"text":text,"also_replaces":"","source":""});
            json!({"marks":[
                {"id":"M1","question":"","versions":[version("cut", "")]},
                {"id":"M2","question":"","versions":[
                    version("say it", "Firms respond when their tax rate changes."),
                    version("trim", "Firms respond to the tax in 40 states.")]}]})
        } else {
            json!({"decisions":[
                {"version":"M1.1","decision":"reject","reason":"Loses what wages include."},
                {"version":"M2.1","decision":"accept","reason":""}]})
        }
    });
    let settings = crate::settings::Settings {
        preferred_provider: "local".into(),
        local_base_url: url,
        local_model: "fixture".into(),
        max_retries: 0,
        ..Default::default()
    };
    let run = crate::run_scope::ActiveScope::begin("deslopify-marks-fixture");
    let result = crate::run_scope::scoped(run.scope().clone(), async {
        let _settings = crate::settings::freeze_for_run(settings.clone());
        let temp = tempfile::tempdir().unwrap();
        let paper = temp.path().join("paper.txt");
        std::fs::write(&paper, &source).unwrap();
        let survey = temp.path().join("orientation.json");
        let brief = json!({"document":{"title":"A title","audience":"Economists"}});
        std::fs::write(&survey, brief.to_string()).unwrap();
        let artifacts = temp.path().join("artifacts");
        std::fs::create_dir(&artifacts).unwrap();
        let config: PipelineConfig = declaude_profile().into();
        let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
        let empty = Default::default();
        crate::pipeline::executor::execute_steps(crate::pipeline::executor::ExecutionRequest {
            app: &app,
            config: &config,
            variables: &empty,
            extra_inputs: &empty,
            extra_input_sources: &empty,
            preloaded: &Default::default(),
            write_dir: Some(artifacts.to_str().unwrap()),
            settings: &settings,
            author_note: None,
            sources: crate::pipeline::executor::ExecutionSources {
                orientation_path: survey.to_str().unwrap(),
                orientation_value: &brief,
                paper_text_path: paper.to_str().unwrap(),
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
    let set = crate::pipeline::editorial::product::from_outputs(
        &result.outputs,
        &json!({"document":{"audience":"Economists"}}),
        || Some(source.clone()),
    )
    .unwrap();
    assert_eq!(set.source_step_id, LIST);
    assert_eq!(set.edits.len(), 2);
    assert!(set.edits.iter().all(|edit| edit.span.is_some()));
    assert_eq!(set.edits[0].versions.as_deref(), Some(&[][..]));
    // Two searches stopped at the first sentence, and one at the second.
    assert!(!set.edits[0].optional && set.edits[1].optional);
    // The version that made up a number never reached the checker.
    let versions = set.edits[1].versions.as_ref().unwrap();
    assert_eq!(versions.len(), 1);
    assert_eq!(
        versions[0].text,
        "Firms respond when their tax rate changes."
    );
    assert!(set.brief.not_read.is_empty());

    let prompts = prompts.lock().unwrap();
    // Four searches, one batch of marks, one of versions.
    assert_eq!(prompts.len(), 6, "{prompts:#?}");
    let whole = prompts
        .iter()
        .filter(|prompt| prompt.contains("[P1]") && prompt.contains("[P12]"));
    assert_eq!(whole.count(), SEARCHES.len());
    assert!(!prompts
        .iter()
        .any(|prompt| prompt.contains("in 40 states") && prompt.contains("Versions:")));
}

#[tokio::test]
async fn a_copy_of_the_first_workflow_still_retries_invalid_quotes_and_verification() {
    let (url, prompts) = provider();
    let settings = crate::settings::Settings {
        preferred_provider: "local".into(),
        local_base_url: url,
        local_model: "fixture".into(),
        max_retries: 1,
        ..Default::default()
    };
    let run = crate::run_scope::ActiveScope::begin("declaude-contract-fixture");
    crate::run_scope::scoped(run.scope().clone(), async {
        let _settings = crate::settings::freeze_for_run(settings.clone());
        let temp = tempfile::tempdir().unwrap();
        let paper = temp.path().join("paper.txt"); std::fs::write(&paper, SOURCE).unwrap();
        let survey = temp.path().join("orientation.json");
        let brief = json!({"referees":["general_topic"], "extraction_quality_notes":[], "document":{"type":"paper", "audience":"Economists"}, "style_target":"Precise prose"});
        std::fs::write(&survey, brief.to_string()).unwrap();
        let artifacts = temp.path().join("artifacts"); std::fs::create_dir(&artifacts).unwrap();
        let mut profile = first_declaude_profile(); profile.context_cache.enabled = false;
        let config: PipelineConfig = profile.into();
        let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
        let empty = Default::default();
        let result = crate::pipeline::executor::execute_steps(crate::pipeline::executor::ExecutionRequest {
 app: &app,
 config: &config,
 variables: &empty,
 extra_inputs: &empty,
 extra_input_sources: &empty,
 preloaded: &Default::default(),
 write_dir: Some(artifacts.to_str().unwrap()),
 settings: &settings,
 author_note: None,
 sources: crate::pipeline::executor::ExecutionSources {
 orientation_path: survey.to_str().unwrap(),
 orientation_value: &brief,
 paper_text_path: paper.to_str().unwrap(),
 document_bundle_path: "",
 source_path: "",
 paper_type: "",
 survey_hint: "",
 }
}).await.unwrap();
        assert!(result.failed_steps.is_empty(), "{:?}", result.failed_steps);
        let proposal = result.outputs.iter().find(|output| output.step_id == "declaude_referee_1").unwrap();
        let final_output = result.outputs.iter().find(|output| output.step_id == "declaude_report").unwrap();
        assert_eq!(proposal.attempt_count, 2);
        assert_eq!(final_output.attempt_count, 2);
        assert!(final_output.structured_json);
        assert!(final_output.rendered_markdown.as_ref().unwrap().contains(REPLACEMENT));
        assert!(final_output.raw_text.contains("declaude_editor:1"));
        assert_eq!(std::fs::read_to_string(paper).unwrap(), SOURCE);
    }).await;
    assert_eq!(prompts.lock().unwrap().len(), 5);
}
