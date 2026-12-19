//! What changes between planning an import and taking the write lock: a local
//! edit to a conflicting copy stops the import, and a failed import leaves no
//! new blob behind while keeping the ones that were already stored.
use super::super::import_apply::BEFORE_WRITE;
use super::*;

fn before_write(hook: impl FnOnce() + 'static) {
    BEFORE_WRITE.with(|slot| *slot.borrow_mut() = Some(Box::new(hook)));
}

fn stored_files(root: &Path) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut pending = vec![root.join("blobs")];
    while let Some(folder) = pending.pop() {
        for entry in fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else {
                found.insert(path.strip_prefix(root).unwrap().display().to_string());
            }
        }
    }
    found
}

#[test]
fn a_local_edit_after_planning_stops_the_import_instead_of_an_outdated_question() {
    let (temp, store, ws, root) = fixture();
    let path = decided_package(&temp, &store, &ws, &root);
    let (imported, note) = conflicting_note(&store, &path);
    let (folder, edited_ws, edited_note) = (
        store.root_path().to_path_buf(),
        imported.clone(),
        note.clone(),
    );
    before_write(move || {
        let store = Store::open_at(&folder).unwrap();
        let current = research::list_notes(&store, &edited_ws, true)
            .unwrap()
            .into_iter()
            .find(|n| n.id == edited_note)
            .unwrap();
        research::update_note(
            &store,
            research::UpdateNoteRequest {
                note_id: edited_note,
                expected_revision: current.revision,
                body: Some("Use basis points".into()),
                state: None,
                pinned: None,
                operation_id: "edit-during-import".into(),
            },
        )
        .unwrap();
    });
    let error = import_exchange(
        &store,
        ImportExchangeRequest {
            path: path.to_string_lossy().into_owned(),
            target: ExchangeTarget::ExistingWorkspace {
                workspace_id: imported.clone(),
            },
            operation_id: "import-2".into(),
        },
    )
    .unwrap_err();
    assert_eq!(error.code, "storage_conflict", "{error:?}");
    assert!(
        error.message.contains("Preview the import again"),
        "{error:?}"
    );
    assert!(list_conflicts(&store, &imported).unwrap().is_empty());
    // Planned again, the question holds the current local copy.
    assert_eq!(
        import_into(&store, &path, &imported, "import-3").conflicts,
        1
    );
    let question = list_conflicts(&store, &imported).unwrap().remove(0);
    assert!(question.local.to_string().contains("Use basis points"));
    resolve_conflict(&store, &imported, &question.id, true).unwrap();
}

/// Imports `path` as a new project in `folder`, while another window claims
/// `claimed` first when it is given.
fn import_new_into(
    recipient: &Store,
    path: &Path,
    folder: &Path,
    claimed: Option<&Path>,
) -> WorkbenchResult<ImportReport> {
    let folder = folder.to_string_lossy().into_owned();
    fs::create_dir_all(&folder).unwrap();
    if let Some(store) = claimed {
        let (store, root) = (store.to_path_buf(), folder.clone());
        before_write(move || {
            Store::open_at(&store)
                .unwrap()
                .create_workspace(CreateWorkspaceRequest {
                    name: "Claimed".into(),
                    root: Some(root),
                    operation_id: random_id("claim").unwrap(),
                })
                .unwrap();
        });
    }
    import_exchange(
        recipient,
        ImportExchangeRequest {
            path: path.to_string_lossy().into_owned(),
            target: ExchangeTarget::NewWorkspace {
                name: "Coauthor copy".into(),
                root: Some(folder),
            },
            operation_id: format!("import-{}", random_id("op").unwrap()),
        },
    )
}

fn retained_files_exist(store: &Store) -> usize {
    let references: Vec<String> = store
        .connection()
        .unwrap()
        .prepare("SELECT storage_reference FROM retained_blobs")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    for reference in &references {
        assert!(Path::new(reference).is_file(), "{reference}");
    }
    references.len()
}

#[test]
fn a_failed_import_removes_the_blobs_it_stored_and_keeps_existing_ones() {
    let (temp, store, ws, root) = fixture();
    let path = decided_package(&temp, &store, &ws, &root);
    let other = temp.path().join("other-store");
    let recipient = Store::open_at(&other).unwrap();
    fs::create_dir_all(other.join("blobs")).unwrap();
    let empty = stored_files(&other);
    // Another window claims the new project's folder while the import runs.
    let error =
        import_new_into(&recipient, &path, &temp.path().join("first"), Some(&other)).unwrap_err();
    assert!(error.message.contains("already belongs"), "{error:?}");
    assert_eq!(stored_files(&other), empty);

    // The same package then imports into another folder with all its blobs.
    import_new_into(&recipient, &path, &temp.path().join("second"), None).unwrap();
    let stored = stored_files(&other);
    assert!(stored.len() > empty.len(), "{stored:?}");
    let retained = retained_files_exist(&recipient);
    assert!(retained > 0);

    // A later failed import of it leaves the blobs already stored in place.
    let error =
        import_new_into(&recipient, &path, &temp.path().join("third"), Some(&other)).unwrap_err();
    assert!(error.message.contains("already belongs"), "{error:?}");
    assert_eq!(stored_files(&other), stored);
    assert_eq!(retained_files_exist(&recipient), retained);
}
