use super::*;

#[tokio::test]
async fn terminal_failure_never_accepts_or_retries_a_compatibility_report() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    for error in [
        "[codex-outcome-unknown] submission uncertain",
        "[codex-capability] unsupported",
        "[codex-auth] rejected",
        "[claude-auth] rejected",
        crate::pipeline::provider_error::ARTIFACT_LIMIT_PREFIX,
        crate::pipeline::executor::budget::BUDGET_STOP_PREFIX,
    ] {
        for report in [r#"{"content":"Complete report"}"#, "invalid report"] {
            let t = tempfile::tempdir().unwrap();
            // Match the production layout so host-owned checkpoint markers stay
            // inside the fixture rather than walking above the temporary root.
            let unit = t.path().join("by-step/audit/unit");
            std::fs::create_dir_all(&unit).unwrap();
            let settings = crate::settings::Settings {
                max_retries: 2,
                ..Default::default()
            };
            let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
            let mut req = request(&app, &settings, Some(t.path().to_str().unwrap()));
            req.write_dir = Some(unit.to_str().unwrap());
            let calls = Arc::new(AtomicUsize::new(0));
            let count = calls.clone();
            let caller: Box<StepCaller> = Box::new(move |req| {
                count.fetch_add(1, Ordering::SeqCst);
                std::fs::write(
                    std::path::Path::new(req.write_dir.unwrap()).join("report.md"),
                    report,
                )
                .unwrap();
                Box::pin(async move {
                    crate::pipeline::call::Result {
                        output: Err(error.into()),
                        usage: Default::default(),
                        duration_secs: 0,
                        reported_model: None,
                        usage_limit_fallback: None,
                    }
                })
            });
            let run = crate::run_scope::ActiveScope::begin("terminal-report-regression");
            let result = crate::run_scope::scoped(
                run.scope().clone(),
                execute_metered_step_call_using(req, &*caller),
            )
            .await;
            let Err(failure) = result else {
                panic!("terminal failure accepted: {error}")
            };
            assert_eq!(failure.error, error);
            assert!(failure.spent.text.is_empty());
            assert_eq!(calls.load(Ordering::SeqCst), 1);
            assert!(t
                .path()
                .join("checkpoints/open-unit-calls/audit/unit")
                .is_file());
            let journal = t.path().join("agent-responses");
            let entries: Vec<_> = std::fs::read_dir(journal)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .collect();
            assert_eq!(entries.len(), 1, "one diagnostic response retained");
            assert!(entries[0].to_string_lossy().ends_with("-ignored.md"));
            let evidence = std::fs::read_to_string(&entries[0]).unwrap();
            assert!(
                evidence.ends_with(report),
                "original response retained verbatim"
            );
            assert!(evidence.contains(error), "terminal reason retained");
        }
    }
}
fn request<'a>(
    app: &'a crate::emit::EventBus,
    settings: &'a crate::settings::Settings,
    root: Option<&'a str>,
) -> StepCallRequest<'a> {
    StepCallRequest {
        editorial_inputs: None,
        author_note: None,
        app,
        journal_key: "audit",
        pass_key: "audit",
        log_label: "audit",
        prompt: "test",
        system_prompt: None,
        tools: &[],
        agent: None,
        cwd: None,
        read_dirs: &[],
        run_artifact_dir: root,
        write_dir: None,
        report_rel: "report.md",
        report_nonce: "audit",
        output_schema: None,
        review_comments: None,
        preserved_finding_ids: None,
        command_model: None,
        display_model: "test",
        model_policy: "fixed",
        effort: "medium",
        settings,
        shared_context: None,
    }
}
/// A rejected answer is corrected where it was written, and the last attempt
/// leaves nothing open for a correction that can't follow.
#[tokio::test]
async fn a_rejected_answer_asks_the_next_attempt_for_a_correction() {
    use std::sync::Mutex;
    let settings = crate::settings::Settings {
        max_retries: 1,
        ..Default::default()
    };
    let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let caller: Box<StepCaller> = Box::new(move |req| {
        let correction = req.correction.clone().unwrap();
        let attempt = {
            let mut log = log.lock().unwrap();
            log.push((req.prompt.to_string(), correction.keep, correction.notice));
            log.len()
        };
        Box::pin(async move {
            crate::pipeline::call::Result {
                output: Ok(if attempt == 1 {
                    "not the requested object".into()
                } else {
                    r#"{"content":"Corrected report"}"#.into()
                }),
                usage: Default::default(),
                duration_secs: 0,
                reported_model: None,
                usage_limit_fallback: None,
            }
        })
    });
    let run = crate::run_scope::ActiveScope::begin("correction-request");
    let result = crate::run_scope::scoped(
        run.scope().clone(),
        execute_metered_step_call_using(request(&app, &settings, None), &*caller),
    )
    .await;
    let Ok(result) = result else {
        panic!("the corrected answer was not accepted")
    };
    assert_eq!(result.text, "Corrected report");
    assert_eq!(result.attempt_count, 2);
    let seen = seen.lock().unwrap();
    let [(_, true, None), (prompt, false, Some(notice))] = &seen[..] else {
        panic!("unexpected attempts: {seen:?}")
    };
    assert!(notice.contains("invalid terminal structured output"));
    // A provider that starts over still gets the whole task.
    assert!(prompt.starts_with("test") && prompt.contains("RETRY NOTICE"));
}

