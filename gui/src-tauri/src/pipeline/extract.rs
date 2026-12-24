//! Source extraction adapters and PDF rendering.

use crate::env;
use crate::models::ExtractionResult;
use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command as StdCommand;
use std::sync::LazyLock;

mod core;
mod dispatch;
mod document;
pub(crate) mod exhibits;
mod folder;
mod folder_snapshot;
mod latex;
mod latex_files;
mod latex_floats;
mod main_tex;
mod pdf;
mod rendering;
pub(crate) mod slides;
mod source_size;
mod staged;
mod structured;

use core::*;
use document::*;
use latex::*;
use pdf::*;
#[cfg(test)]
use rendering::rendered_page_limit;
use structured::*;

pub use core::MAX_RENDERED_PDF_PAGES;
pub(crate) use core::{compute_hash, ScopedSourceContext};
pub use dispatch::extract;
pub use folder::{effective_input_mode, ingest_folder, ingest_folder_async, ingest_none};
#[cfg(test)]
pub(crate) use folder_snapshot::FolderOmissions;
pub(crate) use folder_snapshot::{
    folder_omissions, plan_folder_copy, slow_scan_notice, FOLDER_OMISSIONS_FILE, GENERATED_DIRS,
    MAX_FOLDER_COPY_BYTES, MAX_FOLDER_COPY_FILES, MAX_FOLDER_COPY_FILE_BYTES,
};
pub(crate) use latex::{
    bibliography_targets, latex_without_comments, stage_selected_source, tex_file_name,
    TEX_GRAPHICS_PATTERN,
};
pub(crate) use latex_files::{latex_files, latex_reading_order};
pub(crate) use latex_floats::{braced, latex_floats};
pub(crate) use main_tex::{find_main_tex, select_main_tex, MainTexSearch};
pub(crate) use pdf::{extract_pdftotext, is_informational_extraction_note};
pub use rendering::{
    pdf_page_count, render_pdf_page_span, render_pdf_pages, render_retained_pdf_page,
    render_retained_pdf_pages, PreviewSpan, RenderedPdfPagePreview, RenderedPdfPages,
};
pub(crate) use rendering::{render_pdf_region, render_pdf_regions};
pub(crate) use source_size::source_text_bytes;
pub(crate) use staged::{
    open as open_captured, reference as captured_reference, Captured, Resource as CapturedResource,
};
#[allow(unused_imports)]
pub(crate) use structured::{
    paddle_full_visuals, read_paddle_structure_for_method, read_paddle_structure_json_for_method,
    PaddleStructure, PaddleStructuredBlock, PaddleStructuredPage,
};

#[cfg(test)]
mod tests;
