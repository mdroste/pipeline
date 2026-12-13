//! Bounded native PDF extraction and text-layer metrics.

use super::super::core::{run_bounded_output, stage_pdf_input};
use super::page_quality::{baseline_page_metrics, PdfPageTextBaseline};
use crate::env;
use std::fmt::Write as _;
use std::path::Path;

/// Workspace and reference lookup consume plain text with native form feeds.
pub(crate) fn extract_pdftotext(path: &Path) -> Result<String, String> {
    Ok(pdftotext_output(path)?.trim().to_owned())
}

/// Reviews use the same physical page markers as model transcriptions.
pub(in crate::pipeline::extract) fn extract_pdftotext_pages(path: &Path) -> Result<String, String> {
    marked_pages(&pdftotext_output(path)?)
}

fn marked_pages(text: &str) -> Result<String, String> {
    let mut marked = String::new();
    // Each form feed terminates one page, including leading and trailing
    // blank pages. Keep horizontal spacing from Poppler's -layout mode.
    let text = text.trim_end_matches(['\r', '\n']);
    for (index, page) in text.split_terminator('\x0c').enumerate() {
        if index > 0 {
            marked.push_str("\n\n");
        }
        write!(marked, "<!-- PAGE {} -->", index + 1).unwrap();
        let page = page.trim_matches(['\r', '\n']);
        if marked.len() + 1 + page.len() > crate::pipeline::claude::MAX_STDOUT_BYTES {
            return Err("Paginated pdftotext output exceeded the 50 MB safety limit".into());
        }
        if !page.is_empty() {
            marked.push('\n');
            marked.push_str(page);
        }
    }
    Ok(marked)
}

/// Extract text from PDF using pdftotext. The child reads a staged private
/// copy, never the original path (macOS TCC: helper children reading the
/// user's Documents/Desktop need their own folder permission; the in-process
/// staging copy is covered by the file-picker grant).
fn pdftotext_output(path: &Path) -> Result<String, String> {
    let staging = tempfile::Builder::new()
        .prefix("pipeline_pdf_text_input_")
        .tempdir()
        .map_err(|error| format!("Failed to create private PDF input directory: {error}"))?;
    let staged = stage_pdf_input(path, staging.path())?;
    let path_str = staged
        .to_str()
        .ok_or_else(|| format!("Path contains invalid UTF-8: {}", staged.display()))?;
    let pdftotext_bin = find_command("pdftotext").ok_or("pdftotext not found on PATH")?;
    let mut command = pdftotext_bin.command(["-layout", path_str, "-"]);
    command.env("PATH", env::full_path());
    let output = run_bounded_output(
        command,
        "pdftotext",
        std::time::Duration::from_secs(crate::settings::load().pdf_extraction_timeout_secs),
        crate::pipeline::claude::MAX_STDOUT_BYTES,
        None,
    )?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let suffix = if output.stderr_truncated {
            " (truncated)"
        } else {
            ""
        };
        return Err(format!("pdftotext failed: {}{suffix}", stderr.trim()));
    }
    if output.stdout_truncated {
        return Err("pdftotext output exceeded the 50 MB safety limit".to_string());
    }

    let text = String::from_utf8_lossy(&output.stdout);
    if text.trim().is_empty() {
        return Err("pdftotext returned empty output".to_string());
    }
    Ok(text.into_owned())
}

pub(in crate::pipeline::extract) fn find_command(
    name: &str,
) -> Option<crate::deps::ResolvedCommand> {
    crate::deps::resolve_command(name)
}

/// Per-page character counts from pdftotext output (pages are separated by
/// form feeds). An error names the actual cause — missing binary, non-zero
/// exit with its stderr (an encrypted PDF says "Incorrect password" here),
/// or truncated output — so callers can surface it instead of a generic
/// "could not build the page map".
pub(in crate::pipeline::extract) fn pdftotext_page_metrics(
    path: &Path,
) -> Result<Vec<PdfPageTextBaseline>, String> {
    let bin = find_command("pdftotext")
        .ok_or_else(|| "pdftotext is not available on PATH".to_string())?;
    let path_str = path
        .to_str()
        .ok_or_else(|| format!("Path contains invalid UTF-8: {}", path.display()))?;
    let mut command = bin.command(["-layout", path_str, "-"]);
    command.env("PATH", env::full_path());
    let output = run_bounded_output(
        command,
        "pdftotext baseline",
        std::time::Duration::from_secs(120),
        crate::pipeline::claude::MAX_STDOUT_BYTES,
        None,
    )?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "pdftotext failed ({}): {}",
            output.status,
            stderr.trim()
        ));
    }
    if output.stdout_truncated {
        return Err("pdftotext baseline output exceeded the 50 MB safety limit".to_string());
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let pages = baseline_page_metrics(&text);
    if pages.is_empty() {
        Err("pdftotext reported no pages".to_string())
    } else {
        Ok(pages)
    }
}

pub(in crate::pipeline::extract) fn pdftotext_page_baseline(
    path: &Path,
) -> Result<Vec<usize>, String> {
    pdftotext_page_metrics(path)
        .map(|pages| pages.into_iter().map(|page| page.total_chars).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::ExtractionResult;

    #[test]
    fn poppler_counts_terminators_and_preserves_layout() {
        assert_eq!(
            marked_pages("  a   b\n").unwrap(),
            "<!-- PAGE 1 -->\n  a   b"
        );
        assert_eq!(
            marked_pages("first\r\n\x0csecond\r\n\x0c\r\n").unwrap(),
            marked_pages("first\x0csecond").unwrap()
        );
    }

    #[test]
    fn poppler_and_model_bundles_locate_the_same_text_and_captions() {
        let dir = tempfile::tempdir().unwrap();
        let images = dir.path().join("artifacts/pages");
        std::fs::create_dir_all(&images).unwrap();
        std::fs::write(images.join("page-4.jpg"), b"fixture").unwrap();
        let poppler =
            marked_pages("\x0cTable 1: Sample\n\x0c\x0cFigure 2: Wages\n\x0c\x0c").unwrap();
        let model = "<!-- PAGE 1 -->\n\n<!-- PAGE 2 -->\nTable 1: Sample\n\n\
                     <!-- PAGE 3 -->\n\n<!-- PAGE 4 -->\nFigure 2: Wages\n\n<!-- PAGE 5 -->";
        for (method, text) in [("pdftotext", poppler.as_str()), ("llm", model)] {
            let extraction = ExtractionResult {
                text: text.into(),
                method: method.into(),
                source_path: "paper.pdf".into(),
                paper_hash: "0123456789abcdef".into(),
                quality_notes: vec![],
            };
            let bundle = crate::document_bundle::build(&extraction, dir.path())
                .unwrap()
                .bundle;
            assert_eq!(
                bundle.pages.iter().map(|p| p.number).collect::<Vec<_>>(),
                [1, 2, 3, 4, 5]
            );
            assert_eq!(
                bundle
                    .nodes
                    .iter()
                    .map(|n| (n.kind.as_str(), n.page))
                    .collect::<Vec<_>>(),
                [
                    ("page_text", Some(2)),
                    ("table", Some(2)),
                    ("page_text", Some(4)),
                    ("figure", Some(4))
                ]
            );
            let image = bundle.pages[3].asset_id.as_ref().unwrap();
            for node in &bundle.nodes[2..] {
                assert_eq!(node.asset_ids.as_slice(), std::slice::from_ref(image));
            }
            assert!(bundle.nodes.iter().all(|n| n.provenance.method == method));
        }
    }
}
