//! A package names each document's files without saying where they are on the
//! sender's computer, and packages made before that still match.
use super::*;
use serde_json::json;

fn strings<'a>(value: &'a Value, found: &mut Vec<&'a str>) {
    match value {
        Value::String(text) => found.push(text),
        Value::Array(items) => items.iter().for_each(|item| strings(item, found)),
        Value::Object(fields) => fields.values().for_each(|field| strings(field, found)),
        _ => {}
    }
}

/// The one object of `kind` in the package at `path`.
fn packaged(path: &Path, kind: &str) -> Value {
    let mut archive = zip::ZipArchive::new(File::open(path).unwrap()).unwrap();
    let prefix = format!("objects/{kind}/");
    let name = archive
        .file_names()
        .map(|name| name.unwrap().into_owned())
        .find(|name| name.starts_with(&prefix))
        .unwrap();
    serde_json::from_reader(archive.by_name(&name).unwrap()).unwrap()
}

fn papers(ids: Vec<String>) -> ExchangeSelection {
    ExchangeSelection {
        paper_ids: ids,
        ..Default::default()
    }
}

fn single_file(store: &Store, ws: &str, root: &Path) -> String {
    fs::write(root.join("draft.md"), "The effect is 0.13 log points.").unwrap();
    research::import_paper(
        store,
        ImportPaperRequest {
            workspace_id: ws.into(),
            paper_id: None,
            title: "Draft".into(),
            role: "manuscript".into(),
            document_type: None,
            path: root.join("draft.md").to_string_lossy().into_owned(),
            operation_id: "draft".into(),
        },
    )
    .unwrap()
    .paper
    .id
}

/// As a version saved from a run's output is stored.
fn came_from_an_output(store: &Store, paper: &str, output: &Path) {
    store
        .connection()
        .unwrap()
        .execute(
            "UPDATE paper_revisions SET dependency_manifest_json=json_set(dependency_manifest_json,'$.outputSource',?2) WHERE paper_id=?1",
            params![paper, output.to_string_lossy()],
        )
        .unwrap();
}

fn manifest(store: &Store, paper: &str) -> Value {
    let stored: String = store
        .connection()
        .unwrap()
        .query_row(
            "SELECT dependency_manifest_json FROM paper_revisions WHERE paper_id=?1",
            [paper],
            |row| row.get(0),
        )
        .unwrap();
    serde_json::from_str(&stored).unwrap()
}

#[test]
fn a_package_does_not_say_where_a_document_is_on_the_senders_computer() {
    let (temp, store, ws, root) = fixture();
    let paper = single_file(&store, &ws, &root);
    came_from_an_output(&store, &paper, &root.join("draft.md"));
    let stored = manifest(&store, &paper);

    let path = temp.path().join("draft.pwex");
    export_to(&store, &ws, &path, papers(vec![paper.clone()]));
    let sent = packaged(&path, "paper");
    let mut found = Vec::new();
    strings(&sent, &mut found);
    let folders = [
        temp.path().to_path_buf(),
        fs::canonicalize(temp.path()).unwrap(),
    ];
    for text in found {
        assert!(
            !folders
                .iter()
                .any(|folder| text.contains(folder.to_string_lossy().as_ref())),
            "{text}"
        );
    }
    let version = &sent["revisions"][0];
    assert_eq!(version["entrypoint"], "draft.md");
    assert_eq!(
        version["dependencyManifest"]["files"][0]["path"],
        "draft.md"
    );
    // The sender's own record keeps both places.
    assert!(stored["outputSource"].is_string());
    assert!(Path::new(stored["files"][0]["path"].as_str().unwrap()).is_absolute());
    assert_eq!(manifest(&store, &paper), stored);
}

