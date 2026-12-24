//! Ask before changes, for the tools here that write to a project's files:
//! `project_edit`, `project_create` and `web_download`. Under that access, each
//! write to the project itself shows what it would write and waits for the
//! researcher. A write to a review copy asks nothing, because its changes are
//! accepted or discarded afterwards, and an automation has nobody to ask.
//! Automatic review does not cover these tools: the provider's reviewer sees
//! its own commands and edits, never a call to a Pipeline tool.
//!
//! The change is checked before it is shown and again as it is written, so a
//! file that changed in between is refused like any other conflict.

use super::{calls::Call, *};
use crate::workbench::{
    chat_approval::Mode,
    host_requests::{self, Answer, Request},
    project::assistant_files::{self, Preview},
    runtime::TurnOrigin,
};
use std::sync::Arc;

pub(crate) const METHOD: &str = "pipeline/fileChange/requestApproval";

/// How many changes one turn may have waiting. A download holds its file in
/// memory until it is answered.
const MAX_WAITING: usize = 8;
const SHOWN_SOURCE_BYTES: usize = 2 * 1024;
/// How long an accepted change waits for its project to be free.
const BUSY_ATTEMPTS: u32 = 100;
const BUSY_PAUSE: std::time::Duration = std::time::Duration::from_millis(100);

const DECLINED: &str = "The researcher declined this change, so nothing was written. Do not make it again in another way. Say what you wanted to change, or ask what they would prefer.";
const WITHDRAWN: &str = "Nothing was written. This call ended before the researcher answered. Do not repeat this change until they send a new message.";
const ACCESS_CHANGED: &str = "Nothing was written. This conversation's access changed before the researcher answered. Make the change again only if it is still needed.";
const FULL: &str = "Nothing was written. Several file changes are already waiting for the researcher. Wait for those answers before changing another file.";

/// Told when saved access settings may have changed, so a waiting change that
/// they no longer ask about is withdrawn.
static SETTINGS: OnceLock<watch::Sender<()>> = OnceLock::new();

fn settings() -> &'static watch::Sender<()> {
    SETTINGS.get_or_init(|| watch::channel(()).0)
}

/// Access was saved for a conversation, a project or as the default.
pub(crate) fn access_saved() {
    settings().send_replace(());
}

/// One write, as the model asked for it.
#[derive(Clone)]
pub(super) enum Change {
    /// `project_edit` or `project_create`, with its arguments.
    Text { tool: String, args: Value },
    Download {
        path: String,
        file: Arc<crate::public_web::Download>,
    },
}

impl Change {
    /// What it would do, or none when the file already says exactly this.
    fn preview(
        &self,
        store: &Store,
        context: &Context,
        turn: &EffectiveHarness,
    ) -> WorkbenchResult<Option<Preview>> {
        let argument = |args: &Value, name: &str| {
            args[name]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| WorkbenchError::invalid(format!("Missing {name}")))
        };
        let (path, expected, bytes) = match self {
            Self::Text { tool, args } => (
                argument(args, "path")?,
                (tool == "project_edit")
                    .then(|| argument(args, "expectedHash"))
                    .transpose()?,
                std::borrow::Cow::Owned(argument(args, "content")?.into_bytes()),
            ),
            Self::Download { path, file } => (
                path.clone(),
                None,
                std::borrow::Cow::Borrowed(file.bytes.as_slice()),
            ),
        };
        assistant_files::preview(
            store,
            &context.session,
            turn,
            &path,
            expected.as_deref(),
            &bytes,
        )
    }

    fn save(
        &self,
        store: &Store,
        context: &Context,
        turn: &EffectiveHarness,
    ) -> WorkbenchResult<Value> {
        let write = |tool: &str, args: &Value| {
            assistant_files::call_as(
                store,
                &context.session,
                Some(turn),
                tool,
                args,
                &context.receipt,
            )
        };
        match self {
            Self::Text { tool, args } => write(tool, args),
            Self::Download { path, file } => {
                use base64::Engine as _;
                let bytes = base64::engine::general_purpose::STANDARD.encode(&file.bytes);
                let mut saved = write("project_artifact", &json!({"path":path,"base64":bytes}))?;
                saved["sourceUrl"] = json!(file.url);
                saved["mime"] = json!(file.mime);
                saved["retrievedAt"] = json!(chrono::Utc::now().to_rfc3339());
                Ok(saved)
            }
        }
    }

    /// The card's record of the change: one file, and as much of it as fits.
    fn shown(&self, preview: Preview) -> Value {
        use crate::workbench::search::prefix;
        let (source, bytes) = match self {
            Self::Text { .. } => (None, None),
            Self::Download { file, .. } => (
                Some(prefix(&file.url, SHOWN_SOURCE_BYTES)),
                Some(file.bytes.len()),
            ),
        };
        let shown = change_text::describe(preview.before.as_deref(), preview.after.as_deref());
        json!({
            "cwd": crate::file_viewer::system_path(&preview.folder).to_string_lossy(),
            "changes": [{
                "path": preview.path,
                "created": preview.before.is_none(),
                "diff": shown.text,
                "notes": shown.notes,
                "source": source,
                "bytes": bytes,
            }],
        })
    }
}

