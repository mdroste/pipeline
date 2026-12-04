use super::super::protocol::digest;
use super::*;

#[test]
fn publication_is_complete_idempotent_and_preserves_conflicting_content() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = b"complete immutable contents";
    let path = dir.path().join(digest(bytes));
    publish(&path, bytes).unwrap();
    publish(&path, bytes).unwrap();
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert!(publish(&path, b"conflicting content").is_err());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn simultaneous_identical_publications_leave_one_complete_file() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = vec![42; 256 * 1024];
    let path = dir.path().join(digest(&bytes));
    let barrier = std::sync::Barrier::new(8);
    std::thread::scope(|scope| {
        let mut workers = Vec::new();
        for _ in 0..8 {
            workers.push(scope.spawn(|| {
                barrier.wait();
                publish(&path, &bytes).unwrap();
            }));
        }
        for worker in workers {
            worker.join().unwrap();
        }
    });
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn publication_failure_does_not_remove_existing_entries() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("directory");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("keep"), "original").unwrap();
    assert!(publish(&target, b"replacement").is_err());
    assert_eq!(fs::read_to_string(target.join("keep")).unwrap(), "original");
    assert!(publish(&dir.path().join("missing/file"), b"data").is_err());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn publication_refuses_dangling_symlinks() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("link");
    std::os::unix::fs::symlink("missing", &target).unwrap();
    assert!(publish(&target, b"data").is_err());
    assert!(fs::symlink_metadata(&target)
        .unwrap()
        .file_type()
        .is_symlink());
}