#[test]
fn a_path_from_another_system_is_reduced_to_its_name() {
    let (temp, store, ws, root) = fixture();
    let paper = single_file(&store, &ws, &root);
    // As a backup made on a Windows computer brings it here.
    let place = r"C:\Users\alice\Job market\draft.md";
    store.connection().unwrap().execute(
        "UPDATE paper_revisions SET entrypoint=?2,dependency_manifest_json=json_set(dependency_manifest_json,'$.files[0].path',?2,'$.unresolved',json(?3)) WHERE paper_id=?1",
        params![paper, place, json!([{"path": r"\\server\share\link.csv", "reason": "symlink not followed"}]).to_string()],
    ).unwrap();
    let path = temp.path().join("draft.pwex");
    export_to(&store, &ws, &path, papers(vec![paper]));
    let version = packaged(&path, "paper")["revisions"][0].take();
    assert_eq!(version["entrypoint"], "draft.md");
    let sent = &version["dependencyManifest"];
    assert_eq!(sent["files"][0]["path"], "draft.md");
    assert_eq!(sent["unresolved"][0]["path"], "link.csv");
    assert_eq!(sent["unresolved"][0]["reason"], "symlink not followed");
}

#[test]
fn a_captured_folder_keeps_the_paths_its_files_link_by() {
    let (temp, store, ws, root) = fixture();
    let source = root.join("paper");
    fs::create_dir_all(source.join("sections")).unwrap();
    fs::write(
        source.join("main.tex"),
        r"\documentclass{article}\begin{document}\input{sections/intro}\end{document}",
    )
    .unwrap();
    fs::write(source.join("sections/intro.tex"), "Introduction").unwrap();
    let paper = research::import_paper(
        &store,
        ImportPaperRequest {
            workspace_id: ws.clone(),
            paper_id: None,
            title: "Folder".into(),
            role: "manuscript".into(),
            document_type: None,
            path: source.to_string_lossy().into_owned(),
            operation_id: "folder".into(),
        },
    )
    .unwrap()
    .paper
    .id;
    let path = temp.path().join("folder.pwex");
    export_to(&store, &ws, &path, papers(vec![paper.clone()]));
    let sent = packaged(&path, "paper");
    let sent = &sent["revisions"][0]["dependencyManifest"];
    assert_eq!(*sent, manifest(&store, &paper));
    let listed: BTreeSet<_> = sent["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| file["path"].as_str().unwrap().replace('\\', "/"))
        .collect();
    assert_eq!(
        listed,
        BTreeSet::from(["main.tex".to_string(), "sections/intro.tex".to_string()])
    );
}

#[test]
fn a_package_that_still_holds_full_paths_matches_one_that_does_not() {
    let (temp, store, ws, root) = fixture();
    let paper = single_file(&store, &ws, &root);
    came_from_an_output(&store, &paper, &root.join("draft.md"));
    let new = temp.path().join("new.pwex");
    export_to(&store, &ws, &new, papers(vec![paper.clone()]));
    // Earlier versions sent the stored manifest as it was.
    let stored = manifest(&store, &paper);
    let old = rewritten(&new, &temp.path().join("old.pwex"), |name, bytes| {
        if !name.starts_with("objects/paper/") {
            return (name, bytes);
        }
        let mut value: Value = serde_json::from_slice(&bytes).unwrap();
        value["revisions"][0]["dependencyManifest"] = stored.clone();
        (name, serde_json::to_vec(&value).unwrap())
    });
    assert_eq!(
        packaged(&old, "paper")["revisions"][0]["dependencyManifest"],
        stored
    );
    for (first, second) in [(&old, &new), (&new, &old)] {
        let recipient = tempfile::tempdir().unwrap();
        let recipient = Store::open_at(recipient.path()).unwrap();
        let folder = tempfile::tempdir().unwrap();
        let copy = import_exchange(
            &recipient,
            ImportExchangeRequest {
                path: first.to_string_lossy().into_owned(),
                target: ExchangeTarget::NewWorkspace {
                    name: "Coauthor copy".into(),
                    root: Some(folder.path().to_string_lossy().into_owned()),
                },
                operation_id: "first".into(),
            },
        )
        .unwrap()
        .workspace_id;
        let again = import_into(&recipient, second, &copy, "second");
        assert_eq!((again.identical, again.conflicts), (1, 0));
    }
}
