use super::args::{
    parse_cli, Command, EnginesArgs, ModelsArgs, ParseAction, ProfilesArgs, WorkflowArgs,
};
use super::help::{BATCH_HELP, RUN_HELP};
use super::interrupt::is_interruption;
use super::io::{absolutize, absolutize_inputs, emit_to, validate_output_path, write_report_file};
use super::run::prepare_batch_outputs;
use super::workflow::load_cli_workflow;
use crate::pipeline_config;
use std::collections::HashMap;
use std::path::Path;

fn strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| value.to_string()).collect()
}

#[test]
fn subcommand_help_is_handled_before_required_options() {
    assert!(matches!(
        parse_cli(&strings(&["run", "--help"])),
        Ok(ParseAction::Help(help)) if help == RUN_HELP
    ));
    assert!(matches!(
        parse_cli(&strings(&["batch", "-h"])),
        Ok(ParseAction::Help(help)) if help == BATCH_HELP
    ));
}

#[test]
fn run_parser_supports_current_input_and_runtime_options() {
    let action = parse_cli(&strings(&[
        "run",
        "--input",
        "/tmp/project",
        "--interpret-as",
        "latex-project",
        "--profile",
        "deep-review",
        "--var",
        "audience=editor",
        "--var",
        "optional=",
        "--extra-input",
        "appendix=/tmp/appendix.pdf",
        "--out",
        "/tmp/report.md",
        "--force",
    ]))
    .unwrap();
    let ParseAction::Execute(Command::Run(parsed)) = action else {
        panic!("expected parsed run command");
    };
    assert_eq!(parsed.input.as_deref(), Some("/tmp/project"));
    assert_eq!(
        parsed.input_interpretation.as_deref(),
        Some("latex_project")
    );
    assert_eq!(parsed.profile_id.as_deref(), Some("deep-review"));
    assert_eq!(
        parsed.variables.get("audience").map(String::as_str),
        Some("editor")
    );
    assert_eq!(
        parsed.variables.get("optional").map(String::as_str),
        Some("")
    );
    assert_eq!(
        parsed.extra_inputs.get("appendix").map(String::as_str),
        Some("/tmp/appendix.pdf")
    );
    assert_eq!(parsed.out.as_deref(), Some("/tmp/report.md"));
    assert!(parsed.force);
}

#[test]
fn optional_documents_are_repeatable_alongside_workflow_inputs() {
    for command in ["check", "run", "batch"] {
        let action = parse_cli(&strings(&[
            command,
            "-i",
            "papers",
            "--attach",
            "appendix A.pdf",
            "--extra-input",
            "rubric=criteria.md",
            "--attach=replication",
        ]))
        .unwrap();
        let (paths, named) = match action {
            ParseAction::Execute(Command::Run(args)) => (args.attachments, args.extra_inputs),
            ParseAction::Execute(Command::Batch(args)) => (args.attachments, args.extra_inputs),
            ParseAction::Execute(Command::Check(args)) => (args.attachments, args.extra_inputs),
            _ => panic!("expected {command}"),
        };
        assert_eq!(paths, ["appendix A.pdf", "replication"]);
        assert_eq!(named["rubric"], "criteria.md");
        assert!(parse_cli(&strings(&[command, "-i", "papers", "--attach"])).is_err());
    }
}

#[test]
fn values_may_start_with_a_dash_or_follow_an_equals_sign() {
    let action = parse_cli(&strings(&[
        "run",
        "-i",
        "-draft.pdf",
        "--author-note",
        "- Please check the IV assumptions",
        "--var=audience=editor",
        "--out=-",
    ]))
    .unwrap();
    let ParseAction::Execute(Command::Run(parsed)) = action else {
        panic!("expected parsed run command");
    };
    assert_eq!(parsed.input.as_deref(), Some("-draft.pdf"));
    assert_eq!(
        parsed.author_note.as_deref(),
        Some("- Please check the IV assumptions")
    );
    assert_eq!(
        parsed.variables.get("audience").map(String::as_str),
        Some("editor")
    );
    assert_eq!(parsed.out.as_deref(), Some("-"));
    // A following flag is still a missing value, not the value.
    for next in ["--json", "-o", "--force"] {
        let error = parse_cli(&strings(&["check", "--author-note", next])).unwrap_err();
        assert_eq!(error, "--author-note requires a value");
    }
}

