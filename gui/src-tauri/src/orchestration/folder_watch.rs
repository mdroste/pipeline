//! The folder check behind file events.
//!
//! Nothing else would notice a file saved outside Pipeline while its project is
//! not on screen, so the coordinator asks for the folder check of each project
//! that an event schedule or an investigation follows.
use super::Coordinator;
use crate::workbench::project::InventoryScan;
use crate::workbench::store::run_store_phased;
use std::sync::{atomic::Ordering, Arc};

/// How often the watched folders are checked.
const FOLDER_CHECK: std::time::Duration = std::time::Duration::from_secs(30);

/// Checks the watched folders until the coordinator stops.
pub(super) fn watch_folders(coordinator: Arc<Coordinator>) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(FOLDER_CHECK).await;
            if coordinator.stopping.load(Ordering::Acquire) {
                break;
            }
            coordinator.check_watched_folders().await;
        }
    });
}

impl Coordinator {
    /// One check of each watched folder, one after another. A project that is
    /// busy, archived, or on a disk that isn't connected waits for the next one.
    async fn check_watched_folders(&self) {
        let projects = match self.db(|s| s.watched_projects()).await {
            Ok(projects) => projects,
            Err(error) => {
                eprintln!("The schedules that wait for files could not be read: {error}");
                return;
            }
        };
        for project in projects {
            if self.stopping.load(Ordering::Acquire) {
                return;
            }
            let _ = run_store_phased(
                move |store| InventoryScan::watch(store, &project),
                |scan| scan.scan(),
                |store, scan| scan.commit_changes(store),
            )
            .await;
        }
    }
}
