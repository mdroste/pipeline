//! Installs the Full Parser step by step and puts it in place only when all of it
//! works.
use super::{
    download_verified, emit_phase, engine, ensure_uv, exe, fail_running_phases, find_file_named,
    full_parser_support, install_layout_model, install_native_recognition_model, llama_artifact,
    llama_download_url, log, native_path, new_install_recognition_backend, off_async_worker,
    paddle_engine_paths, paddle_full_parser_env_at, paddle_full_parser_paths_at, paddle_model_url,
    paddle_parser_root, paddle_parser_version_root, paddle_paths_at, paddle_root, pipeline_home,
    probe_exit_error, probe_start_error, python_artifact, python_download_urls,
    recognition_build_outdated, refresh_paddle_parser_sidecar_locked, rename_when_free,
    run_install_step, sha256_regular_file, unpack_llama_archive, unpack_python_archive, uv_env,
    venv_python, write_install_integrity, EngineSpec, RecognitionBackend, SidecarRefresh, CURRENT,
    INSTALL_CANCEL, INSTALL_INTEGRITY_SCHEMA, LLAMA_CPP_VERSION, MAX_LLAMA_ARCHIVE_BYTES,
    MAX_PADDLE_MODEL_BYTES, MAX_PYTHON_ARCHIVE_BYTES, NATIVE_MODEL_REVISION,
    PADDLE_LAYOUT_MODEL_SHA256, PADDLE_MMPROJ_FILE, PADDLE_MMPROJ_SHA256, PADDLE_MODEL_FILE,
    PADDLE_MODEL_REVISION, PADDLE_MODEL_SHA256, PADDLE_PARSER_RELEASE, PADDLE_PARSER_RUNTIME_LOCK,
    PADDLE_PARSER_SCRIPT, PADDLE_PARSER_VERSION, PADDLE_RUNTIME_VERSION, PYTHON_BUILD_RELEASE,
    PYTHON_VERSION, UV_VERSION,
};
use std::path::Path;
use std::sync::atomic::Ordering;

/// Put an installed model that still matches its pin into the staging folder,
/// as a hard link where the file system allows and a copy otherwise. A repair
/// or a llama.cpp upgrade then never downloads unchanged multi-GB weights
/// again. The staged install is verified against the pins before it is used.
pub(super) fn reuse_installed_model(installed: &Path, staged: &Path, sha256: &str) -> bool {
    if !sha256_regular_file(installed, MAX_PADDLE_MODEL_BYTES).is_ok_and(|digest| digest == sha256)
    {
        return false;
    }
    if std::fs::hard_link(installed, staged).is_ok() {
        return true;
    }
    if std::fs::copy(installed, staged).is_ok() {
        return true;
    }
    let _ = std::fs::remove_file(staged);
    false
}

