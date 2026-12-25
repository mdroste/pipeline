#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! The app's program. It first answers when it was started for one of its helper
//! jobs.

fn main() {
    if pipeline_gui_lib::print_chatgpt_token_if_requested() {
        return;
    }
    if pipeline_gui_lib::run_headless_if_requested() {
        return;
    }
    if pipeline_gui_lib::run_command_guard_if_requested() {
        return;
    }
    if pipeline_gui_lib::run_pdf_helper_if_requested() {
        return;
    }
    pipeline_gui_lib::run()
}
