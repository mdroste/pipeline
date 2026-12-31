//! Immutable bounded input snapshots and verified artifact paths.
use super::execute::{resolve, starting, ActionCx};
use super::{atomic_json, working_folder};
use crate::orchestration::definition::Binding;
use crate::orchestration::store::{err, hash, Result, Scope, Store};
use crate::workbench::store::{is_copy, root_identity};
use crate::workbench::tasks::delivery::DeliveryFile;
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
};
const MAX_BYTES: u64 = 64 * 1024 * 1024;

fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', '\0'])
        && !(cfg!(windows) && name.contains(':'))
}

/// Why a snapshot failed, for callers that hold a model to what it asked for.
pub enum SnapshotFailure {
    /// What was asked for can't be captured: it is missing, unsuitable or too large.
    Input(String),
    /// Pipeline could not read or save it.
    Host(String),
}

impl From<SnapshotFailure> for String {
    fn from(failure: SnapshotFailure) -> Self {
        match failure {
            SnapshotFailure::Input(error) | SnapshotFailure::Host(error) => error,
        }
    }
}

pub fn snapshot(store: &Store, scope: &Scope, input: Value, filename: &str) -> Result<Value> {
    capture(store, scope, input, filename).map_err(String::from)
}

/// A step's saved version. A LaTeX paper is saved with the files it reads that
/// are inside the conversation's folder, each in its own place, so a Review of
/// the version sees the whole paper and a change to any of them is a change.
pub fn save_version(store: &Store, scope: &Scope, input: Value, filename: &str) -> Result<Value> {
    if let Some(paper) = latex_paper(scope, &input) {
        if let Some(version) = save_latex(store, scope, &paper, filename)? {
            return Ok(version);
        }
    }
    snapshot(store, scope, input, filename)
}

/// The `.tex` file an input names inside the conversation's folder. Anything
/// else, a missing file included, is left to `capture` to take or refuse.
fn latex_paper(scope: &Scope, input: &Value) -> Option<PathBuf> {
    let root = Path::new(scope.runtime_root.as_ref()?)
        .canonicalize()
        .ok()?;
    let paper = root
        .join(input.get("path")?.as_str()?)
        .canonicalize()
        .ok()?;
    let tex = paper
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("tex"));
    (tex && paper.is_file() && paper.starts_with(&root)).then_some(paper)
}

/// The paper with its files as one folder, or None when it stands alone.
fn save_latex(store: &Store, scope: &Scope, paper: &Path, filename: &str) -> Result<Option<Value>> {
    let root = bound_root(store, scope)?.canonicalize().map_err(err)?;
    let files: Vec<_> = crate::pipeline::extract::latex_files(paper)?
        .into_iter()
        .filter(|(file, _)| file.starts_with(&root))
        .collect();
    // The files keep their places under the deepest folder that holds them all.
    let mut base = paper.parent().ok_or("This file has no folder")?;
    while !files.iter().all(|(file, _)| file.starts_with(base)) {
        base = base.parent().ok_or("This paper's files share no folder")?;
    }
    let name = |file: &Path| -> Result<String> {
        let relative = file.strip_prefix(base).map_err(err)?;
        Ok(relative.to_string_lossy().replace('\\', "/"))
    };
    let main = name(paper)?;
    let mut tree = Vec::new();
    for (file, bytes) in files {
        let name = name(&file)?;
        if !crate::workbench::project::left_out_of_captures(&name) {
            tree.push((name, bytes));
        }
    }
    if tree.len() < 2 || !tree.iter().any(|(name, _)| *name == main) {
        return Ok(None);
    }
    if tree
        .iter()
        .map(|(_, bytes)| bytes.len() as u64)
        .sum::<u64>()
        > MAX_BYTES
    {
        return Err("This paper and the files it reads exceed 64 MB".into());
    }
    tree.sort_by(|a, b| a.0.cmp(&b.0));
    let stem = Path::new(filename).file_stem().map_or_else(
        || "paper".into(),
        |stem| stem.to_string_lossy().into_owned(),
    );
    let mut result = snapshot_tree(store, tree)?;
    result["filename"] = json!(stem);
    result["main"] = json!(main);
    Ok(Some(result))
}

