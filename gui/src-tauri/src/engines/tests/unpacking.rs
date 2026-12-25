//! Archives, the managed environment, and what an installer prints.
use super::*;

#[test]
fn archive_paths_reject_traversal_and_absolute_paths() {
    assert!(safe_archive_path(Path::new("build/bin/llama-server")));
    assert!(!safe_archive_path(Path::new("../llama-server")));
    assert!(!safe_archive_path(Path::new("/tmp/llama-server")));
    assert!(archive_link_stays_within_root(
        Path::new("python/share/terminfo/x/xterm"),
        Path::new("../78/xterm")
    ));
    assert!(!archive_link_stays_within_root(
        Path::new("python/link"),
        Path::new("../../outside")
    ));
}

#[test]
fn llama_archive_entry_limit_rejects_inode_exhaustion() {
    assert!(ensure_llama_archive_entry_count(MAX_LLAMA_ARCHIVE_ENTRIES).is_ok());
    assert!(ensure_llama_archive_entry_count(MAX_LLAMA_ARCHIVE_ENTRIES + 1).is_err());
}

#[test]
fn managed_environment_drops_ambient_python_and_package_manager_overrides() {
    let mut command = std::process::Command::new("managed-program");
    command
        .env("PYTHONPATH", "/tmp/injected")
        .env("PYTHONHOME", "/tmp/injected-python")
        .env("PIP_INDEX_URL", "https://attacker.invalid/simple")
        .env("UV_INDEX", "https://attacker.invalid/simple");
    apply_managed_environment(
        &mut command,
        &[("UV_NO_CONFIG".to_string(), "1".to_string())],
    );
    let environment = command
        .get_envs()
        .map(|(key, value)| {
            (
                key.to_string_lossy().to_string(),
                value.map(|item| item.to_string_lossy().to_string()),
            )
        })
        .collect::<std::collections::HashMap<_, _>>();
    for forbidden in ["PYTHONPATH", "PYTHONHOME", "PIP_INDEX_URL", "UV_INDEX"] {
        assert!(!environment.contains_key(forbidden));
    }
    assert_eq!(
        environment.get("UV_NO_CONFIG").and_then(Option::as_deref),
        Some("1")
    );
    assert!(environment.get("PATH").and_then(Option::as_deref).is_some());
}

#[test]
fn paddle_parser_environment_has_an_app_owned_home_on_every_platform() {
    let cache = Path::new("managed-parser-cache");
    let environment = paddle_full_parser_env_at(cache)
        .into_iter()
        .collect::<std::collections::HashMap<_, _>>();
    let expected = cache.to_string_lossy();
    assert_eq!(
        environment.get("HOME").map(String::as_str),
        Some(expected.as_ref())
    );
    assert_eq!(
        environment.get("USERPROFILE").map(String::as_str),
        Some(expected.as_ref())
    );
    assert_eq!(
        environment.get("PADDLE_PDX_CACHE_HOME").map(String::as_str),
        Some(expected.as_ref())
    );
}

#[test]
fn installer_output_drain_bounds_lines_and_total_log_bytes() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        use tokio::io::AsyncWriteExt as _;

        let (mut writer, reader) = tokio::io::duplex(32 * 1024);
        let writer_task = tokio::spawn(async move {
            let chunk = vec![b'x'; 32 * 1024];
            for _ in 0..160 {
                writer.write_all(&chunk).await.unwrap();
            }
            writer.write_all(b"\n").await.unwrap();
        });
        let emitted = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let captured = emitted.clone();
        let stats = drain_install_output(reader, move |line| {
            captured.lock().unwrap().push(line);
        })
        .await
        .unwrap();
        writer_task.await.unwrap();
        assert_eq!(stats.bytes_read, 160 * 32 * 1024 + 1);
        assert!(stats.bytes_emitted <= INSTALL_LOG_BYTES_PER_STREAM);
        assert!(stats.truncated);
        let lines = emitted.lock().unwrap();
        assert!(lines.iter().all(|line| {
            line.len() <= INSTALL_LOG_LINE_BYTES
                || line == "[installer output truncated; remaining bytes were drained]"
        }));
    });
}

#[test]
fn installer_output_join_has_a_post_exit_deadline() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let mut stdout = tokio::spawn(async {
            std::future::pending::<Result<InstallDrainStats, String>>().await
        });
        let mut stderr = tokio::spawn(async { Ok(InstallDrainStats::default()) });
        let started = std::time::Instant::now();
        let error = finish_install_drains(
            0,
            &mut stdout,
            &mut stderr,
            std::time::Duration::from_millis(20),
            std::time::Duration::from_millis(20),
        )
        .await
        .unwrap_err();
        assert!(error.contains("did not close"));
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
        assert!(stdout.await.unwrap_err().is_cancelled());
    });
}

#[cfg(unix)]
#[test]
fn llama_unpack_preserves_safe_runtime_symlinks() {
    use std::io::Cursor;

    let temp = tempfile::tempdir().unwrap();
    let archive_path = temp.path().join("runtime.tar.gz");
    let archive_file = std::fs::File::create(&archive_path).unwrap();
    let encoder = flate2::write::GzEncoder::new(archive_file, flate2::Compression::default());
    let mut builder = tar::Builder::new(encoder);
    for (name, bytes, mode) in [
        ("bundle/llama-server", b"server".as_slice(), 0o755),
        ("bundle/libfoo.1.dylib", b"library".as_slice(), 0o644),
    ] {
        let mut header = tar::Header::new_gnu();
        header.set_size(bytes.len() as u64);
        header.set_mode(mode);
        header.set_entry_type(tar::EntryType::Regular);
        header.set_cksum();
        builder
            .append_data(&mut header, name, Cursor::new(bytes))
            .unwrap();
    }
    let mut link = tar::Header::new_gnu();
    link.set_size(0);
    link.set_mode(0o777);
    link.set_entry_type(tar::EntryType::Symlink);
    link.set_link_name("libfoo.1.dylib").unwrap();
    link.set_cksum();
    builder
        .append_data(
            &mut link,
            "bundle/libfoo.dylib",
            Cursor::new(Vec::<u8>::new()),
        )
        .unwrap();
    builder.into_inner().unwrap().finish().unwrap();

    let destination = temp.path().join("unpacked");
    unpack_llama_archive(&archive_path, &destination, false).unwrap();
    assert_eq!(
        std::fs::read(destination.join("bundle/libfoo.dylib")).unwrap(),
        b"library"
    );
    assert!(
        std::fs::symlink_metadata(destination.join("bundle/libfoo.dylib"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
}

#[test]
fn dir_size_sums_files() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.bin"), vec![0u8; 1000]).unwrap();
    std::fs::create_dir(dir.path().join("sub")).unwrap();
    std::fs::write(dir.path().join("sub/b.bin"), vec![0u8; 500]).unwrap();
    assert_eq!(dir_size(dir.path()), 1500);
    assert_eq!(dir_size(&dir.path().join("missing")), 0);
}

#[cfg(unix)]
#[test]
fn dir_size_does_not_follow_symlinks() {
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("inside"), vec![0u8; 10]).unwrap();
    std::fs::write(outside.path().join("outside"), vec![0u8; 1_000]).unwrap();
    std::os::unix::fs::symlink(outside.path(), root.path().join("escape")).unwrap();
    std::os::unix::fs::symlink(root.path(), root.path().join("cycle")).unwrap();
    assert_eq!(dir_size(root.path()), 10);
}
