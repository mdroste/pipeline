//! Project records keep a sender's decisions out of the recipient's store, as
//! notes, claims, and evidence do. Each case is exported from one project and
//! imported into another through a real package.
use super::*;
use crate::workbench::project::{
    editor_file, project_index, put_older_record, record, records, studio_mutate, StudioAction,
    StudioMutation,
};
use serde_json::json;

fn act(store: &Store, ws: &str, operation: &str, action: StudioAction) -> Value {
    studio_mutate(
        store,
        StudioMutation {
            workspace_id: ws.into(),
            operation_id: operation.into(),
            action,
        },
    )
    .unwrap()
}

/// A confirmed link, a supported note with a passing check, a checked source, and
/// an accepted edit, each as the researcher made it in an earlier version.
fn decided_records(temp: &tempfile::TempDir, store: &Store, ws: &str, root: &Path) -> PathBuf {
    populate(store, ws, root);
    let connection = store.connection().unwrap();
    connection.execute("INSERT INTO research_executions (id, workspace_id, adapter, command_json, cwd, input_manifest_json, dependency_hash, outcome, output_manifest_json, validation_json, snapshot_consistency, created_at) VALUES ('execution_sent', ?1, 'command', '[]', ?2, '{\"files\":[]}', 'hash', 'completed', '{\"artifacts\":[]}', '{}', 'complete', 't')", params![ws, root.to_string_lossy()]).unwrap();
    let result = json!({"resultId":"headline","estimand":"slope","specificationId":"main","sampleId":"sample","estimate":0.13,"standardError":null,"confidenceInterval":null,"n":100,"units":"log points","transformation":null,"uncertaintyMethod":"OLS","sourceExecutionId":"execution_sent","artifactLocator":"results.json"});
    connection.execute("INSERT INTO structured_results VALUES('result_sent','execution_sent','headline',?1,'t')", [result.to_string()]).unwrap();
    drop(connection);
    let anchor = records(store, ws, "anchor").unwrap().remove(0);
    let put = |id: &str, kind: &str, body: Value| {
        put_older_record(store, ws, id, kind, &body);
    };
    put(
        "binding_sent",
        "binding",
        json!({"result":{"executionId":"execution_sent","resultId":"headline"},"anchorId":anchor.id,"role":"prose","component":"estimate","printed":"0.13","precision":2,"reportedUnits":"log points","origin":"manual","confirmed":true}),
    );
    put(
        "theory_sent",
        "theory",
        json!({"kind":"proposition","title":"Existence","statement":"An equilibrium exists.","body":"","assumptions":[],"assumptionIds":[],"anchorIds":[],"relatedIds":[],"unresolvedSteps":[],"status":"supported","rejectionReason":"","origin":"manual","promotions":[]}),
    );
    put(
        "check_sent",
        "check",
        json!({"check":{"theoryId":"theory_sent","method":"analytical_argument","outcome":"passed","summary":"Fixed-point argument","domain":"","tolerance":null,"precision":null,"executionId":null,"recipeRunId":null,"anchorIds":[],"claimsGenerality":true,"origin":"manual"},"scope":"general","label":"Analytical argument recorded"}),
    );
    put(
        "literature_sent",
        "literature",
        json!({"note":{"question":"Who showed this?","statement":"Smith shows it.","citationKey":"smith","sourceVersionId":null,"start":null,"end":null,"quote":"","identityChecked":true,"support":"unsupported","method":"manual","relatedVersionIds":[]},"source":null,"checklist":{"identity":"researcher_checked","access":"unavailable","passageRelevance":"unsupported","assessmentMethod":"manual","freshness":"exact retained version; later versions require a new assessment"}}),
    );
    fs::write(root.join("draft.tex"), "first").unwrap();
    let opened = editor_file(store, ws, None, "draft.tex").unwrap();
    act(
        store,
        ws,
        "save",
        StudioAction::SaveText {
            checkpoint_id: None,
            path: "draft.tex".into(),
            expected_hash: opened.hash,
            content: "second".into(),
        },
    );
    let path = temp.path().join("records.pwex");
    export_to(
        store,
        ws,
        &path,
        ExchangeSelection {
            record_kinds: [
                "anchor",
                "binding",
                "theory",
                "check",
                "literature",
                "application",
                "checkpoint",
            ]
            .map(String::from)
            .to_vec(),
            execution_ids: vec!["execution_sent".into()],
            ..Default::default()
        },
    );
    path
}
fn only(store: &Store, ws: &str, kind: &str) -> project::ProjectRecord {
    let mut all = records(store, ws, kind).unwrap();
    assert_eq!(all.len(), 1, "{kind}");
    all.remove(0)
}

