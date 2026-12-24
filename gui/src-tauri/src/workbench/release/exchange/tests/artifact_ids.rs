//! Imported evidence, series and execution outputs name the receiving
//! project's own artifact rows, not the sender's.
use super::*;

/// A claim whose evidence is an artifact of the sender's project.
fn artifact_evidence(store: &Store, ws: &str, root: &Path) -> (String, String) {
    populate(store, ws, root);
    let file = root.join("results.json");
    fs::write(&file, br#"{"estimate":0.13}"#).unwrap();
    let (hash, size) = hash_file(&file).unwrap();
    store
        .connection()
        .unwrap()
        .execute(
            "INSERT INTO artifacts(id,workspace_id,content_hash,media_kind,size_bytes,origin,storage_reference,original_path,created_at) VALUES('artifact_sender',?1,?2,'json',?3,'execution',?4,NULL,'2026-01-01T00:00:00Z')",
            params![ws, hash, size as i64, file.to_string_lossy()],
        )
        .unwrap();
    let claim = research::propose_claim(
        store,
        research::ProposeClaimRequest {
            workspace_id: ws.into(),
            paper_id: None,
            claim: "The effect is 0.13 log points".into(),
            kind: "empirical".into(),
            origin: "user".into(),
            operation_id: "claim".into(),
        },
        false,
    )
    .unwrap();
    research::propose_evidence(
        store,
        research::ProposeEvidenceRequest {
            workspace_id: ws.into(),
            claim_version_id: claim.version_id,
            target_type: "artifact".into(),
            target_id: "artifact_sender".into(),
            locator: None,
            relation: "supports".into(),
            assessor: "user".into(),
            operation_id: "evidence".into(),
        },
        false,
    )
    .unwrap();
    (hash, file.to_string_lossy().into_owned())
}

/// The imported evidence target in `ws`, checked to be one of its own
/// artifacts with `hash`, and kept by a retention row.
fn imported_target(store: &Store, ws: &str, hash: &str) -> String {
    let conn = store.connection().unwrap();
    let target: String = conn
        .query_row(
            "SELECT target_id FROM evidence_links WHERE workspace_id=?1",
            [ws],
            |r| r.get(0),
        )
        .unwrap();
    let (owner, content, reference): (String, String, String) = conn
        .query_row(
            "SELECT workspace_id,content_hash,storage_reference FROM artifacts WHERE id=?1",
            [&target],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!((owner.as_str(), content.as_str()), (ws, hash));
    let retained: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM retained_blobs WHERE storage_reference=?1)",
            [&reference],
            |r| r.get(0),
        )
        .unwrap();
    assert!(retained, "{reference} has no retention row");
    target
}

#[test]
fn imported_evidence_points_at_each_projects_own_artifact() {
    let (temp, store, ws, root) = fixture();
    let (hash, _) = artifact_evidence(&store, &ws, &root);
    let path = temp.path().join("ledger.pwex");
    export_to(
        &store,
        &ws,
        &path,
        ExchangeSelection {
            include_ledger: true,
            ..selection()
        },
    );
    let manifest = package::extract(&path.to_string_lossy()).unwrap().manifest;
    let blob = manifest
        .blobs
        .iter()
        .find(|b| b.role == "evidence_target")
        .unwrap();
    assert_eq!(
        blob.artifacts,
        vec![BlobArtifact {
            id: "artifact_sender".into(),
            media_kind: "json".into()
        }]
    );

    let first = import_new(&store, &path, "import-1");
    let other = temp.path().join("second-project");
    fs::create_dir_all(&other).unwrap();
    let second = import_exchange(
        &store,
        ImportExchangeRequest {
            path: path.to_string_lossy().into_owned(),
            target: ExchangeTarget::NewWorkspace {
                name: "Second copy".into(),
                root: Some(other.to_string_lossy().into_owned()),
            },
            operation_id: "import-2".into(),
        },
    )
    .unwrap();
    let one = imported_target(&store, &first.workspace_id, &hash);
    let two = imported_target(&store, &second.workspace_id, &hash);
    assert_ne!(one, "artifact_sender");
    assert_ne!(one, two);

    // Importing again finds the same rows: nothing to decide.
    let again = ExchangeTarget::ExistingWorkspace {
        workspace_id: first.workspace_id.clone(),
    };
    let preview = preview_import(&store, &path.to_string_lossy(), &again).unwrap();
    assert!(preview
        .decisions
        .iter()
        .any(|d| d.kind == "evidence" && d.outcome == "identical"));
    let report = import_into(&store, &path, &first.workspace_id, "import-3");
    assert_eq!(report.conflicts, 0);
    assert_eq!(imported_target(&store, &first.workspace_id, &hash), one);
}

#[test]
fn evidence_from_a_package_without_artifact_ids_finds_its_target_by_hash() {
    let (temp, store, ws, root) = fixture();
    let (hash, _) = artifact_evidence(&store, &ws, &root);
    let path = temp.path().join("ledger.pwex");
    export_to(
        &store,
        &ws,
        &path,
        ExchangeSelection {
            include_ledger: true,
            ..selection()
        },
    );
    let older = rewritten(&path, &temp.path().join("older.pwex"), |name, bytes| {
        if name != "manifest.json" {
            return (name, bytes);
        }
        let mut manifest: Value = serde_json::from_slice(&bytes).unwrap();
        for blob in manifest["blobs"].as_array_mut().unwrap() {
            blob.as_object_mut().unwrap().remove("artifacts");
        }
        (name, serde_json::to_vec(&manifest).unwrap())
    });
    let report = import_new(&store, &older, "import");
    let target = imported_target(&store, &report.workspace_id, &hash);
    assert_ne!(target, "artifact_sender");
}

/// Windows can't hold this name, so only other systems can test it whole.
#[cfg(unix)]
#[test]
fn an_output_whose_ending_other_computers_refuse_still_travels() {
    let (temp, store, ws, root) = fixture();
    let (hash, file) = artifact_evidence(&store, &ws, &root);
    let stored = store.root_path().join("blobs").join(format!("{hash}.csv?"));
    fs::rename(file, &stored).unwrap();
    store
        .connection()
        .unwrap()
        .execute(
            "UPDATE artifacts SET storage_reference=?1 WHERE id='artifact_sender'",
            [stored.to_string_lossy()],
        )
        .unwrap();
    let path = temp.path().join("ledger.pwex");
    export_to(
        &store,
        &ws,
        &path,
        ExchangeSelection {
            include_ledger: true,
            ..selection()
        },
    );
    let manifest = package::extract(&path.to_string_lossy()).unwrap().manifest;
    assert!(manifest
        .blobs
        .iter()
        .any(|blob| blob.archive_path == format!("blobs/{hash}")));
    let report = import_new(&store, &path, "import");
    imported_target(&store, &report.workspace_id, &hash);
}

#[test]
fn the_same_bytes_saved_with_two_spellings_of_an_ending_travel_once() {
    let packaged = std::collections::BTreeMap::from([("blobs/aa.PDF".to_string(), ())]);
    let name = |file: &str| selection::blob_name(Path::new(file), "aa", &packaged);
    assert_eq!(name("/store/blobs/aa.PDF"), "blobs/aa.PDF");
    assert_eq!(name("/store/blobs/aa.pdf"), "blobs/aa.PDF");
    assert_eq!(name("/store/blobs/aa.txt"), "blobs/aa.txt");
    assert_eq!(name("/store/blobs/aa.a|b"), "blobs/aa");
}
