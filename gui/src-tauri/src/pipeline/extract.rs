//! Source extraction adapters and PDF rendering.

use crate::env;
use crate::models::ExtractionResult;
#[cfg(test)]
pub use folder::ingest_folder;

mod core;
mod dispatch;
mod document;
pub(crate) mod exhibits;
mod folder;
mod folder_snapshot;
mod latex;
mod latex_files;
mod main_tex;
mod paddle_structure;
mod pdf;
mod rendering;
pub(crate) mod slides;
mod source_size;
mod staged;

use core::*;
use document::*;
use latex::extract_latex;
#[cfg(test)]
use latex::stage_latex_project;
use paddle_structure::*;
use pdf::*;
#[cfg(test)]
use rendering::rendered_page_limit;

pub use core::MAX_RENDERED_PDF_PAGES;
pub(crate) use core::{compute_hash, ScopedSourceContext};
pub use dispatch::extract;
pub(crate) use dispatch::read_text_document;
pub(crate) use folder::ingest_attached_folder;
pub use folder::{ingest_folder_async, ingest_none};
#[cfg(test)]
pub(crate) use folder_snapshot::FolderOmissions;
pub(crate) use folder_snapshot::{
    folder_omissions, is_code, plan_folder_copy, slow_scan_notice, FOLDER_OMISSIONS_FILE,
    GENERATED_DIRS, MAX_FOLDER_COPY_BYTES, MAX_FOLDER_COPY_FILES, MAX_FOLDER_COPY_FILE_BYTES,
};
pub(crate) use latex::stage_selected_source;
pub(crate) use latex_files::{latex_files, latex_reading_order};
pub(crate) use main_tex::{find_main_tex, select_main_tex, MainTexSearch};
#[allow(unused_imports)]
pub(crate) use paddle_structure::{
    paddle_full_visuals, read_paddle_structure_for_method, read_paddle_structure_json_for_method,
    PaddleStructure, PaddleStructuredBlock, PaddleStructuredPage,
};
pub(crate) use pdf::extract_pdftotext;
pub use rendering::{
    pdf_page_count, render_pdf_page_span, render_pdf_pages, render_retained_pdf_page,
    render_retained_pdf_pages, PreviewSpan,
};
pub(crate) use rendering::{render_pdf_region, render_pdf_regions};
pub(crate) use source_size::source_text_bytes;
#[cfg(test)]
use staged::Resource as CapturedResource;
pub(crate) use staged::{open as open_captured, reference as captured_reference, Captured};

#[cfg(test)]
mod tests;