#[test]
fn a_value_that_starts_like_an_option_with_an_equals_sign_stays_whole() {
    let note = "--robust=yes: check the robustness table";
    for command in ["run", "check", "batch"] {
        for form in [
            vec!["--author-note", note],
            vec![concat!(
                "--author-note=",
                "--robust=yes: check the robustness table"
            )],
        ] {
            let mut args = vec![command, "-i", "papers"];
            args.extend(form);
            args.push("--var=audience=editor");
            let (author_note, variables) = match parse_cli(&strings(&args)).unwrap() {
                ParseAction::Execute(Command::Run(args)) => (args.author_note, args.variables),
                ParseAction::Execute(Command::Batch(args)) => (args.author_note, args.variables),
                ParseAction::Execute(Command::Check(args)) => (args.author_note, args.variables),
                _ => panic!("expected {command}"),
            };
            assert_eq!(author_note.as_deref(), Some(note));
            assert_eq!(variables["audience"], "editor");
        }
        // An option is still a missing value, and so is an empty one.
        for (missing, error) in [
            (
                ["--author-note", "--var=a=b"],
                "--author-note requires a value",
            ),
            (
                ["--author-note=", "--var=a=b"],
                "--author-note requires a non-empty value",
            ),
        ] {
            let args = strings(&[command, "-i", "papers", missing[0], missing[1]]);
            assert_eq!(parse_cli(&args).unwrap_err(), error);
        }
    }
}

#[test]
fn run_parser_allows_no_input_but_not_an_orphaned_interpretation() {
    assert!(matches!(
        parse_cli(&strings(&["run", "--profile", "prompt-only"])),
        Ok(ParseAction::Execute(Command::Run(_)))
    ));
    assert!(parse_cli(&strings(&["run", "--interpret-as", "document"])).is_err());
}

#[test]
fn parser_rejects_unknown_duplicate_and_missing_arguments() {
    assert!(parse_cli(&strings(&["run", "--wat"])).is_err());
    assert!(parse_cli(&strings(&["run", "--input"])).is_err());
    assert!(parse_cli(&strings(&["run", "--profile", "one", "--profile", "two"])).is_err());
    assert!(parse_cli(&strings(&["run", "--var", "key=one", "--var", "key=two"])).is_err());
    assert!(parse_cli(&strings(&[
        "run",
        "--profile",
        "one",
        "--workflow",
        "workflow.json"
    ]))
    .is_err());
}

#[test]
fn workflow_commands_and_ephemeral_sources_parse() {
    assert!(matches!(
        parse_cli(&strings(&["workflow", "schema"])),
        Ok(ParseAction::Execute(Command::Workflow(
            WorkflowArgs::Schema
        )))
    ));
    assert!(matches!(
        parse_cli(&strings(&[
            "workflow",
            "validate",
            "-",
            "--json"
        ])),
        Ok(ParseAction::Execute(Command::Workflow(
            WorkflowArgs::Validate { source, json: true }
        ))) if source == "-"
    ));
    let action = parse_cli(&strings(&[
        "check",
        "--workflow",
        "workflow.json",
        "--json",
    ]))
    .unwrap();
    let ParseAction::Execute(Command::Check(parsed)) = action else {
        panic!("expected check command");
    };
    assert_eq!(parsed.workflow_path.as_deref(), Some("workflow.json"));
    assert!(parsed.profile_id.is_none());
}

#[test]
fn workflow_loader_uses_the_strict_portable_contract() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("workflow.json");
    let template = pipeline_config::workflow_template().unwrap();
    std::fs::write(&path, &template.canonical_json).unwrap();
    let loaded = load_cli_workflow(path.to_str().unwrap()).unwrap();
    assert_eq!(loaded.document.fingerprint, template.fingerprint);
    assert_eq!(loaded.document.config.outputs.primary_step, "synthesis");
}

