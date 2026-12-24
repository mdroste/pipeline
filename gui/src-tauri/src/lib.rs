#![recursion_limit = "256"]

pub mod agent_runtime;
mod app_close;
mod app_menu;
pub mod auto_review;
pub mod cli;
pub mod cli_tools;
pub mod commands;
pub mod connections;
mod dashboard;
pub mod deps;
mod disk_space;
pub mod document_bundle;
pub mod emit;
pub mod engines;
pub mod env;
pub mod file_stream;
pub mod file_viewer;
pub mod findings;
mod http_client;
pub mod local_models;
mod main_window;
mod model_calls;
pub mod model_catalog;
pub mod models;
pub mod orchestration;
pub mod orientation_contract;
pub mod output;
mod pangram;
pub mod pipeline;
pub mod pipeline_config;
pub mod process;
pub mod projects;
pub mod prompts;
mod public_web;
mod regex_cache;
pub mod researcher;
pub mod run_scope;
pub mod runs;
pub mod safety;
mod scholarly;
pub mod settings;
mod single_instance;
mod stata;
pub mod storage;
#[cfg(test)]
mod test_home;
pub mod updates;
mod usage_allowance;
pub mod workbench;
use tauri::Manager;

/// Signal to a packaging smoke test that the native window loaded the
/// frontend and completed a Tauri IPC round trip. In normal application runs
/// the environment variable is absent and this command is a no-op.
#[tauri::command]
fn mark_smoke_ready() -> Result<bool, String> {
    write_smoke_ready(std::env::var_os("PIPELINE_SMOKE_READY_FILE"))
}

fn write_smoke_ready(path: Option<std::ffi::OsString>) -> Result<bool, String> {
    let Some(path) = path else {
        return Ok(false);
    };
    std::fs::write(std::path::PathBuf::from(path), b"ready\n")
        .map_err(|error| format!("failed to write smoke-test readiness marker: {error}"))?;
    Ok(true)
}

// Generate once: on macOS the macro emits the executable's Info.plist symbol.
fn app_context() -> tauri::Context<tauri::Wry> {
    tauri::generate_context!()
}