/// The conversation's folder, still the one the automation was prepared for. The
/// scope comes from `working_folder`, which checked the saved identity and put in
/// the one the folder has now, or is that of a research role, whose folder is in
/// the research data folder beside this store.
fn bound_root<'a>(
    store: &Store,
    scope: &'a Scope,
) -> std::result::Result<&'a Path, SnapshotFailure> {
    use SnapshotFailure::Host;
    let root = scope
        .runtime_root
        .as_ref()
        .ok_or_else(|| Host("File snapshots need a bound Workspace folder".into()))?;
    let root = Path::new(root);
    let saved = scope.root_identity.as_deref().unwrap_or_default();
    let same = if store
        .root
        .parent()
        .is_some_and(|data| root.starts_with(data))
    {
        is_copy(&store.root, saved, root)
    } else {
        root_identity(root).map(|identity| identity == saved)
    };
    if !same.map_err(|e| Host(e.message))? {
        return Err(Host(
            "The folder this automation works in was replaced since it was prepared".into(),
        ));
    }
    Ok(root)
}

/// What a Review reads from a saved version, and how it should read it. A
/// folder that holds a LaTeX paper is read as one, whatever the step says.
pub fn review_input(
    store: &Store,
    artifact: &Value,
    interpretation: &str,
) -> Result<(String, String)> {
    let path = artifact_path(store, artifact)?;
    let folder = Path::new(&path);
    if let Some(main) = artifact["main"].as_str() {
        let main = main
            .split('/')
            .fold(folder.to_path_buf(), |at, part| at.join(part))
            .canonicalize()
            .map_err(err)?;
        if !main.starts_with(folder) || !main.is_file() {
            return Err("The saved paper is missing its main file".into());
        }
        return Ok((main.to_string_lossy().into_owned(), "document".into()));
    }
    if interpretation != "document" || !folder.is_dir() {
        return Ok((path, interpretation.into()));
    }
    let paper = crate::pipeline::extract::select_main_tex(folder).chosen()?;
    let read_as = if paper.is_some() {
        "latex_project"
    } else {
        "source_tree"
    };
    Ok((path, read_as.into()))
}

pub fn capture(
    store: &Store,
    scope: &Scope,
    input: Value,
    filename: &str,
) -> std::result::Result<Value, SnapshotFailure> {
    use SnapshotFailure::{Host, Input};
    if !plain_name(filename) {
        return Err(Input("Snapshot requires a plain filename".into()));
    }
    let bytes = if let Some(path) = input.get("path").and_then(Value::as_str) {
        let root = bound_root(store, scope)?;
        let selected = root.join(path);
        if !selected.exists() {
            return Err(Input(format!("Listed file {path} does not exist")));
        }
        let files =
            crate::workbench::project::task_capture(root, &selected).map_err(|e| {
                match e.code.as_str() {
                    "invalid_input" => Input(e.message),
                    _ => Host(e.message),
                }
            })?;
        if selected.is_dir() {
            if files.is_empty() {
                return Err(Input("Snapshot folder is empty".into()));
            }
            return snapshot_tree(store, files).map_err(Host);
        }
        files
            .into_iter()
            .next()
            .ok_or_else(|| Input("Snapshot is empty".into()))?
            .1
    } else if let Some(text) = input.as_str() {
        text.as_bytes().to_vec()
    } else {
        return Err(Input(
            "Snapshot input must be text or a scoped file path".into(),
        ));
    };
    if bytes.len() > 64 * 1024 * 1024 {
        return Err(Input("Snapshot exceeds 64 MiB".into()));
    }
    let digest = crate::sha256::hex(&bytes);
    let dir = store.root.join("blobs").join(&digest);
    let path = dir.join(filename);
    crate::orchestration::durable::publish(&path, &bytes).map_err(Host)?;
    Ok(json!({"kind":"artifact","path":path,"hash":digest,"filename":filename,"bytes":bytes.len()}))
}