pub(super) async fn install_paddle_engine(
    app: &crate::emit::EventBus,
    spec: &EngineSpec,
) -> Result<(), String> {
    let artifact = llama_artifact()?;
    let native_dir = pipeline_home()?.join("native");
    std::fs::create_dir_all(&native_dir)
        .map_err(|error| format!("Failed to create native engine directory: {error}"))?;
    let staging = tempfile::Builder::new()
        .prefix(".paddleocr-vl-staging-")
        .tempdir_in(&native_dir)
        .map_err(|error| format!("Failed to create PaddleOCR-VL staging directory: {error}"))?;

    emit_phase(app, spec.id, "runtime", "running");
    let runtime_archive = staging.path().join(if artifact.filename.ends_with(".zip") {
        "llama-runtime.zip"
    } else {
        "llama-runtime.tar.gz"
    });
    if let Err(error) = download_verified(
        app,
        &[llama_download_url(artifact)],
        &runtime_archive,
        artifact.sha256,
        MAX_LLAMA_ARCHIVE_BYTES,
        "llama.cpp runtime",
    )
    .await
    {
        emit_phase(app, spec.id, "runtime", "failed");
        return Err(error);
    }
    let runtime_dir = staging.path().join("runtime");
    let archive_for_task = runtime_archive.clone();
    let runtime_for_task = runtime_dir.clone();
    let is_zip = artifact.filename.ends_with(".zip");
    let unpacked = tokio::task::spawn_blocking(move || {
        unpack_llama_archive(&archive_for_task, &runtime_for_task, is_zip)
    })
    .await
    .map_err(|error| format!("Runtime extraction task failed: {error}"))?;
    if let Err(error) = unpacked {
        emit_phase(app, spec.id, "runtime", "failed");
        return Err(error);
    }
    let _ = std::fs::remove_file(&runtime_archive);
    let staged_server = find_file_named(&runtime_dir, &exe("llama-server"))
        .ok_or("llama-server disappeared after extraction")?;
    let mut probe = std::process::Command::new(&staged_server);
    probe.arg("--version");
    let output = match crate::process::run_bounded(
        &mut probe,
        std::time::Duration::from_secs(15),
        256 * 1024,
    ) {
        Ok(output) => output,
        Err(error) => {
            emit_phase(app, spec.id, "runtime", "failed");
            return Err(probe_start_error("llama-server", &error));
        }
    };
    if !output.status.success() || output.stdout_truncated || output.stderr_truncated {
        emit_phase(app, spec.id, "runtime", "failed");
        return Err(probe_exit_error(
            "The downloaded llama-server",
            output.status.code(),
        ));
    }
    emit_phase(app, spec.id, "runtime", "done");

    // This engine deliberately has no Python/package-manager layer.
    emit_phase(app, spec.id, "packages", "running");
    log(app, "Native engine: no Python packages required");
    emit_phase(app, spec.id, "packages", "done");

    emit_phase(app, spec.id, "models", "running");
    let model_dir = staging.path().join("models");
    std::fs::create_dir_all(&model_dir)
        .map_err(|error| format!("Failed to create model directory: {error}"))?;
    let installed_models = paddle_root()?.join("models");
    for (filename, sha256, label) in [
        (
            PADDLE_MODEL_FILE,
            PADDLE_MODEL_SHA256,
            "PaddleOCR-VL Q8 model",
        ),
        (
            PADDLE_MMPROJ_FILE,
            PADDLE_MMPROJ_SHA256,
            "PaddleOCR-VL vision projector",
        ),
    ] {
        let installed = installed_models.join(filename);
        let staged = model_dir.join(filename);
        let reused = {
            let staged = staged.clone();
            off_async_worker(move || reuse_installed_model(&installed, &staged, sha256)).await?
        };
        if reused {
            log(app, format!("Using the {label} already installed"));
            continue;
        }
        if let Err(error) = download_verified(
            app,
            &[paddle_model_url(filename)],
            &staged,
            sha256,
            MAX_PADDLE_MODEL_BYTES,
            label,
        )
        .await
        {
            emit_phase(app, spec.id, "models", "failed");
            return Err(error);
        }
    }
    emit_phase(app, spec.id, "models", "done");

    let stage_root = staging.path().to_path_buf();
    let integrity_sha256 =
        off_async_worker(move || write_install_integrity(&stage_root, &["runtime", "models"]))
            .await??;

    let manifest = serde_json::json!({
        "engine": "paddleocr-vl",
        "model_version": "1.8",
        "quantization": "Q8",
        "model_revision": PADDLE_MODEL_REVISION,
        "llama_cpp_version": LLAMA_CPP_VERSION,
        "runtime_archive": artifact.filename,
        "runtime_sha256": artifact.sha256,
        "model_sha256": PADDLE_MODEL_SHA256,
        "mmproj_sha256": PADDLE_MMPROJ_SHA256,
        "integrity_schema": INSTALL_INTEGRITY_SCHEMA,
        "integrity_sha256": integrity_sha256,
    });
    std::fs::write(
        staging.path().join("install.json"),
        serde_json::to_vec_pretty(&manifest)
            .map_err(|error| format!("Failed to serialize install manifest: {error}"))?,
    )
    .map_err(|error| format!("Failed to write install manifest: {error}"))?;
    let stage_root = staging.path().to_path_buf();
    if off_async_worker(move || paddle_paths_at(&stage_root).is_none()).await? {
        return Err("The staged PaddleOCR-VL installation is incomplete".to_string());
    }
    if INSTALL_CANCEL.load(Ordering::Acquire) {
        return Err("Install cancelled".to_string());
    }

    // Swap only after every checksum and executable check succeeds. If a prior
    // install exists, retain it as a same-filesystem backup until the rename.
    let target = paddle_root()?;
    let backup = native_dir.join(format!(".{}-backup", CURRENT.recognition_root));
    if backup.exists() {
        std::fs::remove_dir_all(&backup)
            .map_err(|error| format!("Failed to clean an old engine backup: {error}"))?;
    }
    if target.exists() {
        rename_when_free(&target, &backup)
            .await
            .map_err(|error| format!("Failed to stage the previous engine version: {error}"))?;
    }
    let staged_path = staging.keep();
    if let Err(error) = rename_when_free(&staged_path, &target).await {
        if backup.exists() {
            let _ = rename_when_free(&backup, &target).await;
        }
        return Err(format!("Failed to activate PaddleOCR-VL: {error}"));
    }
    if backup.exists() {
        let _ = std::fs::remove_dir_all(&backup);
    }
    let installed = off_async_worker(paddle_engine_paths).await??;
    log(
        app,
        format!("{} installed at {}", spec.label, installed.server.display()),
    );
    Ok(())
}