#[test]
fn profiles_support_machine_readable_listing_and_inspection() {
    assert!(matches!(
        parse_cli(&strings(&["profiles", "--json"])),
        Ok(ParseAction::Execute(Command::Profiles(
            ProfilesArgs::List { json: true }
        )))
    ));
    assert!(matches!(
        parse_cli(&strings(&["profiles", "show", "quick-review"])),
        Ok(ParseAction::Execute(Command::Profiles(
            ProfilesArgs::Show { id }
        ))) if id == "quick-review"
    ));
}

#[test]
fn dependency_check_parser_keeps_the_concrete_pdf_input() {
    let action = parse_cli(&strings(&[
        "check",
        "--profile",
        "paddle-review",
        "--input",
        "/tmp/paper.PDF",
        "--interpret-as",
        "document",
        "--json",
    ]))
    .unwrap();
    let ParseAction::Execute(Command::Check(parsed)) = action else {
        panic!("expected parsed dependency check");
    };
    assert_eq!(parsed.input.as_deref(), Some("/tmp/paper.PDF"));
    assert_eq!(parsed.input_interpretation.as_deref(), Some("document"));
    assert_eq!(parsed.profile_id.as_deref(), Some("paddle-review"));
    assert!(parsed.json);
}

#[test]
fn engine_commands_use_the_managed_parser_id_and_confirm_uninstall() {
    assert!(matches!(
        parse_cli(&strings(&["engines", "install", "paddle"])),
        Ok(ParseAction::Execute(Command::Engines(
            EnginesArgs::Install { id }
        ))) if id == "paddleocr-vl-parser"
    ));
    assert!(parse_cli(&strings(&["engines", "uninstall", "paddle"])).is_err());
    assert!(matches!(
        parse_cli(&strings(&[
            "engines",
            "uninstall",
            "paddleocr-vl-parser",
            "--yes"
        ])),
        Ok(ParseAction::Execute(Command::Engines(
            EnginesArgs::Uninstall { id }
        ))) if id == "paddleocr-vl-parser"
    ));
}

#[test]
fn batch_parser_requires_a_folder_and_supports_report_export() {
    let action = parse_cli(&strings(&[
        "batch",
        "--input-dir",
        "/tmp/papers",
        "--profile",
        "quick-review",
        "--out-dir",
        "/tmp/reports",
        "--force",
    ]))
    .unwrap();
    let ParseAction::Execute(Command::Batch(parsed)) = action else {
        panic!("expected parsed batch command");
    };
    assert_eq!(parsed.input_dir, "/tmp/papers");
    assert_eq!(parsed.profile_id.as_deref(), Some("quick-review"));
    assert_eq!(parsed.out_dir.as_deref(), Some("/tmp/reports"));
    assert!(parsed.force);
    assert!(parse_cli(&strings(&["batch", "--profile", "quick-review"])).is_err());
}

#[test]
fn batch_output_names_fail_before_overwriting_colliding_stems() {
    let temp = tempfile::tempdir().unwrap();
    let inputs = strings(&["/tmp/paper.pdf", "/tmp/paper.docx"]);
    let error = prepare_batch_outputs(temp.path().to_str(), &inputs, false).unwrap_err();
    assert!(error.contains("multiple inputs would write"));
}

#[test]
fn report_outputs_require_force_before_replacing_a_file() {
    let temp = tempfile::tempdir().unwrap();
    let output = temp.path().join("report.md");
    write_report_file(&output, "first", false).unwrap();
    assert!(write_report_file(&output, "second", false).is_err());
    write_report_file(&output, "second", true).unwrap();
    assert_eq!(std::fs::read_to_string(output).unwrap(), "second");
}

#[test]
fn output_validation_rejects_existing_files_and_missing_directories() {
    let temp = tempfile::tempdir().unwrap();
    let output = temp.path().join("report.md");
    std::fs::write(&output, "existing").unwrap();
    assert!(validate_output_path(&output, false).is_err());
    assert!(validate_output_path(&output, true).is_ok());
    assert!(validate_output_path(&temp.path().join("missing/report.md"), false).is_err());
}