/// A locator is only a hint for old consumers. All reads resolve the digest in
/// the active library, including when the former library still exists.
enum Contents {
    File(Vec<u8>),
    Tree(Vec<(String, Vec<u8>)>),
}

fn verified(store: &Store, value: &Value) -> Result<(PathBuf, Contents)> {
    let digest = value["hash"].as_str().ok_or("Missing artifact digest")?;
    let name = value["filename"]
        .as_str()
        .ok_or("Missing artifact filename")?;
    if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) || !plain_name(name) {
        return Err("Invalid artifact identity".into());
    }
    let root = store.root.canonicalize().map_err(err)?.join("blobs");
    let path = match value["kind"].as_str() {
        Some("artifactTree") => root.join(format!("tree-{digest}")),
        Some("artifact") => root.join(digest).join(name),
        _ => return Err("Expected an immutable snapshot".into()),
    };
    // A legacy path may belong to an old OS or drive. Only the canonical
    // blob-store suffix identifies a reference, never an arbitrary host path.
    if let Some(hint) = value["path"].as_str() {
        let suffix = if value["kind"] == "artifactTree" {
            format!("/blobs/tree-{digest}")
        } else {
            format!("/blobs/{digest}/{name}")
        };
        if !hint.replace('\\', "/").ends_with(&suffix) {
            return Err("Invalid snapshot locator".into());
        }
    }
    // Equality also rejects a directory or file symlink, including a redirected blob root.
    if path.canonicalize().map_err(err)? != path {
        return Err("Snapshot resolves outside its recorded location".into());
    }
    if value["kind"] == "artifactTree" {
        let files = crate::workbench::project::task_capture(&path, &path).map_err(|e| e.message)?;
        if hash(&tree_manifest(&files))? != digest {
            return Err("Snapshot tree changed after capture".into());
        }
        return Ok((path, Contents::Tree(files)));
    }
    let mut bytes = Vec::new();
    crate::safety::open_regular_file(&path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(err)?;
    if bytes.len() as u64 > MAX_BYTES || crate::sha256::hex(&bytes) != digest {
        return Err("Snapshot is missing or changed after capture".into());
    }
    Ok((path, Contents::File(bytes)))
}

pub fn artifact_path(store: &Store, value: &Value) -> Result<String> {
    Ok(verified(store, value)?.0.to_string_lossy().into_owned())
}

/// Package exactly the bytes verified above, including every member of a tree.
pub(in crate::orchestration) fn export_file(store: &Store, value: &Value) -> Result<DeliveryFile> {
    let (_, contents) = verified(store, value)?;
    let filename = value["filename"]
        .as_str()
        .ok_or("Missing artifact filename")?;
    match contents {
        Contents::File(bytes) => Ok(DeliveryFile {
            name: filename.into(),
            bytes,
        }),
        Contents::Tree(files) => {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            let options = zip::write::SimpleFileOptions::default()
                .last_modified_time(zip::DateTime::default());
            for (name, bytes) in files {
                zip.start_file(name, options).map_err(err)?;
                zip.write_all(&bytes).map_err(err)?;
            }
            Ok(DeliveryFile {
                name: format!("{filename}.zip"),
                bytes: zip.finish().map_err(err)?.into_inner(),
            })
        }
    }
}

fn tree_manifest(files: &[(String, Vec<u8>)]) -> Value {
    json!(files.iter().map(|(path,bytes)|json!({"path":path,"hash":crate::sha256::hex(bytes),"bytes":bytes.len()})).collect::<Vec<_>>())
}

