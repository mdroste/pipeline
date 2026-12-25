use super::*;
use std::fs;

#[test]
fn cited_source_files_become_bounded_run_artifacts() {
    let source = tempfile::tempdir().unwrap();
    fs::create_dir_all(source.path().join("src")).unwrap();
    fs::write(source.path().join("src/lib.rs"), "fn invariant() {}\n").unwrap();
    let runs = tempfile::tempdir().unwrap();
    let mut writer = RunWriter::create_in(runs.path(), "source-evidence").unwrap();
    let evidence = crate::models::FindingEvidence {
        source_path: "src/lib.rs".into(),
        line_start: Some(1),
        ..Default::default()
    };
    let mut products = crate::models::RunProducts {
        findings: Some(crate::models::FindingSet {
            findings: vec![crate::models::Finding {
                id: "invariant".into(),
                title: "Broken invariant".into(),
                evidence: vec![evidence.clone(), evidence],
                ..Default::default()
            }],
            ..Default::default()
        }),
        ..Default::default()
    };

    assert!(writer
        .capture_source_evidence(&mut products, source.path())
        .is_empty());
    let findings = products.findings.unwrap();
    let artifact_path = "context/source-evidence/src/lib.rs";
    assert!(findings.findings[0]
        .evidence
        .iter()
        .all(|item| item.artifact_path == artifact_path));
    assert_eq!(
        fs::read_to_string(writer.dir().join(artifact_path)).unwrap(),
        "fn invariant() {}\n"
    );
    let manifest = writer.current_manifest();
    assert_eq!(
        manifest
            .artifacts
            .iter()
            .filter(|artifact| artifact.rel_path == artifact_path)
            .count(),
        1
    );
}

#[test]
fn cited_files_in_a_named_folder_are_captured_after_the_primary_source() {
    let paper = tempfile::tempdir().unwrap();
    fs::write(paper.path().join("main.tex"), "Clustered by state.\n").unwrap();
    let code = tempfile::tempdir().unwrap();
    fs::create_dir_all(code.path().join("code")).unwrap();
    fs::write(
        code.path().join("code/analysis.do"),
        "reg y x, vce(robust)\n",
    )
    .unwrap();
    // The primary source of a PDF is a file, not a folder.
    let pdf = paper.path().join("paper.pdf");
    fs::write(&pdf, "%PDF").unwrap();
    let runs = tempfile::tempdir().unwrap();
    let mut writer = RunWriter::create_in(runs.path(), "named-source-evidence").unwrap();
    let cite = |path: &str| crate::models::FindingEvidence {
        source_path: path.into(),
        line_start: Some(1),
        ..Default::default()
    };
    let mut products = crate::models::RunProducts {
        findings: Some(crate::models::FindingSet {
            findings: vec![crate::models::Finding {
                id: "clustering".into(),
                title: "Clustering differs".into(),
                evidence: vec![
                    cite("main.tex"),
                    cite("code/analysis.do"),
                    cite("missing.do"),
                ],
                ..Default::default()
            }],
            ..Default::default()
        }),
        ..Default::default()
    };

    let warnings = writer.capture_source_evidence_in(&mut products, &[paper.path(), code.path()]);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("missing.do"));
    let evidence = &products.findings.as_ref().unwrap().findings[0].evidence;
    assert_eq!(
        evidence[0].artifact_path,
        "context/source-evidence/main.tex"
    );
    assert_eq!(
        evidence[1].artifact_path,
        "context/source-evidence/code/analysis.do"
    );
    assert!(evidence[2].artifact_path.is_empty());
    assert_eq!(
        fs::read_to_string(writer.dir().join(&evidence[1].artifact_path)).unwrap(),
        "reg y x, vce(robust)\n"
    );

    // A file as the primary source leaves the named folder to resolve.
    let mut writer = RunWriter::create_in(runs.path(), "pdf-source-evidence").unwrap();
    let mut products = crate::models::RunProducts {
        findings: Some(crate::models::FindingSet {
            findings: vec![crate::models::Finding {
                id: "clustering".into(),
                title: "Clustering differs".into(),
                evidence: vec![cite("code/analysis.do")],
                ..Default::default()
            }],
            ..Default::default()
        }),
        ..Default::default()
    };
    assert!(writer
        .capture_source_evidence_in(&mut products, &[pdf.as_path(), code.path()])
        .is_empty());
    assert_eq!(
        products.findings.unwrap().findings[0].evidence[0].artifact_path,
        "context/source-evidence/code/analysis.do"
    );
}

