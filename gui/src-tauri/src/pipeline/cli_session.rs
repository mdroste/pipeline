//! What the two command-line adapters share about a warmed session: how its
//! slot records a failure, what the warm-up says, and how a command is logged.
//! Each adapter decides for itself which failures it remembers and when a
//! failed shared call is worth a self-contained one.

use crate::pipeline::context_cache::PreparedContext;

const UNAVAILABLE_PREFIX: &str = "unavailable:";

/// A slot that an earlier unit has settled.
pub(super) enum Base {
    /// The session to fork.
    Ready(String),
    /// Why this command line cannot share a session.
    Unavailable(String),
}

/// Reads a slot. `None` means that no unit has warmed the session yet.
pub(super) fn read(slot: &Option<String>) -> Option<Base> {
    slot.as_ref()
        .map(|id| match id.strip_prefix(UNAVAILABLE_PREFIX) {
            Some(reason) => Base::Unavailable(reason.to_string()),
            None => Base::Ready(id.clone()),
        })
}

/// Stops the remaining units of a run from trying the shared session.
pub(super) fn mark_unavailable(slot: &mut Option<String>, error: &str) {
    *slot = Some(format!("{UNAVAILABLE_PREFIX}{error}"));
}

/// The prompt that loads the shared context into a session.
pub(super) fn primer(context: &PreparedContext) -> String {
    format!(
        "{}\n\nReply with exactly: Context prepared.",
        context.content()
    )
}

/// A command line for the log, with each long argument cut short.
pub(super) fn display_args(args: &[String]) -> String {
    args.iter()
        .map(|arg| {
            if arg.len() > 80 {
                format!("{}...", arg.chars().take(80).collect::<String>())
            } else {
                arg.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
