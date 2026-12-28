//! The rows History has already read, so opening it again reads only the runs
//! that changed.
//!
//! A row is kept with the state of the `manifest.json` it came from, and used
//! again only while that file looks the same. Every listing still looks at each
//! run's folder, so a finished, renamed, trashed, restored or copied run shows
//! at once, whoever changed it. Nothing is saved to disk: each start of the app
//! reads every run once, and a row that can't be trusted is read again.
use super::recovery::run_has_resume_files;
use super::{RunManifest, RunSummary};
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

/// Some disks record times to the nearest two seconds, so a file written this
/// recently could change again and still look the same.
const SETTLED: Duration = Duration::from_secs(3);

/// What changes about a file or folder when its contents do.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Stamp {
    len: u64,
    modified: SystemTime,
    #[cfg(unix)]
    unix: (u64, u64, i64, i64),
    #[cfg(not(unix))]
    created: Option<SystemTime>,
}

impl Stamp {
    /// None when the state can't be relied on later.
    fn of(metadata: &std::fs::Metadata) -> Option<Self> {
        let modified = metadata.modified().ok()?;
        // A time in the future says nothing about when it was written.
        if modified.elapsed().ok()? < SETTLED {
            return None;
        }
        #[cfg(unix)]
        let unix = {
            use std::os::unix::fs::MetadataExt as _;
            (
                metadata.dev(),
                metadata.ino(),
                metadata.ctime(),
                metadata.ctime_nsec(),
            )
        };
        Some(Self {
            len: metadata.len(),
            modified,
            #[cfg(unix)]
            unix,
            #[cfg(not(unix))]
            created: metadata.created().ok(),
        })
    }

    pub(super) fn of_file(path: &Path) -> Option<Self> {
        let metadata = std::fs::symlink_metadata(path).ok()?;
        metadata.is_file().then(|| Self::of(&metadata))?
    }
}

/// The run's folder of saved replies, which recovery compares with the
/// manifest.
#[derive(Clone, PartialEq, Eq)]
pub(super) enum Replies {
    Missing,
    Folder(Stamp),
}

impl Replies {
    /// None when the state can't be relied on later.
    pub(super) fn of_run(dir: &Path) -> Option<Self> {
        match std::fs::symlink_metadata(dir.join("artifacts/agent-responses")) {
            Ok(metadata) if metadata.is_dir() => Stamp::of(&metadata).map(Self::Folder),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Some(Self::Missing),
            _ => None,
        }
    }
}

/// One run's row, and what it was read from.
pub(super) struct Listed {
    manifest: Stamp,
    /// The saved replies when recovery last found nothing to do. None when it
    /// hasn't looked, or has to look again.
    recovered: Option<Replies>,
    summary: RunSummary,
    /// For a run that stopped early: its manifest without the artifact index,
    /// to check whether it can still be resumed.
    stopped: Option<RunManifest>,
}

impl Listed {
    pub(super) fn new(
        manifest: Stamp,
        recovered: Option<Replies>,
        summary: &RunSummary,
        read: &RunManifest,
    ) -> Self {
        let stopped = super::recovery::resumable_status(&read.status).then(|| RunManifest {
            artifacts: Vec::new(),
            ..read.clone()
        });
        Self {
            manifest,
            recovered,
            summary: summary.clone(),
            stopped,
        }
    }

    /// The run's row, if its manifest hasn't changed and, when `recover` is
    /// set, recovery would again find nothing to do.
    pub(super) fn row(&self, dir: &Path, found: &Stamp, recover: bool) -> Option<RunSummary> {
        if self.manifest != *found || (recover && !self.still_recovered(dir)) {
            return None;
        }
        let mut summary = self.summary.clone();
        // Its files are looked at each time, because they aren't in the manifest.
        summary.resumable = self
            .stopped
            .as_ref()
            .is_some_and(|manifest| run_has_resume_files(dir, manifest));
        Some(summary)
    }

    fn still_recovered(&self, dir: &Path) -> bool {
        self.recovered.is_some()
            && self.recovered == Replies::of_run(dir)
            // Recovery builds a stopped run's report when it is missing.
            && (self.stopped.is_none()
                || (std::fs::symlink_metadata(dir.join("report.json")).is_ok()
                    && std::fs::symlink_metadata(dir.join("report.md")).is_ok()))
    }
}

pub(super) type Rows = HashMap<OsString, Arc<Listed>>;

/// The rows of the last listing, for the folder it read.
#[derive(Default)]
pub(super) struct Known(Mutex<(PathBuf, Arc<Rows>)>);

impl Known {
    pub(super) fn rows(&self, root: &Path) -> Arc<Rows> {
        let known = self.0.lock().unwrap_or_else(|error| error.into_inner());
        if known.0 == root {
            known.1.clone()
        } else {
            Arc::default()
        }
    }

    /// Replaces the rows, which forgets runs that are gone.
    pub(super) fn keep(&self, root: &Path, rows: Rows) {
        let mut known = self.0.lock().unwrap_or_else(|error| error.into_inner());
        *known = (root.to_path_buf(), Arc::new(rows));
    }
}
