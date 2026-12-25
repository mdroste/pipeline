//! Installing and removing an engine by its ID.
use super::{
    acquire_install_guard, check_install_space, cleanup_managed_engine_storage_locked,
    dismiss_gpu_setup, emit_phase, engine, ensure_native_path, gpu_recognition_root_at,
    gpu_recognition_sound, install_gpu_recognition, install_paddle_full_parser,
    install_space_requirement, log, new_install_recognition_backend, off_async_worker,
    paddle_parser_root, paddle_parser_version_root, paddle_paths_at, paddle_root,
    parser_runtime_reusable_for_sidecar_refresh, pipeline_home, prepare_default_gpu_locked,
    recognition_update_available_at, record_gpu_setup, remove_children_matching, remove_legacy_at,
    remove_owned_path, reset_install_progress, uninstall_gpu_recognition, InstallSpacePlan,
    RecognitionBackend, GPU_PARTIAL_NAME, GPU_RECOGNITION_ID, GPU_RUNTIME_DIR, GPU_STAGING_PREFIX,
    INSTALL_CANCEL, LEGACY, PADDLE_RUNTIME_UPDATE_HEADROOM_MB,
};
use std::sync::atomic::Ordering;

/// Install a registered native engine. Unknown and retired engine IDs are
/// rejected before any download or subprocess can begin.
pub async fn install_engine(app: &crate::emit::EventBus, engine_id: &str) -> Result<(), String> {
    if engine_id != "paddleocr-vl-parser" && engine_id != GPU_RECOGNITION_ID {
        return Err(format!("Unknown engine '{engine_id}'"));
    }
    let spec = engine(engine_id)?;
    let _guard = acquire_install_guard()?;
    reset_install_progress(engine_id);
    INSTALL_CANCEL.store(false, Ordering::Release);
    let removed = cleanup_managed_engine_storage_locked()?;
    if removed > 0 {
        log(
            app,
            format!("Removed {removed} obsolete managed-engine item(s)"),
        );
    }

    // A sidecar-only parser update reuses the already verified private
    // runtime and does not need the full installation's disk headroom.
    let lightweight_parser_refresh = match paddle_parser_root() {
        Ok(root) if engine_id == "paddleocr-vl-parser" => {
            off_async_worker(move || parser_runtime_reusable_for_sidecar_refresh(&root)).await?
        }
        _ => false,
    };

    // Check only the components this action must add. Existing targets already
    // consume their disk space; rollback-safe replacement needs one new copy
    // plus bounded archive/cache headroom, not the whole shared stack again.
    let home = pipeline_home()?;
    std::fs::create_dir_all(&home).map_err(|e| format!("Failed to create ~/.pipeline: {e}"))?;
    if engine_id == GPU_RECOGNITION_ID {
        if gpu_recognition_sound().await? {
            log(app, format!("{} passed its check", spec.label));
            emit_phase(app, engine_id, "gpu", "done");
            record_gpu_setup(&Ok(true))?;
            return Ok(());
        }
        let result = install_gpu_recognition(app, spec).await;
        record_gpu_setup(&result)?;
        return match result {
            Ok(true) => Ok(()),
            Ok(false) => Err("No supported graphics card was found. Update your graphics driver and retry, or use the processor.".into()),
            Err(error) => Err(error),
        };
    }
    // Never refuse a working install that only needs its sidecar refreshed.
    if !lightweight_parser_refresh {
        if let Err(error) = ensure_native_path(&home) {
            emit_phase(app, engine_id, "runtime", "failed");
            return Err(error);
        }
    }
    let base_installed = match new_install_recognition_backend() {
        RecognitionBackend::ManagedLlama => match paddle_root() {
            Ok(root) => off_async_worker(move || paddle_paths_at(&root).is_some()).await?,
            Err(_) => false,
        },
        // Built-in weights live in the parser install, so anything beyond a
        // sidecar refresh needs room for them.
        RecognitionBackend::BuiltIn => lightweight_parser_refresh,
    };
    let parser_target_present = paddle_parser_version_root()
        .ok()
        .is_some_and(|target| target.exists());
    let runtime_update = lightweight_parser_refresh
        && base_installed
        && recognition_update_available_at(&home.join("native"));
    let (space_plan, required_mb) = if runtime_update {
        (
            InstallSpacePlan::RecognitionRuntimeUpdate,
            PADDLE_RUNTIME_UPDATE_HEADROOM_MB,
        )
    } else {
        install_space_requirement(
            engine_id,
            base_installed,
            parser_target_present,
            lightweight_parser_refresh,
        )?
    };
    if let Ok(free) = crate::disk_space::available_space(&home) {
        if let Err(error) = check_install_space(free, space_plan, required_mb) {
            emit_phase(app, engine_id, "runtime", "failed");
            return Err(format!("{} ({})", error, spec.label));
        }
    }

    let result = install_paddle_full_parser(app, spec).await;
    if result.is_ok() {
        // The complete new stack has verified. A failed or cancelled install
        // leaves the existing release and its recognition files in place.
        let native = home.join("native");
        if let Err(error) = off_async_worker(move || remove_legacy_at(&native)).await? {
            log(app, format!("Could not remove the old parser: {error}"));
        }
        prepare_default_gpu_locked(app, engine_id).await;
        match cleanup_managed_engine_storage_locked() {
            Ok(removed) if removed > 0 => log(
                app,
                format!("Removed {removed} temporary managed-engine item(s)"),
            ),
            Ok(_) => {}
            Err(error) => log(
                app,
                format!("Warning: managed-engine cleanup will retry at next startup: {error}"),
            ),
        }
    }
    result
}

/// Uninstall a registered native engine. Retired engine IDs are intentionally
/// rejected; Pipeline never executes their package managers or entry points.
pub async fn uninstall_engine(app: &crate::emit::EventBus, engine_id: &str) -> Result<(), String> {
    if engine_id != "paddleocr-vl-parser" && engine_id != GPU_RECOGNITION_ID {
        return Err(format!("Unknown engine '{engine_id}'"));
    }
    let spec = engine(engine_id)?;
    let _guard = acquire_install_guard()?;
    INSTALL_CANCEL.store(false, Ordering::Release);
    cleanup_managed_engine_storage_locked()?;
    // Cleanup keeps finished and partial downloads for another attempt.
    // Nobody wants them now.
    remove_children_matching(&pipeline_home()?.join("native"), |name| {
        name.starts_with(GPU_STAGING_PREFIX) || name == GPU_PARTIAL_NAME
    })?;

    if engine_id == GPU_RECOGNITION_ID {
        // Explicit removal must not be undone by default setup on next launch.
        dismiss_gpu_setup()?;
        return uninstall_gpu_recognition(app).await;
    }
    let roots = [
        paddle_parser_root()?,
        paddle_root()?,
        pipeline_home()?
            .join("native")
            .join(LEGACY.recognition_root),
        gpu_recognition_root_at(&pipeline_home()?.join("native")),
        pipeline_home()?.join("native").join(GPU_RUNTIME_DIR),
    ];
    tokio::task::spawn_blocking(move || {
        for root in roots {
            remove_owned_path(&root)?;
        }
        Ok::<(), String>(())
    })
    .await
    .map_err(|error| format!("Managed engine cleanup task failed: {error}"))??;
    log(app, format!("{} uninstalled", spec.label));
    Ok(())
}