/// The running turn's connection, when someone could answer for a change it
/// makes to the project itself.
fn asking(context: &Context) -> WorkbenchResult<Option<u64>> {
    let turns = crate::workbench::runtime::turns();
    let turn = turns
        .session_for_thread(&context.thread)
        .and_then(|session| turns.get(session))
        .filter(|turn| turn.turn_id.as_deref() == Some(context.turn.as_str()))
        .ok_or_else(|| WorkbenchError::invalid("Conversation stopped or its access changed"))?;
    // A review copy is the researcher's to accept or discard afterwards. A
    // queued message is theirs too, and they are there while it runs.
    let direct = context.access["workingCopy"].is_null();
    let answered = turn
        .owner
        .as_ref()
        .is_some_and(|owner| owner.origin != TurnOrigin::Automation);
    Ok(turn.epoch.filter(|_| direct && answered))
}

/// Whether the conversation asks, by its access as saved now. A change of
/// access counts at once, for the next write as for one that waits.
fn asks_now(store: &Store, context: &Context) -> WorkbenchResult<bool> {
    let overrides = store.session_snapshot(&context.session)?.session.overrides;
    Ok(Mode::chosen(&overrides)? == Some(Mode::Ask))
}

/// Returns once the turn may no longer make the change it is asking about.
async fn access_changed(context: &Context, mut saved: watch::Receiver<()>) {
    // The sender is never dropped, so this ends only with a change that counts.
    while saved.changed().await.is_ok() {
        let context = context.clone();
        let same = run_store(move |store| {
            active(&store, &context)?;
            asks_now(&store, &context)
        })
        .await;
        if !matches!(same, Ok(true)) {
            return;
        }
    }
}

/// Makes one change, asking first where the conversation asks. `events` shows
/// the request; a connection that never asks has none.
pub(super) async fn write(
    context: &Context,
    call: &Call,
    change: Change,
    events: Option<&dyn TurnEvents>,
) -> WorkbenchResult<Value> {
    let mut asked = false;
    if let Some(events) = events {
        if let Some(epoch) = asking(context)? {
            asked = ask(context, call, &change, events, epoch).await?;
        }
    }
    let mut attempts = if asked { BUSY_ATTEMPTS } else { 0 };
    loop {
        let (context, change) = (context.clone(), change.clone());
        let saved = run_store(move |store| {
            let turn = active(&store, &context)?;
            if asked && !asks_now(&store, &context)? {
                return Err(WorkbenchError::invalid(ACCESS_CHANGED));
            }
            change.save(&store, &context, &turn)
        })
        .await;
        match saved {
            // Another save held the project for a moment, such as one accepted
            // just before. Nothing was begun, and the researcher has decided.
            Err(error) if error.transient && attempts > 0 => {
                attempts -= 1;
                tokio::time::sleep(BUSY_PAUSE).await;
            }
            saved => return saved,
        }
    }
}

/// True once the researcher accepts, false when there is nothing to ask about.
async fn ask(
    context: &Context,
    call: &Call,
    change: &Change,
    events: &dyn TurnEvents,
    epoch: u64,
) -> WorkbenchResult<bool> {
    let saved = settings().subscribe();
    let (checked, proposed) = (context.clone(), change.clone());
    let shown = run_store(move |store| {
        let turn = active(&store, &checked)?;
        if !asks_now(&store, &checked)? {
            return Ok(None);
        }
        Ok(proposed
            .preview(&store, &checked, &turn)?
            .map(|preview| proposed.shown(preview)))
    })
    .await?;
    let Some(params) = shown else {
        return Ok(false);
    };
    let event = Request {
        epoch,
        thread: &context.thread,
        turn: &context.turn,
        prefix: "pipeline-file",
        method: METHOD,
        params,
    }
    .event()
    .map_err(WorkbenchError::invalid)?;
    let answer = tokio::select! {
        biased;
        () = call.given_up() => Answer::Withdrawn,
        () = access_changed(context, saved) => {
            return Err(WorkbenchError::invalid(ACCESS_CHANGED));
        }
        answer = host_requests::ask(events, event, MAX_WAITING) => {
            answer.map_err(WorkbenchError::invalid)?
        }
    };
    match answer {
        Answer::Accepted => Ok(true),
        Answer::Declined => Err(WorkbenchError::invalid(DECLINED)),
        Answer::Withdrawn => Err(WorkbenchError::invalid(WITHDRAWN)),
        Answer::Full => Err(WorkbenchError::invalid(FULL)),
    }
}

#[cfg(test)]
pub(crate) mod tests;
