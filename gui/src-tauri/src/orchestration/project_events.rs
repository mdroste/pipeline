//! What happened in a project, crossing into automations.
//!
//! The conversation side publishes a copy of each event (`ProjectNotice`): a
//! finished build or run, files the folder check found changed, or commits that
//! a fetch or pull the researcher chose brought in. The coordinator takes each
//! notice under its gate and matches it against event schedules in its store,
//! and against the investigations that maintain the project.
//! Publishing never waits and reads nothing back: with no coordinator, or a
//! full queue, the notice is dropped, and none is kept across a restart.
//! `folder_watch` asks for the folder checks.
use super::store::{now, Result, Scope};
use super::triggers::{EventMatch, ProjectNotice, Trigger};
use super::Coordinator;
use serde_json::Value;
use std::sync::{atomic::Ordering, Arc, OnceLock};
use tokio::sync::mpsc;

/// Notices waiting for the coordinator. A burst past this is dropped.
const QUEUE: usize = 256;

static NOTICES: OnceLock<mpsc::Sender<ProjectNotice>> = OnceLock::new();

/// Hands a copy of what happened in a project to automations.
pub fn publish(notice: ProjectNotice) {
    #[cfg(test)]
    PUBLISHED.with_borrow_mut(|published| published.push(notice.clone()));
    if let Some(sender) = NOTICES.get() {
        if let Err(mpsc::error::TrySendError::Full(_)) = sender.try_send(notice) {
            eprintln!("A project event was dropped: automations are not keeping up");
        }
    }
}

#[cfg(test)]
thread_local! {
    /// What this thread published, since no coordinator listens in tests.
    pub(crate) static PUBLISHED: std::cell::RefCell<Vec<ProjectNotice>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Starts listening, then the folder check that publishes some of the notices.
pub(super) fn start(coordinator: Arc<Coordinator>) {
    listen(coordinator.clone());
    super::folder_watch::watch_folders(coordinator);
}

/// Takes notices for the app's one coordinator until it stops.
fn listen(coordinator: Arc<Coordinator>) {
    let (sender, mut receiver) = mpsc::channel(QUEUE);
    if NOTICES.set(sender).is_err() {
        return;
    }
    tokio::spawn(async move {
        while let Some(notice) = receiver.recv().await {
            if coordinator.stopping.load(Ordering::Acquire) {
                break;
            }
            coordinator.take_project_event(notice).await;
        }
    });
}

impl Coordinator {
    pub(super) async fn take_project_event(&self, notice: ProjectNotice) {
        let _gate = self.gate.lock().await;
        let time = now();
        let taken = self
            .db(move |s| {
                let schedules = s.take_project_event(&notice, time);
                let missions = super::missions::take_project_event(&s, &notice);
                Ok((schedules? > 0, missions?))
            })
            .await;
        match taken {
            Ok((schedules, missions)) => {
                for mission in &missions {
                    super::missions::notify(self, mission, &mission.state);
                }
                // Wakes the scheduler, which sleeps until the settle window ends.
                if schedules {
                    self.notify();
                }
            }
            Err(error) => eprintln!("A project event could not be matched: {error}"),
        }
    }
}

/// Refuses an event schedule that could never start: one whose conversation
/// has no project, one waiting for a run profile that is not this project's
/// or is a build's, or one whose named inputs already use `event`.
pub(super) async fn check_trigger(trigger: &Trigger, scope: &Scope, inputs: &Value) -> Result<()> {
    let Trigger::Event { on, .. } = trigger else {
        return Ok(());
    };
    let workspace = scope
        .workspace_id
        .clone()
        .ok_or("Choose a conversation in a project to start when something happens there")?;
    if inputs.get("event").is_some() {
        return Err(
            "Rename the named input “event”: a run started by an event gets what happened under that name"
                .into(),
        );
    }
    if let EventMatch::Run {
        profile_id: Some(profile),
        ..
    } = on
    {
        let profile = profile.clone();
        let found = crate::workbench::store::run_store(move |s| {
            Ok(
                crate::workbench::research::list_execution_profiles(&s, &workspace)?
                    .iter()
                    .any(|p| p.id == profile && !p.is_build),
            )
        })
        .await
        .map_err(|e| e.message)?;
        if !found {
            return Err("Choose a saved run profile from this project".into());
        }
    }
    Ok(())
}

/// `check_trigger` for new timing on a saved schedule.
pub(super) async fn check_new_timing(
    coordinator: &Coordinator,
    id: &str,
    trigger: Option<&Trigger>,
) -> Result<()> {
    let Some(trigger @ Trigger::Event { .. }) = trigger else {
        return Ok(());
    };
    let key = id.to_string();
    let schedule = coordinator
        .db(move |s| {
            s.schedules()?
                .into_iter()
                .find(|v| v.id == key)
                .ok_or_else(|| "Schedule not found".to_string())
        })
        .await?;
    check_trigger(trigger, &schedule.scope, &schedule.inputs).await
}