fn snapshot_tree(store: &Store, files: Vec<(String, Vec<u8>)>) -> Result<Value> {
    let manifest = tree_manifest(&files);
    let digest = hash(&manifest)?;
    let root = store.root.join("blobs");
    crate::orchestration::durable::create_directories(&root)?;
    let destination = root.join(format!("tree-{digest}"));
    let result = json!({"kind":"artifactTree","path":destination,"hash":digest,"manifest":manifest,"filename":"paper-project","bytes":files.iter().map(|(_,b)|b.len()).sum::<usize>()});
    if !destination.exists() {
        let temp = tempfile::tempdir_in(&root).map_err(err)?;
        for (name, bytes) in &files {
            let path = temp.path().join(name);
            crate::orchestration::durable::publish(&path, bytes)?;
        }
        match crate::orchestration::durable::rename(temp.path(), &destination) {
            Ok(()) => return Ok(result),
            Err(e) if !destination.exists() => return Err(e),
            Err(_) => {}
        }
    }
    // A racing publisher or a previous capture owns the destination.
    verified(store, &result)?;
    crate::orchestration::durable::sync_directory(&root)?;
    Ok(result)
}

/// Saves a version of a file or value, or the researcher's corrected one.
pub(super) async fn save(
    cx: &ActionCx<'_>,
    input: &Binding,
    filename: &str,
    require_change: bool,
) -> Result<Value> {
    let ActionCx {
        store,
        run,
        ready,
        journal,
        ..
    } = *cx;

    let replacement = run
        .progress
        .corrected_snapshots
        .get(&ready.address)
        .cloned();
    let value = resolve(input, run, ready)?;
    let local = store.clone();
    let filename = filename.to_string();
    cx.mark()?;
    let (scope, value) = working_folder(&run.scope, value, starting(run)).await?;
    let result = tokio::task::spawn_blocking(move || {
        if let Some(corrected) = replacement {
            artifact_path(&local, &corrected)?;
            Ok(corrected)
        } else {
            save_version(&local, &scope, value, &filename)
        }
    })
    .await
    .map_err(err)??;
    if require_change
        && run.progress.outputs.as_object().is_some_and(|o| {
            o.values()
                .any(|v| v.get("hash").is_some() && v["hash"] == result["hash"])
        })
    {
        return Err(
            "The revised artifact is unchanged. Inspect the revision before retrying.".into(),
        );
    }
    atomic_json(&journal.snapshot(), &result)?;
    Ok(result)
}

#[cfg(test)]
mod tree_tests {
    use super::*;
    #[test]
    fn concurrent_folder_capture_reuses_verified_tree() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::open(temp.path()).unwrap();
        let barrier = std::sync::Barrier::new(4);
        let results = std::thread::scope(|threads| {
            let handles = (0..4)
                .map(|_| {
                    threads.spawn(|| {
                        let files = (0..30)
                            .map(|index| (format!("{index:02}.txt"), vec![42; 65536]))
                            .collect();
                        barrier.wait();
                        snapshot_tree(&store, files).unwrap()
                    })
                })
                .collect::<Vec<_>>();
            handles
                .into_iter()
                .map(|h| h.join().unwrap())
                .collect::<Vec<_>>()
        });
        assert!(results.iter().all(|v| v == &results[0]));
        let path = artifact_path(&store, &results[0]).unwrap();
        std::fs::write(Path::new(&path).join("00.txt"), "changed").unwrap();
        assert!(snapshot_tree(
            &store,
            (0..30)
                .map(|index| (format!("{index:02}.txt"), vec![42; 65536]))
                .collect()
        )
        .is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_research_role_keeps_its_folder_when_the_data_drive_is_connected_again() {
        use crate::workbench::store::test_drive::TestDrive;
        let drive = TestDrive::new("uuid:a");
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().canonicalize().unwrap();
        let store = Store::open(&data.join("orchestration")).unwrap();
        let role = data.join("workbench/discovery/role");
        std::fs::create_dir_all(&role).unwrap();
        std::fs::write(role.join("note.md"), "finding").unwrap();
        let scope = Scope {
            runtime_root: Some(role.to_string_lossy().into_owned()),
            root_identity: Some(root_identity(&role).unwrap()),
            ..Scope::default()
        };
        let save = || snapshot(&store, &scope, json!({"path":"note.md"}), "note.md");
        drive.connect_again();
        save().unwrap();
        std::fs::rename(&role, data.join("earlier")).unwrap();
        std::fs::create_dir(&role).unwrap();
        std::fs::write(role.join("note.md"), "finding").unwrap();
        assert!(save().unwrap_err().contains("was replaced"));
    }
}
