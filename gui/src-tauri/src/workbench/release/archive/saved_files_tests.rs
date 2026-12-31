use super::*;

fn planned(names: &[&str]) -> (Vec<String>, Vec<(String, String)>) {
    let root = Path::new("/store/blobs");
    let paths = names.iter().map(|name| root.join(name)).collect();
    let planned = SavedFiles::plan(root, paths).unwrap();
    (
        planned
            .files
            .iter()
            .map(|file| file.archive_path.clone())
            .collect(),
        planned.refused.into_iter().collect(),
    )
}

#[test]
fn names_that_cannot_travel_are_left_out_of_a_saved_folder_and_nothing_else() {
    let (kept, refused) = planned(&[
        "source-tree-a/main.tex",
        "source-tree-a/refs/Who Pays the Corporate Tax?.pdf",
        "source-tree-a/refs/kept.pdf",
        // A folder is named once, whatever it holds.
        "source-tree-a/aux/main.log",
        "source-tree-a/aux/main.toc",
        // The same names in different letter case, on a volume that has both.
        "source-tree-a/Figure.pdf",
        "source-tree-a/figure.pdf",
        "source-tree-a/Data/a.csv",
        "source-tree-a/data/b.csv",
        "synced/source-tree-b/main.tex",
        "synced/source-tree-b/2:1 match.tex",
    ]);
    assert_eq!(
        kept,
        [
            "blobs/source-tree-a/Data/a.csv",
            "blobs/source-tree-a/Figure.pdf",
            "blobs/source-tree-a/main.tex",
            "blobs/source-tree-a/refs/kept.pdf",
            "blobs/synced/source-tree-b/main.tex",
        ]
    );
    let named = |folder: &str, name: &str| (format!("workspace://blobs/{folder}"), name.into());
    assert_eq!(
        refused,
        [
            named("source-tree-a", "aux (folder)"),
            named("source-tree-a", "data (folder)"),
            named("source-tree-a", "figure.pdf"),
            named("source-tree-a", "refs/Who Pays the Corporate Tax?.pdf"),
            named("synced/source-tree-b", "2:1 match.tex"),
        ]
    );
}

#[test]
fn a_file_saved_on_its_own_travels_under_its_hash_when_its_ending_cannot() {
    let (kept, refused) = planned(&["aa.PDF", "aa.pdf", "bb.csv?", "cc.pdf", "synced/dd.a|b"]);
    assert_eq!(
        kept,
        [
            "blobs/aa.PDF",
            "blobs/aa",
            "blobs/bb",
            "blobs/cc.pdf",
            "blobs/synced/dd",
        ]
    );
    assert!(refused.is_empty());
}

#[test]
fn a_refusal_gives_counts_and_sizes_as_a_researcher_reads_them() {
    assert_eq!(grouped(999), "999");
    assert_eq!(grouped(20_412), "20,412");
    assert_eq!(grouped(1_000_000), "1,000,000");
    assert_eq!(size(0), "0 MB");
    assert_eq!(size(1), "1 MB");
    assert_eq!(size(MAX_ENTRY_BYTES), "512 MB");
    assert_eq!(size(MAX_ARCHIVE_BYTES), "2 GB");
    // Just over a limit never reads as the limit.
    assert_eq!(size(MAX_ARCHIVE_BYTES + 1), "2.1 GB");

    let walk = |bytes: u64, unresolved: bool| Walk {
        in_use: InUse {
            names: HashSet::new(),
            unresolved,
        },
        files: Vec::new(),
        visited: 0,
        count: 3,
        bytes,
        largest: (bytes / 5, String::new()),
    };
    let connection = Connection::open_in_memory().unwrap();
    assert!(walk(MAX_ARCHIVE_BYTES, false)
        .refusal(&connection)
        .unwrap()
        .is_none());
    let over = 2_500 * 1024 * 1024;
    let message = walk(over, false)
        .refusal(&connection)
        .unwrap()
        .unwrap()
        .message;
    assert_eq!(message, "No backup was saved. The saved files your research uses take 2.5 GB and a backup can hold 2 GB, which is 452 MB too much. Files that nothing uses are not counted. To keep a copy another way, quit Pipeline and copy the whole research data folder. Settings → Data and storage → Open current folder shows it.");
    let message = walk(over, true)
        .refusal(&connection)
        .unwrap()
        .unwrap()
        .message;
    assert!(message.contains("counted too"), "{message}");
    assert!(message.contains("Disk use"), "{message}");
}

/// Windows can't hold these names, so only other systems can test them whole.
#[cfg(unix)]
mod on_disk {
    use crate::workbench::project::{read_workspace_file, FileReadRequest};
    use crate::workbench::release::archive::{
        export_archive, import_archive, inspect_archive, ArchiveReport, ExportArchiveRequest,
        ImportArchiveRequest,
    };
    use crate::workbench::research::{
        import_paper, paper_read, ImportPaperRequest, PaperReadRequest, PaperRevision,
    };
    use crate::workbench::store::{CreateWorkspaceRequest, Store, WorkbenchResult};
    use std::fs;
    use std::path::{Path, PathBuf};

