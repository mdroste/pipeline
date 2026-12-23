//! A file as it was before its last change, read from Git, beside the copy in
//! the folder now. When the folder's copy has uncommitted changes, the earlier
//! copy is the last commit's; otherwise it is the commit before that. Read-only:
//! nothing is checked out and nothing reaches a remote.

use super::super::files::relative;
use super::super::version_control::Git;
use super::super::{err, files};
use super::super::{root, valid_id};
use super::{head, text};
use crate::workbench::project::map::{self, Grid};
use crate::workbench::store::{Store, WorkbenchResult};
use base64::Engine as _;
use serde::Serialize;
#[cfg(test)]
use std::fs;
use std::io::Read;
use std::path::Path;

/// Copies longer than this are not read: Git's output is capped near it too.
const MAX_BYTES: u64 = 1_900_000;
/// Bytes looked at to tell text from binary content.
const SNIFF: usize = 8_000;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EarlierCommit {
    pub sha: String,
    pub author: String,
    pub date: String,
    pub subject: String,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EarlierCopy {
    pub path: String,
    /// False when the folder is not in a Git repository.
    pub repository: bool,
    /// `text`, `image`, `pdf` or `binary`.
    pub kind: String,
    pub mime: Option<String>,
    /// The commit the earlier copy comes from; none when Git has no earlier copy.
    pub commit: Option<EarlierCommit>,
    /// The folder's copy differs from the last commit.
    pub uncommitted: bool,
    /// Text as it is; anything else in base64.
    pub earlier: Option<String>,
    pub now: Option<String>,
    /// A copy was longer than `MAX_BYTES` and was left unread.
    pub too_large: bool,
    /// The map's own readings of this table, newest first. The first is the
    /// reading the map last made.
    pub readings: Vec<Grid>,
}

fn kind_of(path: &str) -> (&'static str, Option<&'static str>) {
    let lower = path.to_ascii_lowercase();
    let extension = lower
        .rsplit_once('.')
        .map_or("", |(_, extension)| extension);
    match extension {
        "pdf" => ("pdf", Some("application/pdf")),
        "png" => ("image", Some("image/png")),
        "jpg" | "jpeg" => ("image", Some("image/jpeg")),
        "gif" => ("image", Some("image/gif")),
        "webp" => ("image", Some("image/webp")),
        _ => ("text", None),
    }
}

fn binary(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(SNIFF)].contains(&0)
}

fn encode(kind: &str, bytes: &[u8]) -> String {
    if kind == "text" {
        String::from_utf8_lossy(bytes).into_owned()
    } else {
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }
}

fn parse_commit(line: &str) -> Option<EarlierCommit> {
    let mut parts = line.split('\x1f');
    Some(EarlierCommit {
        sha: parts.next()?.trim().to_owned(),
        author: parts.next()?.to_owned(),
        date: parts.next()?.to_owned(),
        subject: parts.next()?.to_owned(),
    })
    .filter(|commit| !commit.sha.is_empty())
}

/// The earlier copy of `path` in `root`, and the copy there now.
pub fn earlier_at(root: &Path, path: &str) -> WorkbenchResult<EarlierCopy> {
    relative(path)?;
    let path = path.replace('\\', "/");
    let (kind, mime) = kind_of(&path);
    let mut copy = EarlierCopy {
        kind: kind.to_owned(),
        mime: mime.map(str::to_owned),
        ..EarlierCopy::default()
    };
    let mut bytes_now = None;
    let safe = files::SafeRoot::open(root)?;
    if let Some((file, stat)) = safe.open_read(&path)? {
        if stat.kind != files::EntryKind::File {
            return Err(crate::workbench::store::WorkbenchError::invalid(
                "Only regular files can be compared",
            ));
        }
        if stat.size > MAX_BYTES {
            copy.too_large = true;
        } else {
            files::ensure_available(&file)?;
            let mut bytes = Vec::new();
            file.take(MAX_BYTES + 1)
                .read_to_end(&mut bytes)
                .map_err(err)?;
            copy.too_large = bytes.len() as u64 > MAX_BYTES;
            if !copy.too_large {
                bytes_now = Some(bytes);
            }
        }
    }
    let bytes_earlier = earlier_bytes(root, &path, &mut copy);
    if copy.kind == "text"
        && [&bytes_now, &bytes_earlier]
            .into_iter()
            .flatten()
            .any(|bytes| binary(bytes))
    {
        copy.kind = "binary".to_owned();
    }
    if copy.kind != "binary" {
        copy.now = bytes_now.map(|bytes| encode(&copy.kind, &bytes));
        copy.earlier = bytes_earlier.map(|bytes| encode(&copy.kind, &bytes));
    }
    copy.path = path;
    Ok(copy)
}

