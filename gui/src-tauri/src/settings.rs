//! Persisted settings and compatibility policy, with run-scoped snapshot access.
//! Serialization, model resolution, validation, and locked persistence retain
//! separate owners while the existing settings API remains available here.
//!
//! Which loader to call:
//!
//! | Loader | For |
//! | --- | --- |
//! | `review_run::settings::load` | Code that may run inside a review: its frozen settings there, the saved ones elsewhere. |
//! | `load_persisted` | The saved settings for showing or for a default. A damaged file is set aside and defaults are used. |
//! | `load_persisted_required` | Work that must not go on with defaults. A damaged file or key is an error. |
//! | `load_as_saved` | Changing the whole record and saving it: also an error, and no default is filled in. |
//! | `load_with_warnings` | `load_persisted`, with what was ignored in words. |
//! | `load_with_diagnostics` | The same, with the providers whose key can't be read. |

mod extraction;
mod model_policy;
mod persistence;
mod quarantine;
mod recovery;
mod types;
mod validation;

pub(crate) use extraction::resolve_pdf_extractor_for_parser;
pub use extraction::{
    resolved_paddle_cpu_threads, resolved_paddle_mtmd_batch_tokens,
    resolved_paddle_page_concurrency,
};
pub use persistence::{
    heal_active_profile, load_persisted, load_persisted_required, replace_active_profile_if, save,
    set_active_profile,
};
pub(crate) use persistence::{load_as_saved, save_edits, STORED_SECRET};
pub use recovery::{discard_undecryptable_secret, load_with_diagnostics};
pub use types::{ModelSelection, Settings, StepModels};
pub use validation::sanitize_cli_arg;
pub(crate) use validation::validate_local_base_url;

#[cfg(test)]
mod tests;
