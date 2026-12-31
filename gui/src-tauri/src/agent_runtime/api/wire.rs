//! API request encoding, bounded exchange, and terminal reply decoding.
//! Callers own tools, retries, cancellation, and persistence.
//! Native assistant parts are retained within a turn (including Gemini thought
//! signatures), except Anthropic thinking that `make_room` would invalidate;
//! tool arguments are validated before any host action.
mod exchange;
mod reply;
mod request;
pub(super) mod room;

pub(crate) use super::tool_output::tool_results;
pub(crate) use exchange::{client_for, exchange};
pub(crate) use reply::{parse, Call, Reply};
pub(crate) use request::{append_note, body, initial, limit_output, turn_tools_off};
pub(crate) use room::{encoded, leave_out_oldest_image, make_room, MAX_REQUEST_IMAGES};

pub(crate) const MAX_BODY: usize = 8 * 1024 * 1024;
/// The most one tool may add to a request, as encoded for the turn loop.
pub(crate) const MAX_TOOL_RESULT: usize = MAX_BODY / 2;

/// Reply ceilings for the providers that take one, highest first. These follow
/// the Review default and its fallback; the last is accepted by every model a
/// conversation could already use. OpenAI and local servers send no ceiling, so
/// each model's own maximum applies.
pub(crate) const OUTPUT_LIMITS: [u32; 3] = [32_000, 16_384, 8_192];
pub(crate) const QUICK_OPTIONS_REFUSED: &str =
    "The local model rejected the optional settings for a short reply.";
pub(crate) const OUTPUT_LIMIT_REFUSED: &str = "The model server refused this request because of its reply length limit. Start a new conversation, use less context, or choose another model.";
pub(crate) const LENGTH_LIMIT: &str = "This reply reached the model's length limit. Ask the assistant to continue, or ask for a shorter answer.";
pub(crate) const NO_REPLY: &str = "Model returned no assistant response";

#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) use tests::{client, client_with_silence, request};