    const REFUSED: &str = "refs/Who Pays the Corporate Tax?.pdf";

    struct Fixture {
        temp: tempfile::TempDir,
        store: Store,
        workspace: String,
    }

    fn fixture() -> Fixture {
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path().join("project");
        fs::create_dir(&project).unwrap();
        let store = Store::open_at(&temp.path().join("store")).unwrap();
        let workspace = store
            .create_workspace(CreateWorkspaceRequest {
                name: "Research".into(),
                root: Some(project.to_string_lossy().into_owned()),
                operation_id: "workspace".into(),
            })
            .unwrap()
            .record
            .id;
        Fixture {
            temp,
            store,
            workspace,
        }
    }

    impl Fixture {
        fn folder(&self, name: &str, files: &[(&str, &str)]) -> PathBuf {
            let folder = self.temp.path().join(name);
            for (path, text) in files {
                let path = folder.join(path);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, text).unwrap();
            }
            folder
        }

        fn add(&self, store: &Store, folder: &Path, title: &str) -> PaperRevision {
            import_paper(
                store,
                ImportPaperRequest {
                    workspace_id: self.workspace.clone(),
                    paper_id: None,
                    title: title.into(),
                    role: "manuscript".into(),
                    document_type: None,
                    path: folder.to_string_lossy().into_owned(),
                    operation_id: crate::workbench::release::new_id("import").unwrap(),
                },
            )
            .unwrap()
            .revision
            .unwrap()
        }

        fn export(&self, store: &Store, name: &str) -> (PathBuf, ArchiveReport) {
            let path = self.temp.path().join(name);
            let report = export_archive(store, request(&path)).unwrap();
            (path, report)
        }

        fn restore(&self, archive: &Path, name: &str) -> (Store, ArchiveReport) {
            let store = Store::open_at(&self.temp.path().join(name)).unwrap();
            let report = import_archive(
                &store,
                ImportArchiveRequest {
                    path: archive.to_string_lossy().into_owned(),
                    root_mappings: self
                        .store
                        .workspace(&self.workspace)
                        .unwrap()
                        .root
                        .map(|root| (root, None))
                        .into_iter()
                        .collect(),
                },
            )
            .unwrap();
            (store, report)
        }