#[test]
fn a_senders_project_decisions_arrive_held_back_and_marked() {
    let (temp, store, ws, root) = fixture();
    let path = decided_records(&temp, &store, &ws, &root);
    let imported = import_new(&store, &path, "import-1").workspace_id;

    let binding = only(&store, &imported, "binding");
    assert_eq!(binding.body["confirmed"], false);
    assert_eq!(binding.body["importedStatus"], "confirmed");
    assert!(binding.body["importedFrom"].is_string());

    let note = only(&store, &imported, "theory");
    assert_eq!(note.body["status"], "open");
    assert_eq!(note.body["importedStatus"], "supported");
    let check = only(&store, &imported, "check");
    assert_eq!(check.body["importedStatus"], "passed");

    let literature = only(&store, &imported, "literature");
    assert_eq!(literature.body["checklist"]["identity"], "sender_reported");
    assert_eq!(literature.body["note"]["identityChecked"], false);
    assert!(literature.body["importedFrom"].is_string());

    let application = only(&store, &imported, "application");
    assert_eq!(application.body["state"], "imported");
    assert_eq!(application.body["importedStatus"], "applied");
    assert_eq!(
        only(&store, &imported, "checkpoint").body["state"],
        "imported"
    );
}

#[test]
fn an_interrupted_edit_from_a_sender_is_not_interrupted_here() {
    let (temp, store, ws, root) = fixture();
    let path = decided_records(&temp, &store, &ws, &root);
    store.connection().unwrap().execute("UPDATE project_records SET body_json=json_set(body_json,'$.state','recovery_required') WHERE kind='application' AND workspace_id=?1",[&ws]).unwrap();
    let path = path.with_file_name("interrupted.pwex");
    export_to(
        &store,
        &ws,
        &path,
        ExchangeSelection {
            record_kinds: vec!["application".into(), "checkpoint".into()],
            ..Default::default()
        },
    );
    let imported = import_new(&store, &path, "import-1").workspace_id;
    let application = only(&store, &imported, "application");
    assert_eq!(application.body["state"], "imported");
    assert_eq!(application.body["importedStatus"], "recovery_required");
    let index = project_index(&store).unwrap();
    let row = index.iter().find(|p| p.id == imported).unwrap();
    assert_eq!(row.interrupted_edits, 0);
}

#[test]
fn importing_the_same_package_again_finds_nothing_changed() {
    let (temp, store, ws, root) = fixture();
    let path = decided_records(&temp, &store, &ws, &root);
    let imported = import_new(&store, &path, "import-1").workspace_id;
    let again = import_into(&store, &path, &imported, "import-2");
    assert_eq!(again.conflicts, 0);
    assert_eq!(only(&store, &imported, "binding").body["confirmed"], false);
}

#[test]
fn taking_an_imported_record_does_not_confirm_it_for_the_recipient() {
    let (temp, store, ws, root) = fixture();
    let path = decided_records(&temp, &store, &ws, &root);
    let imported = import_new(&store, &path, "import-1").workspace_id;
    let held = only(&store, &imported, "binding");
    store.connection().unwrap().execute("UPDATE project_records SET revision=revision+1,body_json=json_set(body_json,'$.reportedUnits','log pts') WHERE id=?1", [&held.id]).unwrap();
    assert_eq!(
        import_into(&store, &path, &imported, "import-2").conflicts,
        1
    );
    let conflict = list_conflicts(&store, &imported).unwrap().remove(0);
    resolve_conflict(&store, &imported, &conflict.id, true).unwrap();

    let taken = record(&store, &imported, &held.id, "binding").unwrap();
    assert_eq!(taken.body["reportedUnits"], "log points");
    assert_eq!(taken.body["confirmed"], false);
    assert_eq!(taken.body["importedStatus"], "confirmed");
    assert!(taken.body["importedFrom"].is_string());
    assert_eq!(
        import_into(&store, &path, &imported, "import-3").conflicts,
        0
    );
}

