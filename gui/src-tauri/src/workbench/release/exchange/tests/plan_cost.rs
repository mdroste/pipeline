//! Planning an import reads the target project once, not once per package
//! object, and the import reads no local object while it holds the write lock
//! unless something was saved after planning.
use super::super::selection::index_builds;
use super::*;
use crate::workbench::store::connection_opens;

#[test]
fn a_round_trip_reads_the_project_once_and_keeps_conflict_values_whole() {
    let (temp, store, ws, root) = fixture();
    let (_task, _anchor, note) = populate(&store, &ws, &root);
    bulk_sources(&store, &ws, 200);
    let path = temp.path().join("round-trip.pwex");
    export_to(
        &store,
        &ws,
        &path,
        ExchangeSelection {
            include_sources: true,
            ..selection()
        },
    );
    let home = ExchangeTarget::ExistingWorkspace {
        workspace_id: ws.clone(),
    };

    let (builds, opens) = (index_builds(), connection_opens());
    let preview = preview_import(&store, &path.to_string_lossy(), &home).unwrap();
    let objects = preview.decisions.len();
    assert!(objects > 200);
    assert_eq!(preview.identical, objects);
    assert_eq!(index_builds() - builds, 1);
    let opened = connection_opens() - opens;
    assert!(
        opened <= 3 * objects,
        "{opened} opens for {objects} objects"
    );

    // A local edit to the paper and the note makes two conflicts.
    let current = research::list_notes(&store, &ws, true)
        .unwrap()
        .into_iter()
        .find(|n| n.id == note)
        .unwrap();
    research::update_note(
        &store,
        research::UpdateNoteRequest {
            note_id: note,
            expected_revision: current.revision,
            body: Some("Use percent".into()),
            state: None,
            pinned: None,
            operation_id: "edit".into(),
        },
    )
    .unwrap();
    store
        .connection()
        .unwrap()
        .execute(
            "UPDATE papers SET title='Edited here' WHERE workspace_id=?1",
            [&ws],
        )
        .unwrap();
    let builds = index_builds();
    assert_eq!(import_into(&store, &path, &ws, "import-1").conflicts, 2);
    assert_eq!(index_builds() - builds, 1);
    let conflicts = list_conflicts(&store, &ws).unwrap();
    let paper = conflicts.iter().find(|c| c.object_kind == "paper").unwrap();
    assert_eq!(paper.local["title"], "Edited here");
    // The recorded local value names its text as a package does, never by
    // its private path.
    let text = paper.local["revisions"][0]["textReference"]
        .as_str()
        .unwrap();
    assert!(text.starts_with("blobs/"), "{text}");

    // Keeping both local copies is remembered against the same values.
    for conflict in &conflicts {
        resolve_conflict(&store, &ws, &conflict.id, false).unwrap();
    }
    assert_eq!(import_into(&store, &path, &ws, "import-2").conflicts, 0);
}
