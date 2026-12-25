//! What an investigation or a discovery does to an action it manages: hold it,
//! hurry it, stop it, and say why it waits.
use super::store::{now, Result, Store, TaskRun};
use super::Coordinator;

/// Holds a managed action that is waiting to start or to try again. One that is
/// in progress finishes.
pub(crate) fn pause_child(s: &Store, id: &str) -> Result<()> {
    let mut child = s.get(id)?;
    let busy = child
        .progress
        .receipts
        .values()
        .any(|r| r.state == "running");
    if ["queued", "waiting"].contains(&child.state.as_str()) && !busy {
        child.state = "paused".into();
        child.due_at = None;
        s.save(&mut child, "paused", "Owning automation paused")?;
    }
    Ok(())
}

/// Makes a managed action that is waiting to try again run at the next tick.
/// Returns its name.
pub(crate) fn hurry_child(s: &Store, id: &str) -> Result<String> {
    let mut child = s.get(id)?;
    if child.state != "waiting" || !child.progress.hurry_retries(now()) {
        return Err("This action is no longer waiting to try again".into());
    }
    child.due_at = Some(now());
    s.save(&mut child, "tryNow", "Trying again now")?;
    Ok(child.name)
}

/// What an owner shows once its action changed: why and when the action tries
/// again, or its name while it runs. None when neither changed.
pub(crate) fn child_wait(child: &TaskRun, known: Option<i64>) -> Option<(Option<i64>, String)> {
    let at = child.retry_wait();
    (at != known).then(|| {
        let said = child.reason.clone().filter(|_| at.is_some());
        (at, said.unwrap_or_else(|| child.name.clone()))
    })
}

pub(crate) async fn stop_child(coordinator: &Coordinator, id: &str) -> Result<()> {
    coordinator.stop_children(id);
    let id = id.to_string();
    coordinator
        .db(move |s| {
            let mut run = s.get(&id)?;
            if !["finished", "cancelled", "failed"].contains(&run.state.as_str()) {
                run.state = if run.progress.receipts.values().any(|r| r.state == "running") {
                    "cancelling"
                } else {
                    "cancelled"
                }
                .into();
                run.progress.drop_retries();
                run.due_at = None;
                run.reason = Some("Stopped by the owning automation".into());
                s.write(
                    &mut run,
                    "missionStop",
                    "Owning automation stopped this action",
                )?;
            }
            Ok(())
        })
        .await
}