#[test]
fn source_evidence_capture_rejects_path_traversal() {
    let source = tempfile::tempdir().unwrap();
    let runs = tempfile::tempdir().unwrap();
    let mut writer = RunWriter::create_in(runs.path(), "unsafe-source-evidence").unwrap();
    let mut products = crate::models::RunProducts {
        findings: Some(crate::models::FindingSet {
            findings: vec![crate::models::Finding {
                id: "unsafe".into(),
                title: "Unsafe path".into(),
                evidence: vec![crate::models::FindingEvidence {
                    source_path: "../secret.txt".into(),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        }),
        ..Default::default()
    };

    let warnings = writer.capture_source_evidence(&mut products, source.path());
    assert!(warnings.iter().any(|warning| warning.contains("unsafe")));
    assert!(products.findings.unwrap().findings[0].evidence[0]
        .artifact_path
        .is_empty());
    assert!(writer.current_manifest().artifacts.is_empty());
}

#[test]
fn completed_page_entries_compact_without_removing_files() {
    let root = tempfile::tempdir().unwrap();
    let mut writer = RunWriter::create_in(root.path(), "compact-pages").unwrap();
    writer
        .add_text("report.md", "Report", "report", "# Report")
        .unwrap();
    fs::create_dir_all(writer.dir().join("artifacts/pages")).unwrap();
    for page in 1..=3 {
        let rel_path = format!("artifacts/pages/page-{page:02}.jpg");
        fs::write(writer.dir().join(&rel_path), [0xff, 0xd8, page as u8]).unwrap();
        writer
            .register_existing(&rel_path, &format!("Page {page}"), "pages")
            .unwrap();
    }

    assert_eq!(writer.compact_page_artifacts().unwrap(), 3);
    let manifest = writer.current_manifest();
    assert_eq!(manifest.artifacts.len(), 1);
    assert_eq!(
        manifest.page_artifacts,
        Some(PageArtifactIndex {
            count: 3,
            digit_width: 2,
            extension: "jpg".to_string(),
            total_bytes: 9,
        })
    );
    assert_eq!(
        manifest
            .page_artifacts
            .as_ref()
            .unwrap()
            .rel_path(2)
            .unwrap(),
        "artifacts/pages/page-02.jpg"
    );
    assert_eq!(manifest.to_summary().artifact_count, 4);
    assert!(writer.dir().join("artifacts/pages/page-03.jpg").is_file());
}

#[test]
fn unfinished_writer_keeps_a_failed_manifest_and_artifact_index() {
    let temp = tempfile::tempdir().unwrap();
    {
        let mut writer = RunWriter::create_in(temp.path(), "run-1").unwrap();
        writer
            .add_text("context/input.md", "Input", "context", "hello")
            .unwrap();
        writer
            .record_extra_input("letter", "context/input.md")
            .unwrap();
        writer
            .record_extra_input_source("letter", "/inputs/letter.docx")
            .unwrap();
    }

    let content = fs::read_to_string(temp.path().join("run-1/manifest.json")).unwrap();
    let manifest: RunManifest = serde_json::from_str(&content).unwrap();
    assert_eq!(manifest.status, "failed");
    assert_eq!(
        manifest.artifact_schema_version,
        CURRENT_ARTIFACT_SCHEMA_VERSION
    );
    assert_eq!(manifest.artifacts.len(), 1);
    assert_eq!(
        manifest.extra_inputs.get("letter").map(String::as_str),
        Some("context/input.md")
    );
    assert_eq!(
        manifest
            .extra_input_sources
            .get("letter")
            .map(String::as_str),
        Some("/inputs/letter.docx")
    );
}

#[test]
fn canonical_document_is_durable_before_orientation_or_bundle_work() {
    let temp = tempfile::tempdir().unwrap();
    let run_dir;
    {
        let mut writer = RunWriter::create_in(temp.path(), "early_document_run").unwrap();
        writer
            .add_text(
                DOCUMENT_TEXT_PATH,
                "Readable document",
                "document",
                "exact extracted text\n",
            )
            .unwrap();
        run_dir = writer.dir().to_path_buf();
        // Dropping here models any bundle/orientation error after the
        // extraction has been captured but before report finalization.
    }

    let manifest: RunManifest =
        serde_json::from_str(&fs::read_to_string(run_dir.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest.status, "failed");
    assert_eq!(
        captured_document_rel_path(&run_dir, &manifest).unwrap(),
        DOCUMENT_TEXT_PATH
    );
    assert_eq!(
        fs::read_to_string(run_dir.join(DOCUMENT_TEXT_PATH)).unwrap(),
        "exact extracted text\n"
    );
    assert!(!run_dir.join(LEGACY_EXTRACTED_TEXT_PATH).exists());
}

#[test]
fn finished_writer_is_not_overwritten_by_drop() {
    let temp = tempfile::tempdir().unwrap();
    let writer = RunWriter::create_in(temp.path(), "run-2").unwrap();
    writer
        .finish(RunFinishMeta {
            status: "done".into(),
            ..Default::default()
        })
        .unwrap();

    let content = fs::read_to_string(temp.path().join("run-2/manifest.json")).unwrap();
    let manifest: RunManifest = serde_json::from_str(&content).unwrap();
    assert_eq!(manifest.status, "done");
}

#[test]
fn oversized_manifest_is_rejected_without_replacing_last_valid_copy() {
    let temp = tempfile::tempdir().unwrap();
    let mut writer = RunWriter::create_in(temp.path(), "bounded-manifest").unwrap();
    writer
        .meta
        .variables
        .insert("huge".to_string(), "x".repeat(MAX_MANIFEST_BYTES));
    assert!(writer.persist_current().is_err());

    let content = fs::read_to_string(temp.path().join("bounded-manifest/manifest.json")).unwrap();
    let manifest: RunManifest = serde_json::from_str(&content).unwrap();
    assert!(manifest.variables.is_empty());
}

#[test]
fn run_ids_are_unique_and_directories_are_exclusive() {
    assert_ne!(new_run_id("abc"), new_run_id("abc"));
    let temp = tempfile::tempdir().unwrap();
    let writer = RunWriter::create_in(temp.path(), "same-id").unwrap();
    assert!(RunWriter::create_in(temp.path(), "same-id").is_err());
    drop(writer);
}

#[test]
fn unlisted_artifact_cap_deletes_every_excess_file() {
    let temp = tempfile::tempdir().unwrap();
    let mut writer = RunWriter::create_in(temp.path(), "quota-run").unwrap();
    let artifacts = writer.dir().join("artifacts");
    fs::create_dir_all(&artifacts).unwrap();
    for index in 0..505 {
        fs::write(artifacts.join(format!("{index:04}.txt")), "x").unwrap();
    }

    assert_eq!(writer.register_unlisted("artifacts", "files"), 500);
    assert_eq!(fs::read_dir(&artifacts).unwrap().count(), 500);
}

/// The flush adapts to the volume, but a save that did not reach the drive
/// still reports it: a manifest must not read as saved when it was not.
#[test]
#[cfg(unix)]
fn run_records_flush_on_any_volume_and_still_report_a_failed_save() {
    use crate::safety::simulate_sync_failure;
    let temp = tempfile::tempdir().unwrap();
    let writer = RunWriter::create_in(temp.path(), "sync-run").unwrap();
    let dir = writer.dir().to_path_buf();
    let manifest: RunManifest =
        serde_json::from_slice(&fs::read(dir.join("manifest.json")).unwrap()).unwrap();
    let record = dir.join("record.txt");
    fs::write(&record, "x").unwrap();

    simulate_sync_failure(Some((libc::ENOTSUP, false)));
    let adapted_manifest = write_manifest(&dir, &manifest);
    let adapted_text = write_text_atomic(&dir, "recovered.txt", b"x");
    let adapted_record = crate::runs::sync_run_file(&record);
    simulate_sync_failure(Some((libc::EIO, false)));
    let failed_manifest = write_manifest(&dir, &manifest);
    let failed_text = write_text_atomic(&dir, "recovered.txt", b"y");
    let failed_record = crate::runs::sync_run_file(&record);
    simulate_sync_failure(None);

    assert_eq!(adapted_manifest, Ok(()));
    assert_eq!(adapted_text, Ok(()));
    assert_eq!(adapted_record, Ok(()));
    assert!(failed_manifest.unwrap_err().contains("Failed to sync"));
    assert!(failed_text.unwrap_err().contains("Failed to sync"));
    assert!(failed_record.unwrap_err().contains("Failed to sync"));
    assert_eq!(fs::read(dir.join("recovered.txt")).unwrap(), b"x");
}

/// A real flush of a finished run file must succeed on every platform. Windows
/// refuses `FlushFileBuffers` on a read-only handle with "Access is denied"
/// (os error 5), which the simulated, Unix-only test above cannot catch.
#[test]
fn finished_run_files_flush_on_every_platform() {
    let temp = tempfile::tempdir().unwrap();
    let mut writer = RunWriter::create_in(temp.path(), "real-sync-run").unwrap();
    writer
        .add_text("report.md", "Report", "report", "# Report\n")
        .unwrap();
    let report = writer.dir().join("report.md");

    assert_eq!(crate::runs::sync_run_file(&report), Ok(()));
    assert_eq!(fs::read(&report).unwrap(), b"# Report\n");
}

#[test]
fn rejected_files_are_listed_apart_from_accepted_files() {
    let temp = tempfile::tempdir().unwrap();
    let mut writer = RunWriter::create_in(temp.path(), "rejected-run").unwrap();
    let dir = writer.dir().to_path_buf();
    let rejected = dir.join(crate::pipeline::unit_files::REJECTED_FILES_DIR);
    fs::create_dir_all(rejected.join("step/unit/attempt-01")).unwrap();
    fs::write(rejected.join("step/unit/attempt-01/draft.csv"), "x").unwrap();
    fs::create_dir_all(dir.join("artifacts/by-step/step/unit/files")).unwrap();
    fs::write(dir.join("artifacts/by-step/step/unit/files/final.csv"), "x").unwrap();

    writer.register_unlisted(
        crate::pipeline::unit_files::REJECTED_FILES_DIR,
        "rejected_files",
    );
    writer.register_unlisted("artifacts", "files");

    let group_of = |name: &str| {
        writer
            .artifacts
            .iter()
            .find(|artifact| artifact.rel_path.ends_with(name))
            .map(|artifact| artifact.group.as_str())
    };
    assert_eq!(group_of("draft.csv"), Some("rejected_files"));
    assert_eq!(group_of("final.csv"), Some("files"));
}

#[test]
#[cfg(unix)]
fn unlisted_artifact_scan_removes_fifo_without_opening_it() {
    use std::os::unix::ffi::OsStrExt as _;

    let temp = tempfile::tempdir().unwrap();
    let mut writer = RunWriter::create_in(temp.path(), "fifo-run").unwrap();
    let artifacts = writer.dir().join("artifacts");
    fs::create_dir_all(&artifacts).unwrap();
    let fifo = artifacts.join("blocked.pipe");
    let fifo_c = std::ffi::CString::new(fifo.as_os_str().as_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(fifo_c.as_ptr(), 0o600) }, 0);

    assert_eq!(writer.register_unlisted("artifacts", "files"), 0);
    assert!(!fifo.exists());
}

#[test]
fn unlisted_scan_keeps_a_listed_file_over_the_size_limit() {
    let temp = tempfile::tempdir().unwrap();
    let mut writer = RunWriter::create_in(temp.path(), "listed-large-run").unwrap();
    let report = "x".repeat(60_000_000);
    writer
        .add_text("artifacts/step/report.md", "Report", "report", &report)
        .unwrap();
    let path = writer.dir().join("artifacts/step/report.md");
    // An unlisted file of the same size is still removed.
    let unlisted = writer.dir().join("artifacts/step/runaway.bin");
    fs::write(&unlisted, &report).unwrap();

    assert_eq!(writer.register_unlisted("artifacts", "files"), 0);
    assert_eq!(fs::metadata(&path).unwrap().len(), 60_000_000);
    assert!(!unlisted.exists());
}

#[test]
#[cfg(unix)]
fn unlisted_scan_keeps_a_listed_file_with_a_second_link() {
    let temp = tempfile::tempdir().unwrap();
    let mut writer = RunWriter::create_in(temp.path(), "listed-link-run").unwrap();
    writer
        .add_text("artifacts/step/report.md", "Report", "report", "findings")
        .unwrap();
    let path = writer.dir().join("artifacts/step/report.md");
    let view = temp.path().join("step-view.md");
    fs::hard_link(&path, &view).unwrap();
    let unlisted = writer.dir().join("artifacts/step/linked.md");
    fs::hard_link(&view, &unlisted).unwrap();

    assert_eq!(writer.register_unlisted("artifacts", "files"), 0);
    assert_eq!(fs::read_to_string(&path).unwrap(), "findings");
    assert!(!unlisted.exists());
}

#[test]
fn unlisted_scan_keeps_page_images_after_they_are_compacted() {
    let temp = tempfile::tempdir().unwrap();
    let mut writer = RunWriter::create_in(temp.path(), "compacted-pages-run").unwrap();
    fs::create_dir_all(writer.dir().join("artifacts/pages")).unwrap();
    let page = writer.dir().join("artifacts/pages/page-01.jpg");
    fs::File::create(&page)
        .unwrap()
        .set_len(60_000_000)
        .unwrap();
    writer
        .register_existing("artifacts/pages/page-01.jpg", "Page 1", "pages")
        .unwrap();
    assert_eq!(writer.compact_page_artifacts().unwrap(), 1);

    assert_eq!(writer.register_unlisted("artifacts", "files"), 0);
    assert_eq!(fs::metadata(&page).unwrap().len(), 60_000_000);
}

#[test]
fn captured_tree_registration_keeps_every_file_past_the_model_output_cap() {
    let temp = tempfile::tempdir().unwrap();
    let mut writer = RunWriter::create_in(temp.path(), "captured-run").unwrap();
    let tree = writer.dir().join("source-snapshot/tree");
    fs::create_dir_all(&tree).unwrap();
    for index in 0..501 {
        fs::write(tree.join(format!("{index:04}.tex")), "x").unwrap();
    }
    assert_eq!(
        writer
            .register_captured_tree("source-snapshot", "source")
            .unwrap(),
        501
    );
    assert_eq!(fs::read_dir(&tree).unwrap().count(), 501);
}

#[test]
fn failed_finish_preserves_the_last_valid_manifest_and_captured_document() {
    let temp = tempfile::tempdir().unwrap();
    let mut writer = RunWriter::create_in(temp.path(), "failed-finish-contract").unwrap();
    writer
        .add_text(
            DOCUMENT_TEXT_PATH,
            "Readable document",
            "document",
            "captured paper",
        )
        .unwrap();
    let run_dir = writer.dir().to_path_buf();
    let before = fs::read(run_dir.join("manifest.json")).unwrap();
    let mut meta = RunFinishMeta {
        status: "done".into(),
        ..Default::default()
    };
    meta.variables
        .insert("too-large".into(), "x".repeat(MAX_MANIFEST_BYTES));
    assert!(writer.finish(meta).unwrap_err().contains("safety limit"));
    assert_eq!(fs::read(run_dir.join("manifest.json")).unwrap(), before);
    assert_eq!(
        fs::read_to_string(run_dir.join(DOCUMENT_TEXT_PATH)).unwrap(),
        "captured paper"
    );
    let manifest: RunManifest = serde_json::from_slice(&before).unwrap();
    assert_eq!(manifest.status, "running");
    assert!(!run_dir.join("report.json").exists());
}

#[test]
fn manifest_publication_failure_keeps_existing_destination_and_cleans_staging() {
    let temp = tempfile::tempdir().unwrap();
    let writer = RunWriter::create_in(temp.path(), "publication-failure-contract").unwrap();
    let run_dir = writer.dir().to_path_buf();
    let manifest = writer.current_manifest();
    fs::remove_file(run_dir.join("manifest.json")).unwrap();
    fs::create_dir(run_dir.join("manifest.json")).unwrap();
    fs::write(run_dir.join("manifest.json/existing"), "retain").unwrap();
    let error = write_manifest(&run_dir, &manifest).unwrap_err();
    assert!(error.contains("Failed to publish manifest"), "{error}");
    assert_eq!(
        fs::read_to_string(run_dir.join("manifest.json/existing")).unwrap(),
        "retain"
    );
    assert!(fs::read_dir(&run_dir).unwrap().all(|entry| !entry
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with(".tmp")));
    drop(writer);
    assert_eq!(
        fs::read_to_string(run_dir.join("manifest.json/existing")).unwrap(),
        "retain"
    );
}

#[test]
fn author_note_survives_interruption_and_old_manifests_default_to_none() {
    let temp = tempfile::tempdir().unwrap();
    let note = "Model assumptions\n{var:literal}";
    let mut writer = RunWriter::create_in(temp.path(), "author-note-run").unwrap();
    writer
        .set_pending_meta(RunFinishMeta {
            author_note: Some(note.into()),
            ..Default::default()
        })
        .unwrap();
    crate::pipeline::author_note::save(&mut writer, Some(note)).unwrap();
    drop(writer);
    let run = temp.path().join("author-note-run");
    let text = fs::read_to_string(run.join("manifest.json")).unwrap();
    let manifest: RunManifest = serde_json::from_str(&text).unwrap();
    assert_eq!(manifest.author_note.as_deref(), Some(note));
    assert_eq!(
        fs::read_to_string(run.join("context/author_note.txt")).unwrap(),
        note
    );
    assert!(manifest
        .artifacts
        .iter()
        .any(|artifact| artifact.rel_path == "context/author_note.txt"));
    let mut legacy: serde_json::Value = serde_json::from_str(&text).unwrap();
    legacy.as_object_mut().unwrap().remove("author_note");
    assert!(serde_json::from_value::<RunManifest>(legacy)
        .unwrap()
        .author_note
        .is_none());
}

#[test]
fn a_taken_run_id_is_reported_without_touching_that_run() {
    let temp = tempfile::tempdir().unwrap();
    let existing = temp.path().join("taken");
    fs::create_dir(&existing).unwrap();
    fs::write(existing.join("manifest.json"), "{}").unwrap();
    let error = RunWriter::create_in(temp.path(), "taken").err().unwrap();
    assert!(error.contains("already exists"), "{error}");
    assert_eq!(fs::read(existing.join("manifest.json")).unwrap(), b"{}");
}

/// A run whose first manifest cannot be saved leaves no folder behind and
/// reports why, rather than reading as an id collision.
#[test]
#[cfg(unix)]
fn a_failed_first_manifest_removes_the_new_run_folder() {
    let temp = tempfile::tempdir().unwrap();
    crate::safety::simulate_sync_failure(Some((libc::EIO, false)));
    let created = RunWriter::create_in(temp.path(), "unsaved");
    crate::safety::simulate_sync_failure(None);
    assert!(created.err().unwrap().contains("Failed to sync"));
    assert!(!temp.path().join("unsaved").exists());
}

#[test]
fn qualified_evidence_uses_its_named_input_and_unqualified_duplicates_are_ambiguous() {
    let paper = tempfile::tempdir().unwrap();
    let code = tempfile::tempdir().unwrap();
    let runs = tempfile::tempdir().unwrap();
    let selected = "regress employment policy, vce(cluster state)";
    for (root, text) in [
        (paper.path(), "regress employment placebo"),
        (code.path(), selected),
    ] {
        fs::write(root.join("analysis.do"), text).unwrap();
    }
    let mut writer = RunWriter::create_in(runs.path(), "source-qualified").unwrap();
    let mut products = crate::models::RunProducts {
        findings: Some(crate::models::FindingSet {
            findings: vec![crate::models::Finding {
                evidence: ["code", ""]
                    .into_iter()
                    .map(|input| crate::models::FindingEvidence {
                        evidence_type: "source".into(),
                        quote: selected.into(),
                        line_start: Some(1),
                        source_input: input.into(),
                        source_path: "analysis.do".into(),
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            }],
            ..Default::default()
        }),
        ..Default::default()
    };
    let warnings = writer
        .capture_qualified_evidence(&mut products, &[("", paper.path()), ("code", code.path())]);
    assert!(warnings.iter().any(|w| w.contains("Ambiguous")));
    crate::pipeline::analyzers::quotes::verify_run(
        &mut products,
        None,
        &crate::models::ExtractionResult {
            text: String::new(),
            method: "text".into(),
            source_path: "paper.tex".into(),
            paper_hash: String::new(),
            quality_notes: vec![],
        },
        Some(writer.dir()),
    );
    let evidence = &products.findings.unwrap().findings[0].evidence;
    assert_eq!(evidence[0].verification_status, "verified");
    assert_eq!(evidence[1].verification_status, "not_checkable");
    assert_eq!(
        fs::read_to_string(writer.dir().join(&evidence[0].artifact_path)).unwrap(),
        selected
    );
    assert!(evidence[1].artifact_path.is_empty());
}