fn earlier_bytes(root: &Path, path: &str, copy: &mut EarlierCopy) -> Option<Vec<u8>> {
    let git = Git::open(root)?;
    let head = head(&git)?;
    copy.repository = true;
    head?;
    let log = git
        .read_text(&[
            "log",
            "-n2",
            "--no-color",
            "--format=%H%x1f%an%x1f%cI%x1f%s",
            "--",
            path,
        ])
        .ok()?;
    let mut commits = log.lines().filter_map(parse_commit);
    copy.uncommitted = git
        .read(&["diff", "--name-only", "HEAD", "--", path])
        .map(|output| !text(output).is_empty())
        .unwrap_or(false);
    let commit = if copy.uncommitted {
        commits.next()
    } else {
        commits.nth(1)
    }?;
    let object = format!("{}:./{path}", commit.sha);
    copy.commit = Some(commit);
    let size: u64 = git
        .read(&["cat-file", "-s", &object])
        .ok()
        .and_then(|output| text(output).parse().ok())?;
    if size > MAX_BYTES {
        copy.too_large = true;
        return None;
    }
    git.read(&["cat-file", "blob", &object]).ok()
}

/// The earlier copy of a project file, with the map's readings of it when it
/// is a table the paper shows.
pub fn earlier(store: &Store, workspace_id: &str, path: &str) -> WorkbenchResult<EarlierCopy> {
    valid_id(workspace_id)?;
    let (folder, inside) = super::super::folders::locate(store, workspace_id, path)?;
    let mut copy = earlier_at(&root(store, &folder)?, &inside)?;
    copy.path = path.replace('\\', "/");
    copy.readings = map::earlier_tables(store, workspace_id, &copy.path);
    Ok(copy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn git(dir: &Path, date: &str, args: &[&str]) {
        let output = Command::new("git")
            .args([
                "-c",
                "init.defaultBranch=main",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .env("GIT_AUTHOR_NAME", "J. Okafor")
            .env("GIT_AUTHOR_EMAIL", "okafor@example.org")
            .env("GIT_COMMITTER_NAME", "J. Okafor")
            .env("GIT_COMMITTER_EMAIL", "okafor@example.org")
            .env("GIT_AUTHOR_DATE", date)
            .env("GIT_COMMITTER_DATE", date)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(output.status.success(), "git {args:?}");
    }

    fn commit(dir: &Path, date: &str, message: &str) {
        git(dir, date, &["add", "."]);
        git(dir, date, &["commit", "-q", "-m", message]);
    }

    #[test]
    fn reads_the_copy_before_the_last_change() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        git(dir, "2026-11-01T10:00:00Z", &["init", "-q"]);
        fs::create_dir(dir.join("out")).unwrap();
        fs::write(dir.join("out/t2.tex"), "a & 0.31 \\\\\n").unwrap();
        fs::write(dir.join("out/fig.png"), [0x89, b'P', b'N', b'G', 0, 1]).unwrap();
        commit(dir, "2026-11-01T10:00:00Z", "First tables");
        fs::write(dir.join("out/t2.tex"), "a & 0.29 \\\\\n").unwrap();
        commit(dir, "2026-11-20T10:00:00Z", "Rerun with new sample");

        // Committed: the earlier copy is the commit before the last.
        let copy = earlier_at(dir, "out/t2.tex").unwrap();
        assert!(copy.repository && !copy.uncommitted);
        assert_eq!(copy.kind, "text");
        assert_eq!(copy.earlier.as_deref(), Some("a & 0.31 \\\\\n"));
        assert_eq!(copy.now.as_deref(), Some("a & 0.29 \\\\\n"));
        assert_eq!(copy.commit.unwrap().subject, "First tables");

        // Uncommitted: the earlier copy is the last commit.
        fs::write(dir.join("out/t2.tex"), "a & 0.27 \\\\\n").unwrap();
        let copy = earlier_at(dir, "out/t2.tex").unwrap();
        assert!(copy.uncommitted);
        assert_eq!(copy.earlier.as_deref(), Some("a & 0.29 \\\\\n"));
        assert_eq!(copy.commit.unwrap().subject, "Rerun with new sample");

        // An image comes back in base64.
        fs::write(dir.join("out/fig.png"), [0x89, b'P', b'N', b'G', 0, 2]).unwrap();
        let copy = earlier_at(dir, "out/fig.png").unwrap();
        assert_eq!(copy.kind, "image");
        assert_eq!(copy.mime.as_deref(), Some("image/png"));
        assert_eq!(copy.earlier.as_deref(), Some("iVBORwAB"));

        // A file Git has only once, unchanged, has no earlier copy.
        git(
            dir,
            "2026-11-21T10:00:00Z",
            &["checkout", "--", "out/fig.png"],
        );
        let copy = earlier_at(dir, "out/fig.png").unwrap();
        assert!(copy.commit.is_none() && copy.earlier.is_none());
        assert!(copy.now.is_some());

        assert!(earlier_at(dir, "../outside.tex").is_err());
    }

    #[test]
    fn earlier_copy_reports_large_files_without_loading_them() {
        let folder = tempfile::tempdir().unwrap();
        fs::File::create(folder.path().join("data.txt"))
            .unwrap()
            .set_len(MAX_BYTES + 1)
            .unwrap();
        let copy = earlier_at(folder.path(), "data.txt").unwrap();
        assert!(copy.too_large && copy.now.is_none());
    }

    #[test]
    fn a_folder_outside_git_has_only_the_copy_now() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("notes.md"), "hello").unwrap();
        let copy = earlier_at(temp.path(), "notes.md").unwrap();
        assert!(!copy.repository);
        assert_eq!(copy.now.as_deref(), Some("hello"));
        assert!(copy.earlier.is_none());
    }
}
