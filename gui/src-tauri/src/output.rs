//! Report contracts, Markdown normalization, rendering, and export formats.

mod artifact_contract;
pub mod formats;
mod markdown;
mod quality;
mod render;
mod structured;
mod summary;

pub use artifact_contract::{
    extract_text_artifact, structured_output_format, text_artifact_output_format,
    text_artifact_schema,
};
pub use markdown::{clean_export_markdown, normalize_math_delimiters, strip_to_report};
pub(crate) use markdown::{fence_marker, report_body};
#[cfg(test)]
pub(crate) use quality::is_informational_extraction_note;
pub use quality::{build_report_quality, review_is_complete, status_label, status_notes};
pub(crate) use quality::{
    describe_orientation, BLANK_PAGES_NOTE, MAIN_TEX_FILE_NOTE, WITHHELD_IMAGE_TEXT_NOTE,
};
pub(crate) use render::capitalize;
pub use render::render_markdown;
pub(crate) use render::render_recovered_markdown;
pub(crate) use structured::render_structured;
#[cfg(test)]
pub(crate) use summary::estimate_cost;
pub use summary::{api_cost_of, model_price};
pub(crate) use summary::{cached_input_price, estimate_request_cost};

#[cfg(test)]
mod tests;
