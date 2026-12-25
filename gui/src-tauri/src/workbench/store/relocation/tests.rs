use super::*;

#[test]
fn local_references_are_compared_by_path_component() {
    let root = Path::new("/data/workbench");
    assert!(is_local_reference("/data/workbench/blobs/a.txt", root));
    assert!(is_local_reference("/data/workbench/blobs/tree/a.tex", root));
    assert!(is_local_reference("/data/workbench/context/a.txt", root));
    for outside in [
        "/old/workbench/blobs/a.txt",
        "/data/workbench-old/blobs/a.txt",
        "/data/workbench/blobs/../a.txt",
        "/data/workbench/blobs",
        "/data/workbench/jobs/a.txt",
        "workspace://blobs/a.txt",
    ] {
        assert!(!is_local_reference(outside, root), "{outside}");
    }
}

#[test]
fn a_reference_resolves_only_to_the_same_file_under_the_new_folder() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path();
    fs::create_dir_all(root.join("blobs/source-tree-1")).unwrap();
    fs::create_dir(root.join("context")).unwrap();
    fs::write(root.join("blobs/a.txt"), "a").unwrap();
    fs::write(root.join("context/c.txt"), "c").unwrap();
    for (reference, recorded, expected) in [
        ("/old/blobs/a.txt", Some("/old"), Some("blobs/a.txt")),
        ("/old/blobs/a.txt", None, Some("blobs/a.txt")),
        ("/old/context/c.txt", None, Some("context/c.txt")),
        (r"D:\data\blobs\a.txt", None, Some("blobs/a.txt")),
        ("/blobs/old/store/blobs/a.txt", None, Some("blobs/a.txt")),
        (
            "/old/blobs/source-tree-1",
            None,
            Some("blobs/source-tree-1"),
        ),
        ("workspace://blobs/a.txt", None, Some("blobs/a.txt")),
        ("/old/blobs/gone.txt", None, None),
        ("/old/blobs/../blobs/a.txt", None, None),
        ("/old/blobs/x/../a.txt", Some("/old"), None),
        ("/old/a.txt", None, None),
        ("/old/blobs", None, None),
    ] {
        assert_eq!(
            resolve_reference(reference, recorded, root),
            expected.map(|path| root.join(path)),
            "{reference}"
        );
    }
}

#[cfg(unix)]
#[test]
fn a_link_is_not_the_stored_file() {
    let temporary = tempfile::tempdir().unwrap();
    fs::create_dir(temporary.path().join("blobs")).unwrap();
    fs::write(temporary.path().join("outside.txt"), "outside").unwrap();
    std::os::unix::fs::symlink(
        temporary.path().join("outside.txt"),
        temporary.path().join("blobs/a.txt"),
    )
    .unwrap();
    assert!(resolve_reference("/old/blobs/a.txt", None, temporary.path()).is_none());
}

#[test]
fn a_trash_row_must_agree_with_itself_before_it_moves() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path();
    fs::create_dir_all(root.join("trash/t1/blobs")).unwrap();
    fs::write(root.join("trash/t1/blobs/a.txt"), "a").unwrap();
    let good = "/old/trash/t1/blobs/a.txt";
    assert_eq!(
        resolve_trash("t1", "/old/blobs/a.txt", good, root),
        Some((root.join("blobs/a.txt"), root.join("trash/t1/blobs/a.txt")))
    );
    for (id, original, trash) in [
        ("t2", "/old/blobs/a.txt", good),
        ("t1", "/old/blobs/b.txt", good),
        ("t1", "/old/keys/a.txt", "/old/trash/t1/keys/a.txt"),
        ("t1", "/old/blobs/a.txt", "/old/other/t1/blobs/a.txt"),
        ("..", "/old/blobs/a.txt", "/old/trash/../blobs/a.txt"),
        ("t1", "/old/blobs/gone.txt", "/old/trash/t1/blobs/gone.txt"),
    ] {
        assert!(resolve_trash(id, original, trash, root).is_none(), "{id}");
    }
}

#[test]
fn a_backup_names_a_reference_the_same_way_from_any_folder() {
    for reference in [
        "/old/store/blobs/a.txt",
        r"D:\data\blobs\a.txt",
        "workspace://blobs/a.txt",
        "unavailable://blobs/a.txt",
    ] {
        assert_eq!(portable_reference(reference), "workspace://blobs/a.txt");
    }
    for odd in ["/old/blobs/../key", "/old/a.txt", "/old/blobs"] {
        let name = portable_reference(odd);
        assert!(name.starts_with("workspace://blobs/unknown-"), "{name}");
        assert_eq!(name, portable_reference(odd));
    }
}

#[test]
fn a_placeholder_is_never_a_path() {
    let root = Path::new("/data/workbench");
    let reference = left_out_reference("workspace://blobs/a.txt");
    assert_eq!(reference, "unavailable://blobs/a.txt");
    assert!(is_left_out_reference(&reference));
    assert!(!is_local_reference(&reference, root));
    assert_eq!(
        left_out_file(&reference, root),
        Some(root.join("blobs/a.txt"))
    );
    for odd in [
        "unavailable://blobs/",
        "unavailable://blobs/../key",
        "unavailable://elsewhere/a.txt",
        "/data/workbench/blobs/a.txt",
    ] {
        assert!(!is_left_out_reference(odd), "{odd}");
        assert!(left_out_file(odd, root).is_none(), "{odd}");
    }
    let message = require_available("This file", &reference)
        .unwrap_err()
        .message;
    assert!(message.contains("already missing"), "{message}");
    assert!(require_available("This file", "/data/workbench/blobs/a.txt").is_ok());
}

#[test]
fn refused_references_name_a_move_unless_they_traverse() {
    let moved = outside_folder_error("This text", Path::new("/old/blobs/a.txt"), "escaped");
    assert!(
        moved.message.contains("may have moved"),
        "{}",
        moved.message
    );
    let traversal = outside_folder_error("This text", Path::new("/new/blobs/../key"), "escaped");
    assert_eq!(traversal.message, "escaped");
}