pub fn run() {
    process::suppress_windows_error_dialogs();
    let Ok(instance) = single_instance::claim() else {
        return;
    };
    let builder = tauri::Builder::default();
    #[cfg(feature = "e2e")]
    let builder = builder
        .plugin(tauri_plugin_wdio::init())
        .plugin(tauri_plugin_wdio_webdriver::init());
    #[cfg(target_os = "macos")]
    let builder = builder
        .menu(app_menu::build)
        .on_menu_event(app_menu::handle_event);

    builder
        .manage(app_close::CloseState::default())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .on_page_load(|webview, payload| {
            if webview.label() == "main"
                && matches!(payload.event(), tauri::webview::PageLoadEvent::Started)
            {
                file_stream::release_captures();
                #[cfg(target_os = "macos")]
                workbench::voice::reset();
                // A reload skips React cleanup, so drop the old page's guards.
                app_close::reset_guards(webview.app_handle());
            }
        })
        .register_asynchronous_uri_scheme_protocol(
            file_stream::SCHEME,
            |context, request, responder| {
                let is_main = context.webview_label() == "main";
                // Honor the configured dev server without allowing arbitrary local origins.
                let dev_origin = context
                    .app_handle()
                    .config()
                    .build
                    .dev_url
                    .as_ref()
                    .map(|url| url.origin().ascii_serialization());
                tauri::async_runtime::spawn(async move {
                    let permit = file_stream::admit(&request, is_main).await;
                    let (response, _permit) = tokio::task::spawn_blocking(move || {
                        (
                            file_stream::handle(&request, is_main, dev_origin.as_deref()),
                            Some(permit),
                        )
                    })
                    .await
                    .unwrap_or_else(|_| {
                        let mut response = tauri::http::Response::new(Vec::new());
                        *response.status_mut() = tauri::http::StatusCode::INTERNAL_SERVER_ERROR;
                        (response, None)
                    });
                    responder.respond(response);
                });
            },
        )
        .setup(|app| {
            main_window::create(app)?;
            if let Some(instance) = instance {
                let handle = app.handle().clone();
                instance.serve(move || app_close::show_main_window(&handle));
            }
            // Pin storage before any recovery or background work opens a store.
            // Settings remains accessible if a configured drive is unavailable.
            let _ = storage::data_root();
            env::initialize_resources(app.path().resource_dir().ok());
            // Listing %TEMP% can be slow, so it doesn't hold the first paint.
            std::thread::spawn(commands::cleanup_stale_print_exports);
            engines::schedule_stale_managed_engine_cleanup();
            std::thread::spawn(cli_tools::refresh_installed);
            engines::schedule_default_gpu_setup(crate::emit::from_app(app.handle().clone()));
            // Recovery scales with run history, so it must not hold the window
            // blank. The coordinator still starts after it.
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                let _ = runs::recover_resumable_runs();
                orchestration::start_if_present(handle);
                // Deleting expired runs can take as long as the disk does, so
                // it waits until the coordinator is running. So does shrinking
                // saved reports, which also covers runs saved before it existed.
                let _ = runs::empty_expired_trash();
                runs::enable_background_compaction();
            });
            // The login shell can take seconds, so its PATH is ready before the
            // first provider check has to wait for it.
            std::thread::spawn(|| {
                let _ = env::full_path();
            });
            workbench::programs::commands::start(app.handle().clone());
            updates::start(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_close::set_app_close_guard,
            app_close::acknowledge_quit_request,
            app_close::app_close_hides,
            app_close::complete_app_close,
            workbench::programs::commands::workbench_program,
            workbench::programs::commands::workbench_research_activity,
            workbench::programs::commands::workbench_followups,
            orchestration::commands::task_prepare,
            orchestration::missions::commands::mission_prepare,
            orchestration::missions::commands::mission_choices,
            orchestration::missions::commands::mission_list,
            orchestration::missions::commands::mission_get,
            orchestration::missions::commands::mission_events,
            orchestration::missions::commands::mission_methods,
            orchestration::missions::commands::mission_control,
            orchestration::missions::commands::mission_accept_assessment,
            orchestration::missions::commands::mission_answer,
            orchestration::missions::commands::mission_retain_method,
            orchestration::missions::commands::mission_export,
            orchestration::missions::commands::mission_evidence,
            orchestration::commands::automation_usage,
            orchestration::commands::automation_review_estimate,
            orchestration::discovery::commands::discovery_budget_preview,
            orchestration::discovery::commands::discovery_start,
            orchestration::discovery::commands::discovery_list,
            orchestration::discovery::commands::discovery_get,
            orchestration::discovery::activity::discovery_activity,
            orchestration::discovery::commands::discovery_candidates,
            orchestration::discovery::commands::discovery_paper,
            orchestration::discovery::commands::discovery_select,
            orchestration::discovery::commands::discovery_control,
            orchestration::discovery::commands::discovery_accept_assessment,
            orchestration::discovery::commands::discovery_export,
            orchestration::discovery::commands::discovery_events,
            orchestration::commands::task_list,
            orchestration::commands::automation_list,
            orchestration::deletion::automation_delete,
            orchestration::commands::task_get,
            orchestration::commands::task_events,
            orchestration::commands::task_control,
            orchestration::commands::task_input,
            orchestration::commands::task_schedules,
            orchestration::commands::task_run_schedule,
            orchestration::commands::task_schedule_runs,
            orchestration::commands::automation_result,
            orchestration::commands::task_update_schedule,
            orchestration::commands::task_delete_schedule,
            orchestration::commands::task_mark_seen,
            orchestration::commands::task_notices_ready,
            orchestration::commands::task_preview_times,
            orchestration::commands::task_saved_chains,
            orchestration::commands::task_save_chain,
            orchestration::commands::task_validate_chain,
            orchestration::commands::task_background,
            orchestration::commands::task_sessions,
            orchestration::input_files::task_input_files,
            orchestration::input_files::task_validate_input_file,
            orchestration::commands::task_proposals,
            orchestration::commands::task_prepare_proposal,
            orchestration::commands::task_export_artifact,
            orchestration::commands::task_storage_issues,
            orchestration::commands::task_delivered_files,
            orchestration::commands::task_save_delivered_file,
            orchestration::commands::task_export_chain,
            orchestration::commands::task_step_output,
            commands::export::read_full_report,
            commands::export::save_report_md,
            commands::export::save_report_html,
            commands::export::save_report_docx,
            commands::export::save_report_docx_comments,
            commands::export::save_report_annotated_pdf,
            commands::export::save_all_artifacts,
            commands::export::export_run_package,
            commands::export::reveal_export_in_folder,
            commands::export::print_report_html,
            commands::export::save_report_pdf,
            commands::artifacts::cancel_pipeline,
            commands::lifecycle::cancel_pass,
            commands::artifacts::get_run_manifest,
            commands::artifacts::read_artifact,
            commands::artifacts::read_pdf_artifact_page,
            commands::artifacts::read_pdf_artifact_bytes,
            commands::artifacts::read_pdf_artifact_raw,
            commands::artifacts::reveal_run_artifact,
            commands::artifacts::open_run_artifact,
            commands::artifacts::open_run_artifact_stream,
            commands::artifacts::read_page_artifact,
            commands::artifacts::list_run_exhibits,
            commands::artifacts::read_run_page_region,
            commands::artifacts::list_runs,
            commands::artifacts::get_run_report,
            commands::artifacts::reconcile_runs,
            commands::artifacts::update_run_meta,
            commands::artifacts::delete_run,
            commands::artifacts::list_trashed_runs,
            commands::artifacts::restore_trashed_run,
            commands::artifacts::permanently_delete_trashed_run,
            commands::artifacts::runs_disk_usage,
            commands::artifacts::preview_purge_runs,
            commands::artifacts::purge_runs,
            commands::artifacts::save_text_file,
            // Batch queue
            commands::batch::start_batch,
            commands::batch::get_batch_status,
            commands::batch::cancel_batch,
            commands::batch::list_input_files,
            // Resume / partial re-run
            commands::rerun::rerun_requirements,
            // Review run queue (several reviews at once)
            commands::run_queue::enqueue_run,
            commands::run_queue::enqueue_batch,
            commands::run_queue::enqueue_rerun,
            commands::run_queue::list_run_queue,
            commands::run_queue::set_paddle_paused,
            commands::run_queue::get_queued_run_result,
            commands::run_queue::dismiss_queued_runs,
            commands::run_queue::waiting::list_left_reviews,
            commands::run_queue::waiting::dismiss_left_reviews,
            // Annotations
            commands::artifacts::get_annotations,
            commands::artifacts::save_annotations,
            commands::artifacts::draft_calibration,
            // Local projects group immutable runs without changing them.
            projects::list_projects,
            projects::create_project,
            projects::update_project,
            projects::set_project_run,
            projects::revisions::track_project_reviews,
            projects::delete_project,
            projects::list_trashed_projects,
            projects::restore_trashed_project,
            projects::permanently_delete_trashed_project,
            projects::ledger::sync_project_issue_ledger,
            projects::ledger::update_project_issue,
            projects::ledger::merge_project_issues,
            // Workbench research-store boundary. All database calls run on a
            // dedicated bounded blocking pool rather than Tauri's async runtime.
            workbench::commands::workbench_create_workspace,
            workbench::commands::workbench_register_workspace_root,
            workbench::commands::workbench_clear_workspace_root,
            workbench::commands::workbench_get_workspace,
            workbench::commands::workbench_project_folders,
            workbench::commands::workbench_add_project_folder,
            workbench::commands::workbench_rename_project_folder,
            workbench::commands::workbench_remove_project_folder,
            workbench::commands::workbench_set_conversation_folder,
            workbench::commands::workbench_edit_folder,
            workbench::commands::workbench_workspace_for_folder,
            workbench::commands::workbench_list_workspaces,
            workbench::commands::workbench_update_workspace,
            workbench::commands::workbench_create_session,
            workbench::commands::workbench_update_session,
            workbench::commands::workbench_move_session,
            workbench::commands::workbench_delete_session,
            workbench::commands::workbench_get_title_preferences,
            workbench::commands::workbench_save_title_preferences,
            workbench::commands::workbench_generate_session_title,
            workbench::commands::workbench_draft_style_notes,
            workbench::commands::workbench_propose_passage_revision,
            workbench::commands::workbench_passage_comments,
            workbench::commands::workbench_review_edit_plan,
            workbench::commands::workbench_review_edit_source,
            workbench::commands::workbench_add_passage_comment,
            workbench::commands::workbench_passage_build,
            workbench::commands::workbench_conversation_index,
            workbench::commands::workbench_message_search,
            workbench::commands::workbench_cancel_message_search,
            workbench::commands::workbench_list_sessions,
            workbench::commands::workbench_session_snapshot,
            workbench::commands::workbench_conversation_snapshot,
            workbench::commands::workbench_transcript_page,
            workbench::commands::workbench_harness_catalog,
            workbench::commands::workbench_native_prompt_catalog,
            workbench::commands::workbench_effective_harness,
            workbench::commands::workbench_get_workspace_config,
            workbench::commands::workbench_save_workspace_config,
            workbench::commands::workbench_clone_preset,
            workbench::commands::workbench_update_preset,
            workbench::commands::workbench_create_note,
            workbench::commands::workbench_update_note,
            workbench::commands::workbench_list_notes,
            workbench::commands::workbench_import_paper,
            workbench::commands::workbench_list_structured_results,
            workbench::commands::workbench_list_papers,
            workbench::commands::workbench_update_document,
            workbench::commands::workbench_document_versions,
            workbench::commands::workbench_project_home,
            workbench::commands::workbench_set_overview_layout,
            workbench::commands::workbench_agent_locks,
            workbench::commands::workbench_set_agent_lock,
            workbench::commands::workbench_output_index,
            workbench::commands::workbench_add_discovered_output,
            workbench::commands::workbench_chat_brief,
            workbench::commands::workbench_project_tasks,
            workbench::commands::workbench_project_index,
            workbench::commands::workbench_repository_status,
            workbench::commands::workbench_repository_fetch,
            workbench::commands::workbench_version_control_state,
            workbench::commands::workbench_github_inspect,
            workbench::commands::workbench_citations,
            workbench::commands::workbench_project_map,
            workbench::commands::workbench_writing_progress,
            workbench::commands::workbench_project_map_dismiss,
            workbench::commands::workbench_project_checks,
            workbench::commands::workbench_project_since,
            workbench::commands::workbench_project_history,
            workbench::commands::workbench_project_earlier,
            workbench::commands::workbench_check_policy,
            workbench::commands::workbench_check_run,
            workbench::commands::workbench_submission_capture,
            workbench::commands::workbench_submission_export,
            workbench::commands::workbench_zotero_preview,
            workbench::commands::workbench_zotero_recent,
            workbench::commands::workbench_reading_queue,
            workbench::commands::workbench_reading_state,
            workbench::commands::workbench_zotero_import,
            workbench::commands::workbench_github_draft,
            workbench::commands::workbench_github_comment,
            workbench::commands::workbench_version_control_diff,
            workbench::commands::workbench_version_control_history,
            workbench::commands::workbench_version_control_commit,
            workbench::commands::workbench_version_control_action,
            workbench::commands::workbench_version_control_cancel,
            workbench::commands::workbench_desk_records,
            workbench::commands::workbench_research_object,
            workbench::commands::workbench_context_selection,
            workbench::commands::workbench_save_context_selection,
            workbench::commands::workbench_studio_mutate,
            workbench::commands::workbench_studio_export_file,
            workbench::commands::workbench_studio_records,
            workbench::commands::workbench_studio_history,
            workbench::commands::workbench_editor_file,
            workbench::commands::workbench_editor_external,
            workbench::commands::workbench_build_sync,
            workbench::commands::workbench_workflow_finding_preview,
            workbench::commands::workbench_finding_package_preview,
            workbench::commands::workbench_report_preview,
            workbench::commands::workbench_response_export,
            workbench::commands::workbench_focus_review,
            workbench::commands::workbench_earlier_records,
            workbench::commands::workbench_export_earlier_records,
            workbench::commands::workbench_working_file_preview,
            workbench::commands::workbench_project_capabilities,
            workbench::commands::workbench_preview_host_execution,
            workbench::commands::workbench_authorize_host_execution,
            workbench::commands::workbench_authorize_planned_execution,
            workbench::commands::workbench_project_mutate,
            workbench::commands::workbench_project_check_for_changes,
            workbench::commands::workbench_document_read,
            workbench::commands::workbench_file_read,
            workbench::commands::workbench_file_external,
            workbench::commands::workbench_file_open,
            workbench::commands::workbench_file_release,
            workbench::commands::workbench_file_table,
            workbench::commands::workbench_file_dictionary,
            workbench::commands::workbench_file_image_preview,
            workbench::commands::workbench_file_document_text,
            workbench::commands::workbench_file_list,
            workbench::commands::workbench_file_search,
            workbench::commands::workbench_file_stat,
            workbench::commands::workbench_conversation_file_open,
            workbench::commands::workbench_conversation_file_open_with,
            workbench::commands::workbench_conversation_folder_reveal,
            workbench::commands::workbench_conversation_file_read,
            workbench::commands::workbench_conversation_file_preview,
            workbench::commands::workbench_conversation_file_stat,
            workbench::commands::workbench_conversation_file_save,
            workbench::commands::workbench_conversation_file_run,
            workbench::commands::workbench_conversation_file_run_status,
            workbench::commands::workbench_conversation_file_run_stop,
            workbench::commands::workbench_conversation_file_list,
            workbench::commands::workbench_file_reveal,
            workbench::commands::workbench_anchor_mapping,
            workbench::commands::workbench_snapshot_preview,
            workbench::commands::workbench_task_session,
            workbench::commands::workbench_paper_read,
            workbench::commands::workbench_paper_search,
            workbench::commands::workbench_save_execution_profile,
            workbench::commands::workbench_delete_execution_profile,
            workbench::commands::workbench_list_execution_profiles,
            workbench::commands::workbench_detect_toolchains,
            workbench::commands::workbench_run_execution,
            workbench::commands::workbench_list_jobs,
            workbench::commands::workbench_script_command,
            workbench::commands::workbench_script_status,
            workbench::commands::workbench_automatic_python,
            workbench::commands::workbench_script_stop,
            workbench::commands::workbench_execution_preview,
            workbench::commands::workbench_export_figure,
            workbench::commands::workbench_execution_output,
            workbench::commands::workbench_job_log,
            workbench::commands::workbench_reconcile_job,
            workbench::commands::workbench_dismiss_job,
            workbench::commands::workbench_list_executions,
            workbench::commands::workbench_recent_executions,
            workbench::commands::workbench_weekly_digest,
            workbench::commands::workbench_execution_summary,
            workbench::commands::workbench_cancel_execution,
            workbench::commands::workbench_list_recipes,
            workbench::commands::workbench_clone_recipe,
            workbench::commands::workbench_update_recipe,
            workbench::commands::workbench_check_recipe_inputs,
            workbench::commands::workbench_start_recipe,
            workbench::commands::workbench_complete_recipe,
            workbench::commands::workbench_list_recipe_runs,
            workbench::commands::workbench_performance_budgets,
            workbench::commands::workbench_record_performance,
            workbench::commands::workbench_record_research_evaluation,
            workbench::commands::workbench_list_research_evaluations,
            workbench::commands::workbench_project_review_links,
            workbench::commands::workbench_review_project,
            workbench::commands::workbench_prepare_review_handoff,
            workbench::commands::workbench_link_review_handoff,
            workbench::commands::workbench_missing_backup_files,
            workbench::commands::workbench_export_research_archive,
            workbench::commands::workbench_inspect_research_archive,
            workbench::commands::workbench_preview_project_exchange,
            workbench::commands::workbench_export_project_exchange,
            workbench::commands::workbench_inspect_project_exchange,
            workbench::commands::workbench_preview_project_exchange_import,
            workbench::commands::workbench_import_project_exchange,
            workbench::commands::workbench_list_exchange_conflicts,
            workbench::commands::workbench_resolve_exchange_conflict,
            workbench::commands::workbench_storage_report,
            workbench::commands::workbench_sync_status,
            workbench::commands::workbench_sync_configure,
            workbench::commands::workbench_sync_stop,
            workbench::commands::workbench_sync_forget_computer,
            workbench::commands::workbench_sync_now,
            workbench::commands::workbench_sync_publish,
            workbench::commands::workbench_sync_read_version,
            workbench::commands::workbench_prune_storage,
            workbench::commands::workbench_restore_trash,
            workbench::commands::workbench_empty_trash,
            workbench::commands::workbench_draft_workflow,
            workbench::commands::workbench_import_research_archive,
            workbench::commands::workbench_export_conversation,
            workbench::commands::workbench_reconcile_workspace_roots,
            workbench::commands::workbench_codex_connect,
            workbench::commands::workbench_codex_account_state,
            workbench::commands::workbench_codex_login_start,
            workbench::commands::workbench_codex_login_cancel,
            workbench::commands::workbench_codex_logout,
            workbench::commands::workbench_codex_model_catalog,
            workbench::claude::transport::workbench_claude_model_catalog,
            workbench::api::config::workbench_api_model_catalog,
            workbench::commands::workbench_codex_validate_model_selection,
            workbench::claude::usage::workbench_claude_rate_limits,
            workbench::shell::workbench_shell_status,
            workbench::commands::workbench_codex_send_turn,
            workbench::commands::workbench_codex_interrupt_turn,
            workbench::commands::workbench_codex_reconcile_session,
            workbench::commands::codex::requests::workbench_codex_resolve_server_request,
            workbench::commands::workbench_clear_chat_approvals,
            workbench::commands::codex::requests::workbench_codex_pending_requests,
            workbench::commands::workbench_active_turns,
            #[cfg(target_os = "macos")]
            workbench::voice::workbench_voice_start,
            #[cfg(target_os = "macos")]
            workbench::voice::workbench_voice_stop,
            commands::settings::get_settings,
            commands::settings::save_settings,
            commands::settings::discard_undecryptable_secret,
            commands::settings::get_model_catalog,
            local_models::commands::local_models_overview,
            local_models::commands::local_models_progress,
            local_models::commands::local_models_start,
            local_models::commands::local_engine_install,
            local_models::commands::local_engine_remove,
            local_models::commands::local_engine_unload,
            local_models::commands::local_engine_allow_again,
            local_models::commands::local_hub_search,
            local_models::commands::local_hub_page,
            local_models::commands::local_hub_token,
            local_models::commands::local_model_download,
            local_models::commands::local_model_pause,
            local_models::commands::local_model_resume,
            local_models::commands::local_model_remove,
            local_models::commands::local_model_updates,
            local_models::commands::local_model_check,
            commands::profiles::get_pipeline_config,
            commands::review_setup::get_run_setup,
            commands::review_setup::get_auto_review_catalog,
            commands::review_setup::resolve_orientation_schema_catalogs,
            commands::review_setup::get_auto_review_specialist_step,
            commands::review_setup::get_execution_plan,
            commands::review_setup::get_model_roster,
            commands::review_pdf::review_pdf_options,
            pipeline::analyzers::registry::list_analyzers,
            commands::profiles::save_pipeline_config,
            commands::review_setup::get_default_parallel_template,
            commands::review_setup::get_default_prompt,
            commands::review_setup::get_orientation_defaults,
            commands::review_setup::get_findings_output_schema,
            commands::review_setup::preview_provider_schema,
            commands::review_setup::get_auto_review_orientation_defaults,
            // Profile management
            commands::profiles::list_profiles,
            commands::profiles::get_active_profile,
            commands::profiles::get_profile_config,
            commands::profiles::create_profile,
            commands::profiles::duplicate_profile,
            commands::profiles::rename_profile,
            commands::profiles::delete_profile,
            commands::profiles::switch_profile,
            // Export/import
            commands::profiles::export_item,
            commands::profiles::import_item,
            commands::profiles::export_profile,
            commands::profiles::import_profile,
            commands::profiles::export_bundle,
            commands::profiles::import_bundle,
            // Update check
            commands::maintenance::check_for_update,
            commands::maintenance::update_status,
            commands::maintenance::update_set_automatic,
            commands::maintenance::update_install_state,
            commands::maintenance::update_install_start,
            commands::maintenance::update_install_cancel,
            commands::maintenance::update_install_restart,
            commands::maintenance::update_running_automations,
            commands::maintenance::update_has_local_jobs,
            commands::maintenance::open_pipeline_dir,
            dashboard::auth::dashboard_sign_in,
            dashboard::auth::dashboard_cancel_sign_in,
            dashboard::connections::dashboard_connections,
            dashboard::dashboard_library,
            dashboard::dashboard_feed,
            dashboard::papers::dashboard_papers,
            pangram::pangram_account,
            pangram::pangram_connect,
            pangram::pangram_credits,
            pangram::pangram_disconnect,
            pangram::quote::pangram_quote,
            pangram::quote::pangram_text,
            commands::maintenance::get_storage_settings,
            commands::maintenance::set_storage_directory,
            researcher::commands::researcher_profile,
            researcher::commands::researcher_save_note,
            researcher::commands::researcher_add_sample,
            researcher::commands::researcher_update_sample,
            researcher::commands::researcher_remove_sample,
            researcher::commands::researcher_open_folder,
            // Managed local engines
            commands::maintenance::list_engines,
            commands::maintenance::cli_tools_status,
            commands::maintenance::install_cli_tools,
            commands::maintenance::uninstall_cli_tools,
            commands::maintenance::install_engine,
            commands::maintenance::uninstall_engine,
            commands::maintenance::cancel_engine_install,
            pipeline::codex_server::connection::workflow_codex_status,
            pipeline::codex_server::connection::workflow_codex_acknowledge_attempt,
            pipeline::codex_server::connection::workflow_codex_reconcile_attempt,
            pipeline::codex_server::connection::workflow_codex_reveal_attempt,
            agent_runtime::codex::chatgpt::chatgpt_account_status,
            agent_runtime::codex::chatgpt::chatgpt_login_start,
            agent_runtime::codex::chatgpt::chatgpt_login_cancel,
            agent_runtime::codex::chatgpt::chatgpt_logout,
            agent_runtime::codex::chatgpt::chatgpt_select_existing_account,
            agent_runtime::codex::chatgpt::chatgpt_model_catalog,
            agent_runtime::codex::chatgpt::chatgpt_note_seen,
            app_menu::set_sidebar_menu_collapsed,
            #[cfg(target_os = "macos")]
            main_window::traffic_light_center,
            mark_smoke_ready,
        ])
        .build(app_context())
        .expect("error while building tauri application")
        .run(|app, event| match event {
            tauri::RunEvent::ExitRequested { api, code, .. } => {
                app_close::on_exit_requested(app, &api, code)
            }
            tauri::RunEvent::Exit => {
                single_instance::closing();
                stop_runtimes();
                // `run` never returns, so temp cleanup must happen here.
                commands::cleanup_print_export();
                single_instance::release();
            }
            // AppKit does not show a window hidden by background operation
            // again when the Dock icon is clicked or the app is reopened.
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Reopen {
                has_visible_windows: false,
                ..
            } => app_close::show_main_window(app),
            _ => {}
        });
}

