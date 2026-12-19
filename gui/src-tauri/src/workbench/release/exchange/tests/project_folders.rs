use super::*;

#[test]
fn new_project_import_requires_a_folder_in_preview_and_apply() {
    let (temp, store, ws, root) = fixture();
    populate(&store, &ws, &root);
    let path = temp.path().join("origin.pwex");
    export_to(&store, &ws, &path, selection());
    let no_folder = ExchangeTarget::NewWorkspace {
        name: "Copy".into(),
        root: None,
    };
    assert_eq!(
        preview_import(&store, &path.to_string_lossy(), &no_folder)
            .unwrap_err()
            .code,
        "invalid_input"
    );
    assert_eq!(
        import_exchange(
            &store,
            ImportExchangeRequest {
                path: path.to_string_lossy().into_owned(),
                target: no_folder,
                operation_id: "import-no-folder".into(),
            }
        )
        .unwrap_err()
        .code,
        "invalid_input"
    );
    assert_eq!(store.list_workspaces(true).unwrap().workspaces.len(), 1);
}

#[test]
fn a_second_new_project_import_into_the_same_folder_is_refused_plainly() {
    let (temp, store, ws, root) = fixture();
    populate(&store, &ws, &root);
    let path = temp.path().join("origin.pwex");
    export_to(&store, &ws, &path, selection());
    let copy = import_new(&store, &path, "import-1").workspace_id;
    let again = ExchangeTarget::NewWorkspace {
        name: "Copy again".into(),
        root: import_folder(&path),
    };
    let error = preview_import(&store, &path.to_string_lossy(), &again).unwrap_err();
    assert!(
        error
            .message
            .contains("already belongs to the project “Coauthor copy”"),
        "{}",
        error.message
    );
    let error = import_exchange(
        &store,
        ImportExchangeRequest {
            path: path.to_string_lossy().into_owned(),
            target: again,
            operation_id: "import-2".into(),
        },
    )
    .unwrap_err();
    assert!(
        error.message.contains("Merge into this project"),
        "{}",
        error.message
    );
    assert!(!error.message.contains("conflicts with existing data"));
    let names: Vec<_> = store
        .list_workspaces(true)
        .unwrap()
        .workspaces
        .into_iter()
        .map(|w| w.id)
        .collect();
    assert_eq!(names.len(), 2);
    assert!(names.contains(&copy));
}
