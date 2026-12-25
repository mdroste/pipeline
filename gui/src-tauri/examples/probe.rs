//! Checks the installed Codex CLI without a model turn: `workbench` for conversations,
//! `workflow` for reviews. See "No-model probe" in `docs/architecture.md`.

fn main() {
    // Codex reads the ChatGPT access token from whichever program started it.
    if pipeline_gui_lib::print_chatgpt_token_if_requested() {
        return;
    }
    match std::env::args().nth(1).as_deref() {
        Some("workbench") => workbench(),
        Some("workflow") => workflow(),
        _ => {
            eprintln!("Say which one to check: workbench or workflow");
            std::process::exit(2);
        }
    }
}

fn workbench() {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("Failed to start Workbench probe runtime: {error}");
            std::process::exit(1);
        }
    };
    match runtime.block_on(pipeline_gui_lib::run_workspace_probe()) {
        Ok(report) => match serde_json::to_string_pretty(&report) {
            Ok(json) => println!("{json}"),
            Err(error) => {
                eprintln!("Failed to serialize Workbench probe result: {error}");
                std::process::exit(1);
            }
        },
        Err(error) => {
            eprintln!("Workbench qualification probe failed: {error}");
            std::process::exit(1);
        }
    }
}

fn workflow() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("probe runtime");
    match runtime.block_on(pipeline_gui_lib::run_review_probe()) {
        Ok(report) => println!(
            "{}",
            serde_json::to_string_pretty(&report).expect("probe JSON")
        ),
        Err(error) => {
            eprintln!("Workflow Codex qualification failed: {error}");
            std::process::exit(1);
        }
    }
}
