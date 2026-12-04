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