#[tokio::test]
async fn required_capture_errors_are_not_converted_to_nonpersistent_success() {
    let t = tempfile::tempdir().unwrap();
    let settings = crate::settings::Settings::default();
    let app: crate::emit::EventBus = Arc::new(crate::emit::CliEvents);
    let blocked = t.path().join("blocked");
    std::fs::write(&blocked, "not a directory").unwrap();
    let req = request(&app, &settings, Some(blocked.to_str().unwrap()));
    assert!(
        capture_response(&req, 1, "terminal", "{\"content\":\"valid\"}")
            .await
            .is_err()
    );
    let full = t.path().join("full");
    let journal = full.join("agent-responses");
    std::fs::create_dir_all(&journal).unwrap();
    std::fs::File::create(journal.join("prior.md"))
        .unwrap()
        .set_len(128 * 1024 * 1024)
        .unwrap();
    let req = request(&app, &settings, Some(full.to_str().unwrap()));
    assert!(capture_response(&req, 1, "terminal", "valid")
        .await
        .err()
        .unwrap()
        .contains("safety limit"));
    assert!(
        capture_response(&request(&app, &settings, None), 1, "terminal", "valid")
            .await
            .unwrap()
            .is_none()
    );
}

/// A local OpenAI-compatible server that answers every request with text no
/// artifact schema accepts, reporting `prompt`/`completion` tokens each time.
fn serve_unusable_completions(prompt: u64, completion: u64) -> String {
    use std::io::{BufRead, Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let mut reader = std::io::BufReader::new(stream);
            let mut length = 0usize;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0; length];
            let _ = reader.read_exact(&mut body);
            let reply = serde_json::json!({
                "choices": [{
                    "message": {"role": "assistant", "content": "not an artifact"},
                    "finish_reason": "stop",
                }],
                "usage": {"prompt_tokens": prompt, "completion_tokens": completion},
            })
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

#[tokio::test]
async fn a_call_whose_every_attempt_fails_keeps_their_usage() {
    let settings = crate::settings::Settings {
        local_base_url: serve_unusable_completions(100, 20),
        local_model: "fixture".into(),
        max_retries: 1,
        ..Default::default()
    };
    let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
    let mut req = request(&app, &settings, None);
    req.agent = Some("local");
    req.command_model = Some("fixture");
    // A private run scope, so cancellation in other tests cannot reach it.
    let run = crate::run_scope::ActiveScope::begin("metered-step-call-test");
    let outcome =
        crate::run_scope::scoped(run.scope().clone(), execute_metered_step_call(req)).await;
    let Err(failure) = outcome else {
        panic!("an unusable response must not be accepted");
    };
    assert!(
        failure.error.contains("invalid terminal structured output"),
        "{}",
        failure.error
    );
    assert!(failure.spent.text.is_empty());
    assert_eq!(failure.spent.attempt_count, 2);
    assert_eq!(
        (
            failure.spent.usage.input_tokens,
            failure.spent.usage.output_tokens
        ),
        (200, 40),
        "both attempts were paid for"
    );
}

#[test]
fn throttled_calls_wait_out_the_rate_window_before_retrying() {
    let throttled =
        "Codex call failed (exit 1): exceeded retry limit, last status: 429 Too Many Requests";
    assert_eq!(
        crate::pipeline::provider_error::throttle_retry_wait(throttled, 0, 2),
        Some(std::time::Duration::from_secs(60))
    );
    assert_eq!(
        crate::pipeline::provider_error::throttle_retry_wait(throttled, 1, 2),
        Some(std::time::Duration::from_secs(120))
    );
    assert_eq!(
        crate::pipeline::provider_error::throttle_retry_wait(throttled, 2, 5),
        Some(std::time::Duration::from_secs(120))
    );
    // No retry follows the last attempt, and other failures retry at once.
    assert_eq!(
        crate::pipeline::provider_error::throttle_retry_wait(throttled, 2, 2),
        None
    );
    assert_eq!(
        crate::pipeline::provider_error::throttle_retry_wait("Codex returned empty output.", 0, 2),
        None
    );
}