#[test]
fn interruption_errors_map_to_shell_interrupt_status() {
    assert!(is_interruption("Pipeline cancelled by interrupt"));
    assert!(is_interruption(
        "Pipeline cancellation timed out; child processes were terminated"
    ));
    assert!(is_interruption(
        "Engine installation cancelled by interrupt"
    ));
    assert!(is_interruption("Pipeline cancelled"));
    assert!(is_interruption("Pass 'technical/claude' cancelled"));
    assert!(!is_interruption("provider authentication failed"));
    assert!(!is_interruption("provider subscription cancelled"));
    assert!(!is_interruption(
        "provider process was interrupted unexpectedly"
    ));
}

#[test]
fn stdout_output_tolerates_a_closed_pipe() {
    struct Gone;
    impl std::io::Write for Gone {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::from(std::io::ErrorKind::BrokenPipe))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    // Must return instead of panicking: the runtime ignores SIGPIPE, and a
    // panic here would turn a finished run into exit status 101.
    assert!(!emit_to(&mut Gone, "report"));
    let mut captured = Vec::new();
    assert!(emit_to(&mut captured, "report"));
    assert_eq!(captured, b"report\n");
}

#[test]
fn relative_cli_inputs_are_resolved_against_the_current_directory() {
    let cwd = std::env::current_dir().unwrap();
    let resolved = absolutize("paper.pdf").unwrap();
    assert_eq!(Path::new(&resolved), cwd.join("paper.pdf"));
    assert!(Path::new(&resolved).is_absolute());
    // An already absolute path (in the host's own form) is returned unchanged.
    let absolute = cwd.join("paper.pdf").to_string_lossy().into_owned();
    assert_eq!(absolutize(&absolute).unwrap(), absolute);
    let attachments = ["prompts/auto_review/catalog/README.md", "src"];
    let extra = absolutize_inputs(
        HashMap::from([("appendix".to_string(), "./a.tex".to_string())]),
        strings(&attachments),
    )
    .unwrap();
    assert_eq!(Path::new(&extra["appendix"]), cwd.join("./a.tex"));
    for file in attachments {
        assert!(extra.values().any(|path| Path::new(path) == cwd.join(file)));
    }
}

#[test]
fn model_flags_choose_one_review_model() {
    let parsed = parse_cli(&strings(&[
        "run",
        "--input",
        "paper.pdf",
        "--model",
        "claude:claude-opus-5-5:MAX",
        "--model-everywhere",
    ]))
    .unwrap();
    let ParseAction::Execute(Command::Run(args)) = parsed else {
        panic!("expected a run");
    };
    let overrides = args.model.overrides().unwrap();
    let review = overrides.review.unwrap();
    assert_eq!(
        (
            review.provider.as_str(),
            review.model.as_str(),
            review.effort.as_str()
        ),
        ("claude", "claude-opus-5-5", "max")
    );
    assert!(overrides.clear_settings_exceptions && overrides.override_workflow_pins);

    let ParseAction::Execute(Command::Batch(batch)) = parse_cli(&strings(&[
        "batch",
        "--input-dir",
        "papers",
        "--model",
        "chatgpt",
    ]))
    .unwrap() else {
        panic!("expected a batch");
    };
    let review = batch.model.overrides().unwrap().review.unwrap();
    assert_eq!(
        (review.provider.as_str(), review.model.as_str()),
        ("codex", "")
    );

    assert!(parse_cli(&strings(&["run", "--model", "gpt"])).is_err());
    assert!(parse_cli(&strings(&["run", "--model-everywhere"])).is_err());
    assert!(parse_cli(&strings(&["run", "--model", "claude", "--model", "local"])).is_err());
}

#[test]
fn author_note_cli_option_is_literal_and_supported_by_run_check_and_batch() {
    let text = "Model assumptions\n{var:literal}";
    for (command, input) in [
        ("run", "--input"),
        ("check", "--input"),
        ("batch", "--input-dir"),
    ] {
        let parsed = parse_cli(&strings(&[
            command,
            input,
            "/tmp/paper",
            "--author-note",
            text,
        ]))
        .unwrap();
        let note = match parsed {
            ParseAction::Execute(Command::Run(args)) => args.author_note,
            ParseAction::Execute(Command::Check(args)) => args.author_note,
            ParseAction::Execute(Command::Batch(args)) => args.author_note,
            _ => panic!("unexpected command"),
        };
        assert_eq!(note.as_deref(), Some(text));
        assert!(parse_cli(&strings(&[
            command,
            input,
            "/tmp/paper",
            "--author-note",
            "a",
            "--author-note",
            "b"
        ]))
        .is_err());
    }
}

