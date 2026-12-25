use super::usage_fallback::announce_usage_fallback;
use super::*;
use crate::pipeline::request::thinking_for;
use std::sync::atomic::{AtomicBool, Ordering};

#[test]
fn a_blocked_billing_switch_never_announces_starting() {
    #[derive(Default)]
    struct Events(std::sync::Mutex<Vec<serde_json::Value>>);
    impl crate::emit::Events for Events {
        fn emit_event(
            &self,
            _: &str,
            payload: serde_json::Value,
        ) -> std::result::Result<(), crate::emit::EmitError> {
            self.0.lock().unwrap().push(payload);
            Ok(())
        }
    }
    let events = Arc::new(Events::default());
    let app: crate::emit::EventBus = events.clone();
    let mut req = OwnedRequest::new(&app, "test", "test", "test", 60);
    let settings = crate::settings::Settings {
        claude_access_mode: "subscription".into(),
        codex_access_mode: "api".into(),
        ..Default::default()
    };
    req.settings = Arc::new(settings);
    assert!(announce_usage_fallback(&req, "claude", "usage limit reached", Some("codex")).is_err());
    let values = events.0.lock().unwrap();
    assert_eq!(values.len(), 1);
    assert_eq!(values[0]["status"], "fallback_blocked");
    assert_eq!(values[0]["connection"], "claude");
    assert_eq!(values[0]["fallback_connection"], "openai-api");
}

#[test]
fn a_stage_model_gets_a_thinking_level_it_lists() {
    let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
    let mut resolution: crate::model_catalog::ResolvedModel =
        serde_json::from_value(serde_json::json!({
            "selection": {"mode": "pinned", "model": "mini"},
            "command_model": "mini", "resolved_model": "mini",
            "transport": "cli", "source": "test", "catalog_updated_at": "",
            "supported_efforts": ["low", "medium", "high"],
        }))
        .unwrap();
    let sent = |resolution: &_, chosen: &str| {
        thinking_for(&app, "Follow-up", resolution, chosen.to_string())
    };
    // The default model's Max, inherited by a stage on a smaller model.
    assert_eq!(sent(&resolution, "max"), "high");
    assert_eq!(sent(&resolution, "low"), "low");
    assert_eq!(sent(&resolution, ""), "");
    resolution.supported_efforts.clear();
    assert_eq!(sent(&resolution, "max"), "max", "unknown levels are kept");
}

#[test]
fn a_level_changed_for_a_model_is_named_in_the_run_log() {
    #[derive(Default)]
    struct Events(std::sync::Mutex<Vec<String>>);
    impl crate::emit::Events for Events {
        fn emit_event(
            &self,
            _: &str,
            payload: serde_json::Value,
        ) -> std::result::Result<(), crate::emit::EmitError> {
            self.0.lock().unwrap().push(payload.to_string());
            Ok(())
        }
    }
    let events = Arc::new(Events::default());
    let app: crate::emit::EventBus = events.clone();
    let sent = |model: &str, chosen: &str| {
        let resolution: crate::model_catalog::ResolvedModel =
            serde_json::from_value(serde_json::json!({
                "connection": "google-api",
                "selection": {"mode": "pinned", "model": model},
                "command_model": model, "resolved_model": model,
                "transport": "api", "source": "test", "catalog_updated_at": "",
                "supported_efforts": [],
            }))
            .unwrap();
        thinking_for(&app, "Referee", &resolution, chosen.to_string())
    };
    assert_eq!(sent("gemini-3-pro-preview", "low"), "low");
    assert!(events.0.lock().unwrap().is_empty());
    assert_eq!(sent("gemini-3-pro-preview", "medium"), "low");
    assert!(events.0.lock().unwrap()[0].contains("using low"));
    // The request leaves the level out for a model this build doesn't know.
    assert_eq!(sent("gemini-9-new", "medium"), "");
    assert!(events.0.lock().unwrap()[1].contains("using its default"));
}

fn empty_result() -> Result {
    Result {
        output: Ok(String::new()),
        usage: crate::models::CallUsage::default(),
        duration_secs: 0,
        reported_model: None,
        usage_limit_fallback: None,
    }
}

#[test]
fn native_outer_deadline_preserves_success_and_blocks_uncertain_retry() {
    let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
    let mut request = OwnedRequest::new(&app, "timeout", "Timeout", "prompt", 1);
    let settings = crate::settings::Settings {
        codex_backend: "app_server".into(),
        ..Default::default()
    };
    request.settings = Arc::new(settings);
    let error = timeout_outcome(&request, Some("codex"), "test", 1, None).unwrap_err();
    assert!(super::super::provider_error::is_non_retryable_error(&error));
    let error = timeout_outcome(
        &request,
        Some("codex"),
        "test",
        1,
        Some(Err("late timeout".into())),
    )
    .unwrap_err();
    assert!(super::super::provider_error::is_non_retryable_error(&error));
    assert_eq!(
        timeout_outcome(
            &request,
            Some("codex"),
            "test",
            1,
            Some(Ok("complete".into()))
        )
        .unwrap(),
        "complete"
    );
}