        fn open(&self, store: &Store, revision: &str, path: &str) -> WorkbenchResult<String> {
            read_workspace_file(
                store,
                FileReadRequest {
                    workspace_id: self.workspace.clone(),
                    path: path.into(),
                    checkpoint_id: None,
                    revision_id: Some(revision.into()),
                },
            )
            .map(|file| file.text.unwrap_or_default())
        }
    }

    fn request(path: &Path) -> ExportArchiveRequest {
        ExportArchiveRequest {
            path: path.to_string_lossy().into_owned(),
        }
    }

    #[test]
    fn a_folder_document_with_refused_names_backs_up_restores_and_still_opens() {
        let f = fixture();
        let folder = f.folder(
            "paper",
            &[
                ("main.tex", "Output rises with productivity."),
                ("refs/kept.txt", "A reference."),
                (REFUSED, "%PDF"),
                ("aux/main.log", "log"),
            ],
        );
        let revision = f.add(&f.store, &folder, "Wages");
        let (archive, report) = f.export(&f.store, "backup.pwrx");
        // No file is missing; these were left out, and each is named.
        assert!(report.omitted_files.is_empty());
        assert_eq!(report.left_out.len(), 1);
        assert_eq!(
            report.left_out[0].items,
            [
                "Paper “Wages”: aux (folder)".to_string(),
                format!("Paper “Wages”: {REFUSED}"),
            ]
        );
        let inspection = inspect_archive(request(&archive)).unwrap();
        assert_eq!(inspection.omitted_file_count, 0);
        assert!(inspection.portability_note.contains(REFUSED));

        let (restored, report) = f.restore(&archive, "restored");
        assert!(report.omitted_files.is_empty());
        assert!(report.portability_note.contains(REFUSED));
        assert_eq!(
            f.open(&restored, &revision.id, "main.tex").unwrap(),
            "Output rises with productivity."
        );
        assert_eq!(
            f.open(&restored, &revision.id, "refs/kept.txt").unwrap(),
            "A reference."
        );
        let text = paper_read(
            &restored,
            PaperReadRequest {
                workspace_id: f.workspace.clone(),
                revision_id: revision.id.clone(),
                start: None,
                length: None,
            },
        )
        .unwrap();
        assert!(text.text.contains("productivity"));
        let error = f.open(&restored, &revision.id, REFUSED).unwrap_err();
        assert!(error.message.contains("unavailable"), "{}", error.message);
        // The restored store backs up in turn, with nothing more to leave out.
        let (_, next) = f.export(&restored, "next.pwrx");
        assert!(next.left_out.is_empty());

        // Adding the same folder again brings the saved copy back whole.
        let again = f.add(&restored, &folder, "Wages again");
        assert_eq!(again.content_hash, revision.content_hash);
        f.open(&restored, &revision.id, REFUSED).unwrap();
    }

    #[test]
    fn a_folder_document_left_with_no_file_is_unavailable_until_its_folder_is_added_again() {
        let f = fixture();
        let whole = f.add(&f.store, &f.folder("whole", &[("a.tex", "Kept.")]), "Whole");
        let folder = f.folder("lost", &[("a?.tex", "Lost.")]);
        let lost = f.add(&f.store, &folder, "Lost");
        let (archive, report) = f.export(&f.store, "backup.pwrx");
        // No document that still opens is among them, so none is promised to.
        assert_eq!(report.left_out.len(), 1);
        assert_eq!(report.left_out[0].items, ["Paper “Lost”: a?.tex"]);
        assert!(report.left_out[0].reason.contains("unavailable"));
        assert!(!report.left_out[0].reason.contains("still opens"));
        let (restored, report) = f.restore(&archive, "restored");
        assert_eq!(report.omitted_files, ["Paper “Lost”"]);
        assert_eq!(f.open(&restored, &whole.id, "a.tex").unwrap(), "Kept.");
        assert!(f.open(&restored, &lost.id, "a?.tex").is_err());

        let again = f.add(&restored, &folder, "Lost again");
        for revision in [&lost, &again] {
            assert_eq!(f.open(&restored, &revision.id, "a?.tex").unwrap(), "Lost.");
        }
    }

    /// Sync keeps a document's folder under another name, where adding the
    /// folder again saves nothing.
    #[test]
    fn a_synced_folder_document_is_complete_again_once_its_folder_is_added() {
        let f = fixture();
        let folder = f.folder("paper", &[("main.tex", "Kept."), (REFUSED, "%PDF")]);
        let revision = f.add(&f.store, &folder, "Wages");
        let connection = f.store.connection().unwrap();
        let saved: String = connection
            .query_row("SELECT storage_reference FROM artifacts", [], |row| {
                row.get(0)
            })
            .unwrap();
        let synced = f.store.root_path().join("blobs/synced");
        fs::create_dir_all(&synced).unwrap();
        let synced = synced.join(format!("source-tree-{}", "b".repeat(64)));
        fs::rename(&saved, &synced).unwrap();
        connection
            .execute(
                "UPDATE artifacts SET storage_reference=?1",
                [synced.to_string_lossy()],
            )
            .unwrap();
        drop(connection);
        let reference = |store: &Store| -> String {
            store
                .connection()
                .unwrap()
                .query_row("SELECT storage_reference FROM artifacts", [], |row| {
                    row.get(0)
                })
                .unwrap()
        };
        // A copy that has every file stays where it is.
        f.add(&f.store, &folder, "Wages");
        assert_eq!(reference(&f.store), synced.to_string_lossy());

        let (archive, report) = f.export(&f.store, "backup.pwrx");
        assert_eq!(
            report.left_out[0].items,
            [format!("Paper “Wages”: {REFUSED}")]
        );
        let (restored, _) = f.restore(&archive, "restored");
        assert!(f.open(&restored, &revision.id, REFUSED).is_err());
        f.add(&restored, &folder, "Wages once more");
        f.open(&restored, &revision.id, REFUSED).unwrap();
        assert_eq!(
            f.open(&restored, &revision.id, "main.tex").unwrap(),
            "Kept."
        );
    }

    #[test]
    fn a_saved_output_with_a_refused_ending_comes_back_whole() {
        let f = fixture();
        let hash = "a".repeat(64);
        let blobs = f.store.root_path().join("blobs");
        let stored = blobs.join(format!("{hash}.csv?"));
        fs::write(&stored, "estimate,1").unwrap();
        f.store
            .connection()
            .unwrap()
            .execute(
                "INSERT INTO artifacts(id,workspace_id,content_hash,media_kind,size_bytes,origin,storage_reference,original_path,created_at) VALUES('output',?1,?2,'csv?',10,'research_execution',?3,'/work/table.csv?','now')",
                rusqlite::params![f.workspace, hash, stored.to_string_lossy()],
            )
            .unwrap();
        let (archive, report) = f.export(&f.store, "backup.pwrx");
        assert!(report.left_out.is_empty());
        let (restored, _) = f.restore(&archive, "restored");
        let reference: String = restored
            .connection()
            .unwrap()
            .query_row(
                "SELECT storage_reference FROM artifacts WHERE id='output'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(fs::read_to_string(reference).unwrap(), "estimate,1");
    }
}
