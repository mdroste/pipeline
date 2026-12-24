//! Headless CLI for Pipeline.
//!
//! The CLI captures the same settings/profile snapshot and runs the same
//! dependency preflight and execution engine as the desktop app. Progress is
//! printed to stderr; a single report goes to stdout or `--out`.
//!
//! `project` concerns no review. It reads a project folder's map and prints
//! it, and writes nothing.

// Helpers stay outside src/bin: the Tauri bundler treats src/bin/<dir>
// as another binary, even when it only contains private source modules.
#[path = "cli/args.rs"]
mod args;
#[path = "cli/engines.rs"]
mod engines;
#[path = "cli/help.rs"]
mod help;
#[path = "cli/interrupt.rs"]
mod interrupt;
#[path = "cli_io.rs"]
mod io;
#[path = "cli/models.rs"]
mod models;
#[path = "cli/profiles.rs"]
mod profiles;
#[path = "cli/project.rs"]
mod project;
#[path = "cli/run.rs"]
mod run;
#[path = "cli/workflow.rs"]
mod workflow;

use args::{parse_cli, Command, ParseAction};
use engines::cmd_engines;
use io::{emit_stdout, output_exit_code};
use models::cmd_models;
use profiles::cmd_profiles;
use project::cmd_project;
use run::{cmd_batch, cmd_check, cmd_run};
use workflow::cmd_workflow;

pub fn run(args: Vec<String>) -> ! {
    crate::process::suppress_windows_error_dialogs();
    let action = match parse_cli(&args) {
        Ok(action) => action,
        Err(error) => {
            eprintln!("error: {error}\n\nTry `pipeline-cli --help` for usage.");
            std::process::exit(2);
        }
    };

    let command = match action {
        ParseAction::Help(help) => {
            emit_stdout(help.trim_end_matches('\n'));
            std::process::exit(output_exit_code(0));
        }
        ParseAction::Version => {
            emit_stdout(&format!("pipeline-cli {}", env!("CARGO_PKG_VERSION")));
            std::process::exit(output_exit_code(0));
        }
        ParseAction::Execute(command) => command,
    };

    crate::env::initialize_resources(None);
    crate::agent_runtime::codex::chatgpt::run_from_command_line();
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(error) => {
            eprintln!("Failed to start runtime: {error}");
            std::process::exit(1);
        }
    };
    let code = rt.block_on(async {
        let code = dispatch(command).await;
        crate::pipeline::codex_server::shutdown().await;
        crate::local_models::lm_studio::shutdown().await;
        crate::local_models::engine::stop();
        // After the runtimes that read its token.
        crate::agent_runtime::codex::chatgpt::shutdown().await;
        code
    });
    std::process::exit(output_exit_code(code));
}

async fn dispatch(command: Command) -> i32 {
    match command {
        Command::Run(args) => cmd_run(args).await,
        Command::Check(args) => cmd_check(args).await,
        Command::Batch(args) => cmd_batch(args).await,
        Command::Workflow(args) => cmd_workflow(args),
        Command::Profiles(args) => cmd_profiles(args),
        Command::Engines(args) => cmd_engines(args).await,
        Command::Models(args) => cmd_models(args).await,
        Command::Project(args) => cmd_project(args),
    }
}

#[cfg(test)]
#[path = "cli_tests.rs"]
mod tests;