#[test]
fn cli_deadline_reports_its_own_timeout_over_the_killed_child() {
    let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
    let request = OwnedRequest::new(&app, "timeout", "Timeout", "prompt", 1);
    let error = timeout_outcome(
        &request,
        Some("claude"),
        "Step",
        7,
        Some(Err("Claude CLI terminated by a signal".into())),
    )
    .unwrap_err();
    assert!(error.starts_with("Step timed out after 7s"), "{error}");
    assert_eq!(
        timeout_outcome(
            &request,
            Some("claude"),
            "Step",
            7,
            Some(Err("Pipeline cancelled".into()))
        )
        .unwrap_err(),
        "Pipeline cancelled"
    );
    assert_eq!(
        timeout_outcome(&request, Some("claude"), "Step", 7, Some(Ok("late".into()))).unwrap(),
        "late"
    );
}

#[test]
fn unattended_guidance_preserves_custom_instructions_and_structured_inputs() {
    let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
    let mut request = OwnedRequest::new(&app, "orientation", "Plan", "Document", 60);
    request.system_prompt = Some("Select specialist roles.".into());
    prepare_instructions(&mut request).unwrap();
    let instructions = request.system_prompt.as_deref().unwrap();
    assert!(instructions.starts_with("Select specialist roles."));
    assert!(instructions.contains("Do not ask the user"));
    assert_eq!(request.prompt, "Document");
}

#[test]
fn public_execute_future_stays_small() {
    let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
    let settings = crate::settings::Settings::default();
    let future = execute(Request {
        author_note: None,
        app: &app,
        pass_key: "size-test",
        log_label: "Size test",
        prompt: "",
        system_prompt: None,
        tools: &[],
        output_schema: None,
        timeout_secs: 60,
        agent: None,
        cwd: None,
        read_dirs: &[],
        write_dir: None,
        command_model: None,
        display_model: "test",
        model_policy: "test",
        effort: "",
        settings: &settings,
        shared_context: None,
        correction: None,
    });
    let size = std::mem::size_of_val(&future);
    assert!(
        size <= 8 * 1024,
        "call::execute future grew to {size} bytes; keep provider state behind boxed/spawned boundaries"
    );
}

#[test]
fn model_request_drops_span_markup_but_keeps_its_contents() {
    let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
    let mut request = OwnedRequest::new(
        &app,
        "sanitize-test",
        "Sanitize test",
        r#"Review <span id="claim-1">this claim</span>."#,
        60,
    );
    request.system_prompt =
        Some("Use <SPAN class='context'>the supplied context</SPAN>.".to_string());

    sanitize_model_request(&mut request);

    assert_eq!(request.prompt, "Review this claim.");
    assert_eq!(
        request.system_prompt.as_deref(),
        Some("Use the supplied context.")
    );
}

#[test]
fn boxed_call_context_runs_on_a_small_debug_stack() {
    std::thread::Builder::new()
        .name("small-stack-call-test".to_string())
        .stack_size(256 * 1024)
        .spawn(|| {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            runtime.block_on(async {
                let operation: BoxCallFuture<'_> = Box::pin(async {
                    for _ in 0..32 {
                        tokio::task::yield_now().await;
                    }
                    Ok("done".to_string())
                });
                let measured = Box::pin(super::super::logging::measure_usage(operation));
                let scoped = Box::pin(super::super::logging::with_pass(
                    "small".to_string(),
                    measured,
                ));
                assert_eq!(scoped.await.0.unwrap(), "done");
            });
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn task_panic_becomes_a_call_error() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let task = CallTask::spawn_test("panic-test", async {
                panic!("intentional call-task panic");
            });
            let result = task.join().await;
            assert!(result.output.unwrap_err().contains("panicked"));
        });
}

#[test]
fn dropping_waiter_aborts_in_flight_task() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            struct DropFlag(Arc<AtomicBool>);
            impl Drop for DropFlag {
                fn drop(&mut self) {
                    self.0.store(true, Ordering::SeqCst);
                }
            }

            let dropped = Arc::new(AtomicBool::new(false));
            let task_dropped = dropped.clone();
            let task = CallTask::spawn_test("drop-test", async move {
                let _flag = DropFlag(task_dropped);
                std::future::pending::<()>().await;
                empty_result()
            });
            tokio::task::yield_now().await;
            drop(task);
            for _ in 0..20 {
                if dropped.load(Ordering::SeqCst) {
                    break;
                }
                tokio::task::yield_now().await;
            }
            assert!(dropped.load(Ordering::SeqCst));
        });
}