pub(super) async fn install_paddle_full_parser(
    app: &crate::emit::EventBus,
    spec: &EngineSpec,
) -> Result<(), String> {
    full_parser_support()?;
    let python_artifact = python_artifact()?;
    let backend = new_install_recognition_backend();

    // With managed llama.cpp the parser is an add-on to the native Q8 stack.
    // Installing it is one user action even on a fresh machine. A build from an
    // earlier release is replaced here too; its verified models are reused, and
    // it stays in place if the new one can't be installed.
    let base_root = paddle_root()?;
    if backend == RecognitionBackend::ManagedLlama
        && off_async_worker(move || {
            recognition_build_outdated(&base_root) || paddle_engine_paths().is_err()
        })
        .await?
    {
        let base = engine("paddleocr-vl")?;
        log(
            app,
            "Installing the managed PaddleOCR-VL model and llama.cpp dependency first",
        );
        emit_phase(app, spec.id, "recognition", "running");
        if let Err(error) = install_paddle_engine(app, base).await {
            emit_phase(app, spec.id, "recognition", "failed");
            return Err(error);
        }
    }
    emit_phase(app, spec.id, "recognition", "done");

    let parser_root = paddle_parser_root()?;
    let refresh_root = parser_root.clone();
    match off_async_worker(move || refresh_paddle_parser_sidecar_locked(&refresh_root)).await? {
        Ok(SidecarRefresh::Refreshed | SidecarRefresh::AlreadyCurrent) => {
            let check_root = parser_root.clone();
            match off_async_worker(move || paddle_full_parser_paths_at(&check_root)).await? {
                Some(installed) => {
                    for phase in ["runtime", "packages", "models"] {
                        emit_phase(app, spec.id, phase, "done");
                    }
                    log(
                        app,
                        format!(
                            "{} sidecar updated without reinstalling its managed runtime ({})",
                            spec.label,
                            installed.script.display()
                        ),
                    );
                    return Ok(());
                }
                // An older Windows runtime whose llama.cpp component is gone
                // is rebuilt with built-in recognition.
                None if backend == RecognitionBackend::BuiltIn => {}
                None => {
                    return Err(
                        "The refreshed parser sidecar failed its integrity check".to_string()
                    )
                }
            }
        }
        Ok(SidecarRefresh::NotReusable) => {}
        Err(error) => log(
            app,
            format!("Parser sidecar refresh was unavailable; rebuilding the runtime ({error})"),
        ),
    }

    emit_phase(app, spec.id, "runtime", "running");
    let uv = match ensure_uv(app).await {
        Ok(uv) => uv,
        Err(error) => {
            emit_phase(app, spec.id, "runtime", "failed");
            return Err(error);
        }
    };
    emit_phase(app, spec.id, "runtime", "done");

    let versions = parser_root.join("versions");
    let target = paddle_parser_version_root()?;
    let backup = versions.join(format!(".{PADDLE_PARSER_RELEASE}-backup"));
    std::fs::create_dir_all(&versions)
        .map_err(|error| format!("Failed to create parser versions directory: {error}"))?;
    if backup.exists() {
        std::fs::remove_dir_all(&backup)
            .map_err(|error| format!("Failed to remove an old parser backup: {error}"))?;
    }
    if target.exists() {
        rename_when_free(&target, &backup)
            .await
            .map_err(|error| format!("Failed to stage the previous parser version: {error}"))?;
    }
    std::fs::create_dir_all(&target)
        .map_err(|error| format!("Failed to create parser version directory: {error}"))?;

    let provision_result: Result<(), String> = async {
        emit_phase(app, spec.id, "packages", "running");
        let mut environment = uv_env()?;
        let model_cache = target.join("cache");
        std::fs::create_dir_all(&model_cache)
            .map_err(|error| format!("Failed to create parser cache: {error}"))?;
        environment.extend(paddle_full_parser_env_at(&model_cache));

        let lock = target.join("pylock.toml");
        std::fs::write(&lock, python_artifact.lock)
            .map_err(|error| format!("Failed to write parser lock: {error}"))?;
        let lock_sha256 = sha256_regular_file(&lock, 4 * 1024 * 1024)?;
        if lock_sha256 != python_artifact.lock_sha256 {
            return Err("Embedded parser lock failed its integrity check".to_string());
        }
        let runtime_lock = target.join("runtime-lock.json");
        std::fs::write(&runtime_lock, PADDLE_PARSER_RUNTIME_LOCK)
            .map_err(|error| format!("Failed to write parser runtime lock: {error}"))?;
        let runtime_lock_sha256 = sha256_regular_file(&runtime_lock, 1024 * 1024)?;

        let python_archive = target.join("python.tar.gz");
        download_verified(
            app,
            &python_download_urls(python_artifact),
            &python_archive,
            python_artifact.sha256,
            MAX_PYTHON_ARCHIVE_BYTES,
            "CPython runtime",
        )
        .await?;
        let cpython = target.join("cpython");
        let archive_for_task = python_archive.clone();
        let cpython_for_task = cpython.clone();
        let base_python = tokio::task::spawn_blocking(move || {
            unpack_python_archive(&archive_for_task, &cpython_for_task)
        })
        .await
        .map_err(|error| format!("Python extraction task failed: {error}"))??;
        std::fs::remove_file(&python_archive)
            .map_err(|error| format!("Failed to remove staged Python archive: {error}"))?;

        let venv = target.join("venv");
        let python = venv_python(&venv);
        let venv_args = vec![
            "venv".to_string(),
            venv.to_string_lossy().to_string(),
            "--python".to_string(),
            base_python.to_string_lossy().to_string(),
            "--no-python-downloads".to_string(),
            "--no-managed-python".to_string(),
            "--no-project".to_string(),
        ];
        log(
            app,
            format!("Creating a private verified Python {PYTHON_VERSION} runtime"),
        );
        run_install_step(app, &uv, &venv_args, &environment, "parser runtime install").await?;

        let sync_args = vec![
            "pip".to_string(),
            "sync".to_string(),
            "--python".to_string(),
            python.to_string_lossy().to_string(),
            "--strict".to_string(),
            "--require-hashes".to_string(),
            "--no-build".to_string(),
            "--no-index".to_string(),
            "--no-sources".to_string(),
            "--no-python-downloads".to_string(),
            "--no-managed-python".to_string(),
            lock.to_string_lossy().to_string(),
        ];
        log(
            app,
            format!(
                "Installing the checksum-locked PaddleOCR {PADDLE_PARSER_VERSION} runtime"
            ),
        );
        run_install_step(app, &uv, &sync_args, &environment, "parser package sync").await?;

        let check_args = vec![
            "pip".to_string(),
            "check".to_string(),
            "--python".to_string(),
            python.to_string_lossy().to_string(),
        ];
        run_install_step(app, &uv, &check_args, &environment, "parser dependency check").await?;

        let package_inventory = target.join("packages.txt");
        let inventory_code = r#"from importlib.metadata import distributions
from pathlib import Path
import sys
items = sorted(f"{name}=={dist.version}" for dist in distributions() if (name := dist.metadata.get("Name")))
Path(sys.argv[1]).write_text("\n".join(items) + "\n", encoding="utf-8")"#;
        let inventory_args = vec![
            "-I".to_string(),
            "-B".to_string(),
            "-c".to_string(),
            inventory_code.to_string(),
            package_inventory.to_string_lossy().to_string(),
        ];
        run_install_step(
            app,
            &python,
            &inventory_args,
            &environment,
            "parser package inventory",
        )
        .await?;
        let inventory_metadata = std::fs::metadata(&package_inventory)
            .map_err(|error| format!("Failed to inspect parser package inventory: {error}"))?;
        if inventory_metadata.len() > 2 * 1024 * 1024 {
            return Err("Parser package inventory exceeds its safety limit".to_string());
        }
        let inventory_bytes = std::fs::read(&package_inventory)
            .map_err(|error| format!("Failed to read parser package inventory: {error}"))?;
        let inventory_sha256 = crate::sha256::hex(&inventory_bytes);

        let script = target.join("paddle_parser_sidecar.py");
        std::fs::write(&script, PADDLE_PARSER_SCRIPT)
            .map_err(|error| format!("Failed to write parser sidecar: {error}"))?;
        let probe_args = vec![
            "-I".to_string(),
            "-B".to_string(),
            script.to_string_lossy().to_string(),
            "--probe".to_string(),
        ];
        run_install_step(app, &python, &probe_args, &environment, "parser import check").await?;
        emit_phase(app, spec.id, "packages", "done");

        emit_phase(app, spec.id, "models", "running");
        let layout_model = install_layout_model(app, &target).await?;
        let native_model = match backend {
            RecognitionBackend::BuiltIn => {
                Some(install_native_recognition_model(app, &target).await?)
            }
            RecognitionBackend::ManagedLlama => None,
        };

        // A successful construction proves that the exact local weights can
        // initialize without a first-use download or recognition request.
        let mut warm_args = vec![
            "-I".to_string(),
            "-B".to_string(),
            script.to_string_lossy().to_string(),
            "--warm-layout".to_string(),
            "--layout-model-dir".to_string(),
            native_path(&layout_model).to_string_lossy().to_string(),
            "--server-url".to_string(),
            "http://127.0.0.1:9/v1".to_string(),
        ];
        if let Some(model) = &native_model {
            warm_args.push("--native-model-dir".to_string());
            warm_args.push(native_path(model).to_string_lossy().to_string());
        }
        run_install_step(app, &python, &warm_args, &environment, "layout model validation")
            .await?;
        emit_phase(app, spec.id, "models", "done");

        // Bind every immutable interpreter, package, and model file into one
        // deterministic inventory. Mutable download/model caches are excluded.
        let integrity_root = target.clone();
        let integrity_sha256 = off_async_worker(move || {
            write_install_integrity(
                &integrity_root,
                &[
                    "cpython",
                    "venv",
                    "models",
                    "packages.txt",
                    "pylock.toml",
                    "runtime-lock.json",
                ],
            )
        })
        .await??;

        let manifest = serde_json::json!({
            "engine": "paddleocr-vl-parser",
            "release": PADDLE_PARSER_RELEASE,
            "paddleocr": PADDLE_PARSER_VERSION,
            "paddlepaddle": PADDLE_RUNTIME_VERSION,
            "python": PYTHON_VERSION,
            "python_build_release": PYTHON_BUILD_RELEASE,
            "python_artifact_sha256": python_artifact.sha256,
            "uv": UV_VERSION,
            "lock_sha256": lock_sha256,
            "runtime_lock_sha256": runtime_lock_sha256,
            "sidecar_sha256": crate::sha256::hex(PADDLE_PARSER_SCRIPT.as_bytes()),
            "sidecar_contract": 2,
            "packages_sha256": inventory_sha256,
            "layout_model": "PP-DocLayoutV4",
            "layout_model_artifact_sha256": PADDLE_LAYOUT_MODEL_SHA256,
            "layout_ready": true,
            "offline_model_runtime": true,
            "recognition_backend": backend.manifest_value(),
            "recognition_model_revision": native_model.is_some().then_some(NATIVE_MODEL_REVISION),
            "integrity_schema": INSTALL_INTEGRITY_SCHEMA,
            "integrity_sha256": integrity_sha256,
        });
        std::fs::write(
            target.join("install.json"),
            serde_json::to_vec_pretty(&manifest)
                .map_err(|error| format!("Failed to serialize parser manifest: {error}"))?,
        )
        .map_err(|error| format!("Failed to write parser manifest: {error}"))?;
        let check_root = parser_root.clone();
        off_async_worker(move || paddle_full_parser_paths_at(&check_root))
            .await?
            .ok_or("The managed full-parser installation is incomplete")?;
        Ok(())
    }
    .await;

    if let Err(error) = provision_result {
        let _ = std::fs::remove_dir_all(&target);
        if backup.exists() {
            let _ = rename_when_free(&backup, &target).await;
        }
        fail_running_phases(app, spec.id);
        return Err(error);
    }
    if backup.exists() {
        // A leftover backup is not fatal, but the next startup cleanup will
        // re-verify the new install against it, so surface the failure.
        if let Err(error) = std::fs::remove_dir_all(&backup) {
            log(
                app,
                format!(
                    "WARNING: could not remove the previous parser backup {}: {error}",
                    backup.display()
                ),
            );
        }
    }
    let installed = off_async_worker(move || paddle_full_parser_paths_at(&parser_root))
        .await?
        .ok_or("The managed full-parser installation is incomplete")?;
    log(
        app,
        format!("{} installed at {}", spec.label, installed.script.display()),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_installed_model_that_matches_its_pin_is_reused_instead_of_downloaded() {
        let root = tempfile::tempdir().unwrap();
        let installed = root.path().join("installed.gguf");
        std::fs::write(&installed, b"model weights").unwrap();
        let pin = crate::sha256::hex(b"model weights");

        let staged = root.path().join("staged.gguf");
        assert!(reuse_installed_model(&installed, &staged, &pin));
        assert_eq!(std::fs::read(&staged).unwrap(), b"model weights");

        let other = root.path().join("other.gguf");
        assert!(!reuse_installed_model(&installed, &other, &"0".repeat(64)));
        assert!(!other.exists());
        let missing = root.path().join("missing.gguf");
        assert!(!reuse_installed_model(&missing, &other, &pin));
        assert!(!other.exists());
    }
}
