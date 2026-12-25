//! The `pipeline-cli` program. Its commands are in `cli/`, in the library.
// Source builds retain the standalone CLI; releases share the desktop engine.
#[cfg(feature = "cli-launcher")]
#[path = "../cli/launcher.rs"]
mod launcher;

fn main() {
    #[cfg(feature = "cli-launcher")]
    launcher::main();
    #[cfg(not(feature = "cli-launcher"))]
    {
        // Codex reads the ChatGPT access token from whichever program started it.
        if pipeline_gui_lib::print_chatgpt_token_if_requested() {
            return;
        }
        pipeline_gui_lib::run_cli(std::env::args().skip(1).collect());
    }
}