/// Stop every runtime that owns child processes. Runs on normal exit and
/// before the Windows updater ends the process, which skips the exit event.
fn stop_runtimes() {
    // First, so no answer given while the app closes still changes a file.
    workbench::host_requests::withdraw_all();
    // Before the coordinator, because stopping an automation can free a slot
    // for a waiting review, which would then leave the list.
    commands::run_queue::waiting::keep_for_next_launch();
    workbench::store::Store::close_idle_connection();
    workbench::shell::cancel_all();
    engines::cancel_install();
    // The coordinator stops the reviews it owns through its own adapter first.
    tauri::async_runtime::block_on(orchestration::shutdown());
    commands::lifecycle::stop_all_runs();
    tauri::async_runtime::block_on(workbench::claude::shutdown());
    tauri::async_runtime::block_on(workbench::api::shutdown());
    tauri::async_runtime::block_on(local_models::lm_studio::shutdown());
    local_models::engine::stop();
    tauri::async_runtime::block_on(workbench::research::jobs::shutdown());
    tauri::async_runtime::block_on(pipeline::codex_server::shutdown());
    tauri::async_runtime::block_on(workbench::runtime::stop_codex_runtime());
    tauri::async_runtime::block_on(agent_runtime::codex::chatgpt::shutdown());
    // Last, so it carries what the stopped conversations saved.
    tauri::async_runtime::block_on(workbench::commands::sync_before_exit());
    workbench::store::Store::close_idle_connection();
}