#[cfg(unix)]
#[test]
fn a_package_lists_a_receipts_declared_inputs_and_says_it_cannot_reproduce_them() {
    let (temp, store, ws, root) = fixture();
    fs::write(root.join("panel.csv"), "id,y\n1,2\n").unwrap();
    let profile = research::save_execution_profile(
        &store,
        research::SaveExecutionProfileRequest {
            profile_id: None,
            workspace_id: ws.clone(),
            name: "Declared input".into(),
            adapter: "command".into(),
            argv: vec!["/bin/sh".into(), "-c".into(), "wc -l panel.csv".into()],
            cwd: root.to_string_lossy().into_owned(),
            environment: json!({}),
            inputs: vec!["panel.csv".into()],
            timeout_seconds: 10,
            outputs: vec![],
            expected_revision: None,
            operation_id: "profile".into(),
        },
    )
    .unwrap();
    let preview = research::preview_host_execution(&store, &profile.id).unwrap();
    research::authorize_host_execution(&store, &profile.id, &preview.fingerprint).unwrap();
    let receipt = research::run_execution(
        &store,
        research::RunExecutionRequest {
            plan_id: None,
            profile_id: profile.id,
            session_id: None,
            test_only: true,
            operation_id: "run".into(),
        },
    )
    .unwrap();

    let path = temp.path().join("receipt.pwex");
    export_to(
        &store,
        &ws,
        &path,
        ExchangeSelection {
            execution_ids: vec![receipt.id.clone()],
            ..Default::default()
        },
    );
    let mut archive = zip::ZipArchive::new(File::open(&path).unwrap()).unwrap();
    let manifest: Value =
        serde_json::from_reader(archive.by_name("manifest.json").unwrap()).unwrap();
    let references = manifest["externalReferences"].as_array().unwrap();
    assert!(
        references
            .iter()
            .any(|r| r["kind"] == "execution_input"
                && r["id"] == format!("{}:input-1", receipt.id)),
        "{references:?}"
    );
    assert!(manifest["limitations"]
        .as_array()
        .unwrap()
        .iter()
        .any(|l| l.as_str().unwrap().contains("not reproducible")));
    drop(archive);
    import_new(&store, &path, "import-receipt");
}

/// Two edits still open on the sender's computer: one that changed a file and
/// waits for the researcher, and one nobody has checked for changes.
fn open_edits(store: &Store, ws: &str, root: &Path) -> (String, String) {
    fs::write(root.join("draft.tex"), "first").unwrap();
    let mutate = |operation: &str, action: ProjectAction| {
        serde_json::from_value::<project::ProjectRecord>(
            project::mutate(
                store,
                ProjectMutation {
                    workspace_id: ws.into(),
                    operation_id: operation.into(),
                    action,
                },
            )
            .unwrap(),
        )
        .unwrap()
    };
    let edit = |name: &str| {
        let task = mutate(
            &format!("task-{name}"),
            ProjectAction::CreateTask {
                objective: format!("Tighten the draft ({name})"),
                anchor_id: None,
                expected_outputs: vec![],
                expected_checks: vec![],
            },
        );
        mutate(
            &format!("edit-{name}"),
            ProjectAction::Checkpoint {
                task_id: task.id,
                paths: vec!["draft.tex".into()],
                backend: "copy".into(),
            },
        )
    };
    let waiting = edit("waiting");
    let copy = PathBuf::from(waiting.body["taskRoot"].as_str().unwrap());
    fs::write(copy.join("draft.tex"), "second").unwrap();
    let waiting = mutate(
        "check",
        ProjectAction::CaptureChanges {
            checkpoint_id: waiting.id,
        },
    );
    assert_eq!(waiting.body["state"], "review");
    let unchecked = edit("unchecked");
    assert_eq!(unchecked.body["state"], "isolated");
    assert_eq!(unchecked.body["proposed"], json!({}));
    (waiting.id, unchecked.id)
}

fn edits() -> ExchangeSelection {
    ExchangeSelection {
        record_kinds: vec!["task".into(), "checkpoint".into()],
        ..Default::default()
    }
}

