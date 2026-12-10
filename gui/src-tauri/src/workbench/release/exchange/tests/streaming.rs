//! Inspecting and previewing a package write nothing to disk; an import keeps
//! a blob only once every check passes.
use super::*;

/// Every file in the store's blob folder, by name.
fn blob_names(store: &Store) -> BTreeSet<String> {
    fs::read_dir(store.root_path().join("blobs"))
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn a_refused_package_leaves_no_blob_behind_and_a_good_one_leaves_only_its_blobs() {
    let (temp, store, ws, root) = fixture();
    populate(&store, &ws, &root);
    let path = temp.path().join("origin.pwex");
    export_to(&store, &ws, &path, selection());
    let other = temp.path().join("other-store");
    let recipient = Store::open_at(&other).unwrap();
    let before = blob_names(&recipient);

    let inspection = inspect_exchange(&recipient, &path.to_string_lossy()).unwrap();
    assert!(inspection.blob_count > 0);
    let target = ExchangeTarget::NewWorkspace {
        name: "Coauthor copy".into(),
        root: import_folder(&path),
    };
    preview_import(&recipient, &path.to_string_lossy(), &target).unwrap();
    assert_eq!(blob_names(&recipient), before);

    let tampered = rewritten(
        &path,
        &temp.path().join("tampered.pwex"),
        |name, mut bytes| {
            if name.starts_with("blobs/") {
                bytes.push(b'!');
            }
            (name, bytes)
        },
    );
    let error = import_exchange(
        &recipient,
        ImportExchangeRequest {
            path: tampered.to_string_lossy().into_owned(),
            target: target.clone(),
            operation_id: "tampered".into(),
        },
    )
    .unwrap_err();
    assert!(error.message.contains("hash"), "{}", error.message);
    assert_eq!(blob_names(&recipient), before);

    let report = import_new(&recipient, &path, "import");
    let added: Vec<String> = blob_names(&recipient)
        .difference(&before)
        .cloned()
        .collect();
    assert_eq!(added.len(), report.blobs);
    assert!(
        added.iter().all(|name| !name.starts_with(".tmp")),
        "{added:?}"
    );
}

/// Whether this process still has `path` open.
#[cfg(unix)]
#[allow(clippy::unnecessary_cast)] // The fields' widths differ by platform.
fn held_open(path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    let file = fs::metadata(path).unwrap();
    // `/dev/fd` lists this process's descriptors on macOS and Linux.
    fs::read_dir("/dev/fd")
        .unwrap()
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().to_str()?.parse::<libc::c_int>().ok())
        .any(|descriptor| {
            let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
            // SAFETY: the buffer is valid for this call; a descriptor closed
            // meanwhile only makes it fail.
            if unsafe { libc::fstat(descriptor, stat.as_mut_ptr()) } != 0 {
                return false;
            }
            // SAFETY: fstat succeeded, so the buffer is initialized.
            let stat = unsafe { stat.assume_init() };
            stat.st_dev as u64 == file.dev() && stat.st_ino as u64 == file.ino()
        })
}

/// Whether any handle still has `path` open: an open that shares nothing is
/// refused until every other handle closes. A scanner can hold a new file for
/// a moment, so only a lasting refusal counts.
#[cfg(windows)]
fn held_open(path: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt as _;
    use std::time::{Duration, Instant};
    const ERROR_SHARING_VIOLATION: i32 = 32;
    let started = Instant::now();
    loop {
        match fs::OpenOptions::new().read(true).share_mode(0).open(path) {
            Ok(_) => return false,
            Err(error) if error.raw_os_error() != Some(ERROR_SHARING_VIOLATION) => {
                panic!("{}: {error}", path.display())
            }
            Err(_) if started.elapsed() >= Duration::from_secs(2) => return true,
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

#[cfg(any(unix, windows))]
#[test]
fn a_staged_blob_is_closed_once_written_and_deleted_unless_kept() {
    let (temp, store, ws, root) = fixture();
    populate(&store, &ws, &root);
    let path = temp.path().join("origin.pwex");
    export_to(&store, &ws, &path, selection());
    let staging = temp.path().join("staging");
    fs::create_dir(&staging).unwrap();

    // A package can hold thousands of blobs, so none may stay open while the
    // rest are read: one open file each runs past the open-file limit.
    let x = package::extract_blobs_into(&path.to_string_lossy(), &staging).unwrap();
    let staged: Vec<PathBuf> = x
        .staged
        .values()
        .map(|file| AsRef::<Path>::as_ref(file).to_path_buf())
        .collect();
    assert!(!staged.is_empty());
    for file in &staged {
        assert!(file.exists(), "{}", file.display());
        assert!(!held_open(file), "{} is still open", file.display());
    }
    // An import that stops before keeping them leaves none behind.
    drop(x);
    assert_eq!(fs::read_dir(&staging).unwrap().count(), 0);

    // Imported again, every blob is stored already and its copy is dropped.
    let recipient = Store::open_at(&temp.path().join("other-store")).unwrap();
    let imported = import_new(&recipient, &path, "import-1").workspace_id;
    let stored = blob_names(&recipient);
    assert!(!stored.is_empty());
    import_into(&recipient, &path, &imported, "import-2");
    assert_eq!(blob_names(&recipient), stored);
    assert!(
        stored.iter().all(|name| !name.starts_with(".tmp")),
        "{stored:?}"
    );
}