/// Internal mode Codex runs to read the ChatGPT access token.
pub fn print_chatgpt_token_if_requested() -> bool {
    agent_runtime::codex::chatgpt::provider::print_token_if_requested()
}

/// Internal Linux command guard mode, entered before desktop initialization.
pub fn run_command_guard_if_requested() -> bool {
    workbench::shell::run_guard_if_requested()
}

#[cfg(test)]
mod smoke_tests {
    use super::write_smoke_ready;

    #[test]
    fn readiness_marker_is_a_noop_without_ci_environment() {
        assert!(!write_smoke_ready(None).unwrap());
    }

    #[test]
    fn exit_stops_conversation_app_server_before_the_shared_account() {
        let source = include_str!("lib.rs");
        let stops = &source[source.find("fn stop_runtimes").unwrap()..];
        let codex = stops.find("stop_codex_runtime()").unwrap();
        assert!(codex < stops.find("chatgpt::shutdown()").unwrap());
    }

    #[test]
    fn exit_syncs_once_every_conversation_has_stopped() {
        let source = include_str!("lib.rs");
        let stops = &source[source.find("fn stop_runtimes").unwrap()..];
        let sync = stops.find("sync_before_exit()").unwrap();
        for stop in [
            "orchestration::shutdown()",
            "claude::shutdown()",
            "api::shutdown()",
            "stop_codex_runtime()",
        ] {
            assert!(stops.find(stop).unwrap() < sync, "{stop}");
        }
    }

    #[test]
    fn exit_stops_reviews_after_the_coordinator() {
        let source = include_str!("lib.rs");
        let stops = &source[source.find("fn stop_runtimes").unwrap()..];
        let coordinator = stops.find("orchestration::shutdown()").unwrap();
        assert!(coordinator < stops.find("stop_all_runs()").unwrap());
        assert!(stops.find("cancel_install()").unwrap() < coordinator);
        assert!(stops.find("keep_for_next_launch()").unwrap() < coordinator);
    }
}

pub mod cancellation;
pub mod process_tree;