#[test]
fn an_edit_still_open_at_the_sender_leaves_nothing_to_review_here() {
    use crate::workbench::project::folders;
    let (temp, store, ws, root) = fixture();
    open_edits(&store, &ws, &root);
    let path = temp.path().join("open.pwex");
    export_to(&store, &ws, &path, edits());
    let imported = import_new(&store, &path, "import-1").workspace_id;

    let copies = records(&store, &imported, "checkpoint").unwrap();
    assert_eq!(copies.len(), 2);
    for copy in &copies {
        assert_eq!(copy.body["state"], "imported");
        assert!(copy.body["importedFrom"].is_string());
        // What the sender's edit changed, and nothing it did not.
        let changed = copy.body["base"] != copy.body["proposed"];
        assert_eq!(copy.body["importedStatus"] == "review", changed);
    }
    assert!(copies
        .iter()
        .any(|copy| copy.body["importedStatus"] == "isolated"));
    let waiting = |project: &str| {
        folders::states(&store, project)
            .unwrap()
            .iter()
            .map(|folder| folder.edits_to_review)
            .sum::<usize>()
    };
    assert_eq!((waiting(&ws), waiting(&imported)), (1, 0));
    let connection = store.connection().unwrap();
    assert!(folders::holds_unfinished_work(&connection, &ws).unwrap());
    assert!(!folders::holds_unfinished_work(&connection, &imported).unwrap());

    let again = import_into(&store, &path, &imported, "import-2");
    assert_eq!((again.conflicts, again.updated), (0, 0));
}

#[test]
fn an_edit_the_sender_settles_later_is_taken_without_a_question() {
    let (temp, store, ws, root) = fixture();
    let (waiting, unchecked) = open_edits(&store, &ws, &root);
    let first = temp.path().join("first.pwex");
    export_to(&store, &ws, &first, edits());
    let imported = import_new(&store, &first, "import-1").workspace_id;
    for (edit, operation) in [(waiting, "reject"), (unchecked, "check-unchanged")] {
        project::mutate(
            &store,
            ProjectMutation {
                workspace_id: ws.clone(),
                operation_id: operation.into(),
                action: if operation == "reject" {
                    ProjectAction::Reject {
                        checkpoint_id: edit,
                    }
                } else {
                    ProjectAction::CaptureChanges {
                        checkpoint_id: edit,
                    }
                },
            },
        )
        .unwrap();
    }
    let second = temp.path().join("second.pwex");
    export_to(&store, &ws, &second, edits());
    let report = import_into(&store, &second, &imported, "import-2");
    assert_eq!((report.updated, report.conflicts), (2, 0));
    let copies = records(&store, &imported, "checkpoint").unwrap();
    let held = |state: &str| copies.iter().find(|copy| copy.body["state"] == state);
    assert!(held("rejected").is_some());
    let unchanged = &held("imported").unwrap().body;
    assert_eq!(unchanged["importedStatus"], "isolated");
    let content = |files: &str| unchanged[files]["draft.tex"]["hash"].clone();
    assert!(content("base").is_string());
    assert_eq!(content("proposed"), content("base"));
}

#[test]
fn a_kind_this_version_does_not_know_is_not_counted_as_added() {
    let (temp, store, ws, root) = fixture();
    populate(&store, &ws, &root);
    let path = temp.path().join("origin.pwex");
    export_to(&store, &ws, &path, selection());
    let unknown = |text: &[u8]| {
        String::from_utf8_lossy(text)
            .replace("\"kind\": \"task\"", "\"kind\": \"hologram\"")
            .into_bytes()
    };
    let changed = rewritten(
        &path,
        &temp.path().join("unknown.pwex"),
        |name, bytes| match name.as_str() {
            "manifest.json" => (name, unknown(&bytes)),
            _ => (name.replace("objects/task/", "objects/hologram/"), bytes),
        },
    );
    let recipient = Store::open_at(&temp.path().join("recipient")).unwrap();
    let target = ExchangeTarget::NewWorkspace {
        name: "Coauthor copy".into(),
        root: import_folder(&changed),
    };
    let preview = preview_import(&recipient, &changed.to_string_lossy(), &target).unwrap();
    assert_eq!((preview.decisions.len(), preview.new), (4, 3));
    let report = import_new(&recipient, &changed, "import");
    assert_eq!(report.new, 3);
    assert!(records(&recipient, &report.workspace_id, "task")
        .unwrap()
        .is_empty());
}