#[test]
fn exact_model_ids_and_limits_are_identical_for_run_check_and_batch() {
    for (command, input) in [
        ("run", "--input"),
        ("check", "--input"),
        ("batch", "--input-dir"),
    ] {
        let parsed = parse_cli(&strings(&[
            command,
            input,
            "paper",
            "--model",
            "local:qwen2.5:14b",
            "--thinking",
            "high",
            "--model-everywhere",
            "--max-cost",
            "1.25",
            "--max-calls",
            "3",
            "--max-minutes",
            "10",
        ]))
        .unwrap();
        let (model, limits) = match parsed {
            ParseAction::Execute(Command::Run(args)) => (args.model, args.limits),
            ParseAction::Execute(Command::Check(args)) => (args.model, args.limits),
            ParseAction::Execute(Command::Batch(args)) => (args.model, args.limits),
            _ => panic!("unexpected command"),
        };
        let model = model.overrides().unwrap();
        let choice = model.review.unwrap();
        assert_eq!(
            (
                choice.provider.as_str(),
                choice.model.as_str(),
                choice.effort.as_str()
            ),
            ("local", "qwen2.5:14b", "high")
        );
        assert!(model.override_workflow_pins && model.clear_settings_exceptions);
        assert_eq!(limits.overrides().max_cost_usd, Some(1.25));
        assert_eq!(limits.overrides().max_calls, Some(3));
        assert_eq!(limits.overrides().max_minutes, Some(10));
    }
    let ParseAction::Execute(Command::Check(args)) = parse_cli(&strings(&[
        "check",
        "--model-id",
        "namespace:model:high",
        "--model",
        "chatgpt",
        "--thinking",
        "low",
    ]))
    .unwrap() else {
        panic!("expected check");
    };
    let choice = args.model.overrides().unwrap().review.unwrap();
    assert_eq!(choice.model, "namespace:model:high");
    assert_eq!(choice.effort, "low");
    for options in [
        vec!["check", "--thinking", "high"],
        vec!["check", "--model", "local:tag", "--model-id", "tag:other"],
        vec!["check", "--model", "claude:x:high", "--thinking", "low"],
        vec!["check", "--max-calls", "1", "--max-calls", "2"],
    ] {
        assert!(parse_cli(&strings(&options)).is_err(), "{options:?}");
    }
}

#[test]
fn workflow_loader_accepts_a_single_utf8_signature_and_still_validates_json() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workflow.json");
    let template = crate::pipeline_config::workflow_template().unwrap();
    std::fs::write(&path, format!("\u{feff}{}", template.canonical_json)).unwrap();
    let loaded = load_cli_workflow(path.to_str().unwrap()).unwrap();
    assert_eq!(loaded.document.fingerprint, template.fingerprint);
    std::fs::write(&path, "\u{feff}{malformed").unwrap();
    assert!(load_cli_workflow(path.to_str().unwrap()).is_err());
}

#[test]
fn models_commands_name_what_they_act_on() {
    let parse = |words: &[&str]| {
        let words: Vec<String> = words.iter().map(|word| word.to_string()).collect();
        parse_cli(&words)
    };
    let run = |words: &[&str]| match parse(words) {
        Ok(ParseAction::Execute(Command::Models(args))) => args,
        _ => panic!("{words:?}"),
    };
    assert_eq!(run(&["models"]), ModelsArgs::List { json: false });
    assert_eq!(
        run(&["models", "install", "Qwen/Toy-GGUF"]),
        ModelsArgs::Install {
            model: "Qwen/Toy-GGUF".into(),
            version: None
        }
    );
    // Deleting several gigabytes takes a word more.
    assert!(parse(&["models", "remove", "Qwen/Toy-GGUF", "Q8_0"]).is_err());
    assert!(parse(&["models", "install"]).is_err());
    assert!(matches!(
        parse(&["help", "models"]),
        Ok(ParseAction::Help(_))
    ));
}
