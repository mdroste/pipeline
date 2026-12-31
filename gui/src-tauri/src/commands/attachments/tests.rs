//! Optional documents at the review launch boundary.

use super::{add, HashMap, MAX_ATTACHMENTS};
use crate::commands::{validate_named_input_paths, validate_runtime_bindings};
use crate::pipeline::attachments::{key, kind, ordered};

#[test]
fn supplied_context_never_replaces_a_declared_input() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("Context.PDF");
    std::fs::write(&file, "test").unwrap();
    let file = file.to_string_lossy().into_owned();
    let dir = root.path().to_string_lossy().into_owned();
    let mut config = crate::pipeline_config::workflow_template().unwrap().config;
    let mut inputs = HashMap::new();
    add(&mut inputs, vec![dir, file]).unwrap();
    assert_eq!(
        ordered(&inputs),
        [
            ("attachment-01-folder", "folder"),
            ("attachment-02-document", "document")
        ]
    );
    validate_runtime_bindings(&config, &HashMap::new(), &inputs, true).unwrap();
    validate_named_input_paths(&config, &inputs, true).unwrap();
    config
        .extraction
        .extra_inputs
        .push(crate::pipeline_config::InputSlot {
            key: "letter".into(),
            required: true,
            ..Default::default()
        });
    assert!(validate_named_input_paths(&config, &inputs, true)
        .unwrap_err()
        .contains("letter"));
    config.extraction.extra_inputs.clear();
    for step in &mut config.steps {
        step.context.attachments = Some(false);
    }
    assert!(validate_named_input_paths(&config, &inputs, true)
        .unwrap_err()
        .contains("No step"));
}

#[test]
fn unknown_keys_duplicates_and_excess_inputs_are_rejected() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().to_string_lossy().into_owned();
    let mut map = HashMap::new();
    assert!(add(&mut map, vec![path.clone(), path.clone()]).is_err());
    assert!(add(&mut map, vec![path.clone(); MAX_ATTACHMENTS + 1])
        .unwrap_err()
        .contains("12"));
    assert!(add(&mut map, vec!["relative".into()]).is_err());
    assert!(map.is_empty());
    map.insert(key(1, false), path);
    assert!(add(&mut map, vec![]).is_err());
    for invalid in [
        "attachment-1-folder",
        "attachment-00-document",
        "attachment-13-folder",
        "attachment-01-file",
        "attachment-01-folder/..",
    ] {
        assert_eq!(kind(invalid), None);
    }
}

#[cfg(unix)]
#[test]
fn symlinks_are_refused_including_a_swap_after_preview() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("context.md");
    let other = root.path().join("other.md");
    std::fs::write(&file, "one").unwrap();
    std::fs::write(&other, "two").unwrap();
    let mut map = HashMap::new();
    let paths = vec![file.to_string_lossy().into_owned()];
    add(&mut map, paths.clone()).unwrap();
    std::fs::remove_file(&file).unwrap();
    std::os::unix::fs::symlink(other, &file).unwrap();
    assert!(add(&mut HashMap::new(), paths).is_err());
    let config = crate::pipeline_config::workflow_template().unwrap().config;
    assert!(validate_named_input_paths(&config, &map, true).is_err());
}

#[cfg(unix)]
#[test]
fn a_link_to_a_folder_is_refused_with_a_slash_at_its_end_too() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("replication");
    std::fs::create_dir(&folder).unwrap();
    let link = root.path().join("code");
    std::os::unix::fs::symlink(&folder, &link).unwrap();
    for ending in ["", "/", "//", "/."] {
        let path = format!("{}{ending}", link.display());
        let error = add(&mut HashMap::new(), vec![path]).unwrap_err();
        assert!(error.contains("'code'"), "{ending}: {error}");
        let path = format!("{}{ending}", folder.display());
        add(&mut HashMap::new(), vec![path]).unwrap();
    }
}

#[cfg(unix)]
#[test]
fn a_folder_whose_name_ends_in_a_space_can_be_attached() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("Replication code ");
    std::fs::create_dir(&folder).unwrap();
    let mut inputs = HashMap::new();
    add(&mut inputs, vec![folder.to_string_lossy().into_owned()]).unwrap();
    let config = crate::pipeline_config::workflow_template().unwrap().config;
    validate_named_input_paths(&config, &inputs, true).unwrap();
    assert_eq!(
        crate::pipeline::attachments::chosen_path(&inputs, &key(1, true)),
        folder.to_str()
    );
}

#[test]
fn a_text_file_that_cannot_be_read_is_refused_before_the_review_starts() {
    let root = tempfile::tempdir().unwrap();
    let config = crate::pipeline_config::workflow_template().unwrap().config;
    let utf16: &[u8] = b"\xFF\xFEu\0s\0e\0";
    for (name, content, reason) in [
        ("analysis.do", utf16, "UTF-8"),
        ("notes.txt", utf16, "UTF-8"),
        ("empty.py", b" \n".as_slice(), "empty"),
        ("empty.md", b"".as_slice(), "empty"),
    ] {
        let file = root.path().join(name);
        std::fs::write(&file, content).unwrap();
        let mut inputs = HashMap::new();
        add(&mut inputs, vec![file.to_string_lossy().into_owned()]).unwrap();
        let error = validate_named_input_paths(&config, &inputs, true).unwrap_err();
        assert!(error.contains(name) && error.contains(reason), "{error}");
        // Choosing files in New review does not read them yet.
        validate_named_input_paths(&config, &inputs, false).unwrap();
    }
    // An older script is read in its own encoding.
    let file = root.path().join("clean.do");
    std::fs::write(&file, b"* R\xe9sum\xe9 du mod\xe8le\n").unwrap();
    let mut inputs = HashMap::new();
    add(&mut inputs, vec![file.to_string_lossy().into_owned()]).unwrap();
    validate_named_input_paths(&config, &inputs, true).unwrap();
}
