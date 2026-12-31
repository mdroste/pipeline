//! Bounded native PDF extraction and text-layer metrics.

use super::super::core::{run_bounded_output, stage_pdf_input};
use super::super::exhibits::printed_captions;
use super::page_quality::{baseline_page_metrics, group_into_ranges, PdfPageTextBaseline};
use crate::env;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

const NO_TEXT: &str = "pdftotext found no text on any page. The PDF may consist of scanned images, which pdftotext cannot read.";

/// Workspace and reference lookup consume plain text with native form feeds.
pub(crate) fn extract_pdftotext(path: &Path) -> Result<String, String> {
    let (_staging, pdf) = private_copy(path)?;
    let text = pdftotext_output(&pdf)?;
    let text = text.trim();
    if text.is_empty() {
        return Err(NO_TEXT.to_string());
    }
    Ok(text.to_owned())
}

/// Reviews use the same physical page markers as model transcriptions. The
/// second value is a quality note naming the pages that have something on
/// them and no text, which this method passes over.
pub(in crate::pipeline::extract) fn extract_pdftotext_pages(
    path: &Path,
) -> Result<(String, Option<String>), String> {
    let (_staging, pdf) = private_copy(path)?;
    let text = pdftotext_output(&pdf)?;
    if text.trim().is_empty() {
        return Err(format!("{NO_TEXT} Try the Full Parser instead."));
    }
    let without_text: Vec<u32> = (1..)
        .zip(pages(&text))
        .filter(|(_, page)| page.trim().is_empty())
        .map(|(number, _)| number)
        .collect();
    let note = if without_text.is_empty() {
        None
    } else {
        match inked_pages(&pdf, &without_text) {
            Ok(inked) => unread_pages_note(&inked.into_iter().collect::<Vec<_>>(), true),
            Err(error) if crate::cancellation::is_pipeline_cancellation_error(&error) => {
                return Err(error);
            }
            // This method does not need pdftoppm. Without it, blank and
            // scanned pages look alike, so all of them are named.
            Err(_) => unread_pages_note(&without_text, false),
        }
    };
    Ok((marked_pages(&text)?, note))
}

fn unread_pages_note(pages: &[u32], inked: bool) -> Option<String> {
    if pages.is_empty() {
        return None;
    }
    let ranges: Vec<String> = group_into_ranges(pages)
        .into_iter()
        .map(|(first, last)| {
            if first == last {
                first.to_string()
            } else {
                format!("{first}–{last}")
            }
        })
        .collect();
    let (what, advice) = if inked {
        (
            "they are not blank, so they may be scanned images or drawings",
            "Consult the page images, or read the PDF with the Full Parser.",
        )
    } else {
        (
            "they may be blank or scanned images",
            "Check them in the PDF, or read it with the Full Parser.",
        )
    };
    Some(format!(
        "pdftotext returned nothing for page(s) {}, which have no text layer; {what}. {advice}",
        ranges.join(", ")
    ))
}

/// pdftotext's output by page. Each form feed terminates one page, including
/// leading and trailing blank pages.
fn pages(text: &str) -> impl Iterator<Item = &str> {
    text.trim_end_matches(['\r', '\n']).split_terminator('\x0c')
}

fn marked_pages(text: &str) -> Result<String, String> {
    let mut marked = String::new();
    // Keep horizontal spacing from Poppler's -layout mode.
    for (index, page) in pages(text).enumerate() {
        if index > 0 {
            marked.push_str("\n\n");
        }
        write!(marked, "<!-- PAGE {} -->", index + 1).unwrap();
        let page = page.trim_matches(['\r', '\n']);
        if marked.len() + 1 + page.len() > crate::pipeline::cli_process::MAX_STDOUT_BYTES {
            return Err("Paginated pdftotext output exceeded the 50 MB safety limit".into());
        }
        if !page.is_empty() {
            marked.push('\n');
            marked.push_str(page);
        }
    }
    Ok(marked)
}

/// A copy of the PDF for helper programs, which never read the original path
/// (macOS TCC: helper children reading the user's Documents/Desktop need their
/// own folder permission; the in-process staging copy is covered by the
/// file-picker grant). It lasts as long as the returned directory.
fn private_copy(path: &Path) -> Result<(tempfile::TempDir, PathBuf), String> {
    let staging = crate::private_temp::dir("pipeline_pdf_text_input_")
        .map_err(|error| format!("Failed to create private PDF input directory: {error}"))?;
    let staged = stage_pdf_input(path, staging.path())?;
    Ok((staging, staged))
}

/// The text of a staged PDF, which is empty when no page has any.
fn pdftotext_output(staged: &Path) -> Result<String, String> {
    let path_str = staged
        .to_str()
        .ok_or_else(|| format!("Path contains invalid UTF-8: {}", staged.display()))?;
    let pdftotext_bin = find_command("pdftotext").ok_or("pdftotext not found on PATH")?;
    let mut command = pdftotext_bin.command(["-layout", path_str, "-"]);
    command.env("PATH", env::full_path());
    let output = run_bounded_output(
        command,
        "pdftotext",
        std::time::Duration::from_secs(
            crate::review_run::settings::load().pdf_extraction_timeout_secs,
        ),
        crate::pipeline::cli_process::MAX_STDOUT_BYTES,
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

    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The number of pages, from the form feed `pdftotext` ends each page with.
/// A page without text has one too.
pub(in crate::pipeline::extract) fn pdftotext_page_count(path: &Path) -> Result<u32, String> {
    let staging = crate::private_temp::dir("pipeline_pdf_page_count_")
        .map_err(|error| format!("Failed to create private PDF input directory: {error}"))?;
    let staged = stage_pdf_input(path, staging.path())?;
    let bin = find_command("pdftotext").ok_or("pdftotext not found on PATH")?;
    let mut command = bin.command([staged.as_os_str(), std::ffi::OsStr::new("-")]);
    let output = crate::process::run_bounded(
        &mut command,
        std::time::Duration::from_secs(15),
        crate::pipeline::cli_process::MAX_STDOUT_BYTES,
    )?;
    let pages = output
        .stdout
        .iter()
        .filter(|byte| **byte == b'\x0c')
        .count();
    if !output.status.success() || output.stdout_truncated || pages == 0 {
        return Err("pdftotext could not count the pages".into());
    }
    u32::try_from(pages).map_err(|error| error.to_string())
}

pub(in crate::pipeline::extract) fn find_command(
    name: &str,
) -> Option<crate::env::ResolvedCommand> {
    crate::env::resolve_command(name)
}

/// Per-page character counts from pdftotext output (pages are separated by
/// form feeds). An error names the actual cause — missing binary, non-zero
/// exit with its stderr (an encrypted PDF says "Incorrect password" here),
/// or truncated output — so callers can surface it instead of a generic
/// "could not build the page map".
/// The captions printed on each page come from the same text.
pub(in crate::pipeline::extract) fn pdftotext_page_map(
    path: &Path,
) -> Result<(Vec<PdfPageTextBaseline>, Vec<Vec<String>>), String> {
    let text = pdftotext_layout(path)?;
    let metrics = page_metrics(&text)?;
    Ok((metrics, printed_captions(&text)))
}

fn page_metrics(text: &str) -> Result<Vec<PdfPageTextBaseline>, String> {
    let pages = baseline_page_metrics(text);
    if pages.is_empty() {
        Err("pdftotext reported no pages".to_string())
    } else {
        Ok(pages)
    }
}

fn pdftotext_layout(path: &Path) -> Result<String, String> {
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
        crate::pipeline::cli_process::MAX_STDOUT_BYTES,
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
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub(in crate::pipeline::extract) fn pdftotext_page_baseline(
    path: &Path,
) -> Result<Vec<usize>, String> {
    let pages = page_metrics(&pdftotext_layout(path)?)?;
    Ok(pages.into_iter().map(|page| page.total_chars).collect())
}

/// The parser sidecar's thresholds for a blank page: a pixel is ink when it
/// differs from the page's background by more than this level, and a page
/// with less than this share of ink pixels is blank.
const BLANK_PAGE_INK_LEVEL: u8 = 48;
const BLANK_PAGE_INK_SHARE: f64 = 0.001;
/// Small gray renders are enough to see whether a page carries marks.
const INK_CHECK_DPI: &str = "36";
/// A gray letter page at the check's resolution is about 120 KB.
const MAX_INK_RENDER_BYTES: u64 = 8 * 1024 * 1024;

/// The pages among `pages` (sorted) that carry visible marks, from small gray
/// pdftoppm renders compared with their background as the parser sidecar
/// does. A page without a text layer can still hold a scan or a drawing;
/// this tells it apart from a blank page. Err when the renderer cannot run.
pub(in crate::pipeline::extract) fn inked_pages(
    path: &Path,
    pages: &[u32],
) -> Result<std::collections::BTreeSet<u32>, String> {
    let bin = find_command("pdftoppm").ok_or("pdftoppm is not available on PATH")?;
    let path_str = path
        .to_str()
        .ok_or_else(|| format!("Path contains invalid UTF-8: {}", path.display()))?;
    let renders = crate::private_temp::dir("pipeline_ink_check_")
        .map_err(|error| format!("Failed to create the page check directory: {error}"))?;
    let mut inked = std::collections::BTreeSet::new();
    for (first, last) in group_into_ranges(pages) {
        let prefix = renders.path().join(format!("r{first}"));
        let (first_arg, last_arg) = (first.to_string(), last.to_string());
        let mut command = bin.command([
            "-gray",
            "-r",
            INK_CHECK_DPI,
            "-f",
            first_arg.as_str(),
            "-l",
            last_arg.as_str(),
            path_str,
            prefix.to_str().unwrap_or_default(),
        ]);
        command.env("PATH", env::full_path());
        let output = run_bounded_output(
            command,
            "pdftoppm page check",
            std::time::Duration::from_secs(120),
            64 * 1024,
            None,
        )?;
        if !output.status.success() {
            return Err(format!(
                "pdftoppm could not render pages {first}-{last}: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        let entries = std::fs::read_dir(renders.path())
            .map_err(|error| format!("Failed to list page renders: {error}"))?;
        for entry in entries.flatten() {
            let file = entry.path();
            let Some(page) = file
                .file_stem()
                .and_then(|stem| stem.to_str())
                .and_then(|stem| stem.rsplit_once('-'))
                .and_then(|(_, number)| number.parse::<u32>().ok())
            else {
                continue;
            };
            let size = entry.metadata().map(|metadata| metadata.len()).unwrap_or(0);
            let bytes = if size <= MAX_INK_RENDER_BYTES {
                std::fs::read(&file).ok()
            } else {
                None
            };
            let _ = std::fs::remove_file(&file);
            // A render that cannot be read counts as ink: never call a page
            // blank without seeing it.
            if bytes.as_deref().and_then(gray_page_is_blank) != Some(true) {
                inked.insert(page);
            }
        }
    }
    Ok(inked)
}

/// Whether a binary PGM (P5) page render is blank. None when it cannot be
/// read.
fn gray_page_is_blank(bytes: &[u8]) -> Option<bool> {
    let mut fields = Vec::new();
    let mut position = 0;
    while fields.len() < 4 {
        while bytes.get(position)?.is_ascii_whitespace() {
            position += 1;
        }
        if bytes[position] == b'#' {
            while *bytes.get(position)? != b'\n' {
                position += 1;
            }
            continue;
        }
        let start = position;
        while !bytes.get(position)?.is_ascii_whitespace() {
            position += 1;
        }
        fields.push(std::str::from_utf8(&bytes[start..position]).ok()?);
    }
    let [magic, width, height, max] = fields[..] else {
        return None;
    };
    let (width, height, max): (usize, usize, u32) =
        (width.parse().ok()?, height.parse().ok()?, max.parse().ok()?);
    if magic != "P5" || max == 0 || max > 255 {
        return None;
    }
    let pixels = bytes.get(position + 1..position + 1 + width.checked_mul(height)?)?;
    if pixels.is_empty() {
        return None;
    }
    let mut histogram = [0usize; 256];
    for &pixel in pixels {
        histogram[usize::from(pixel)] += 1;
    }
    let mut seen = 0;
    let background = histogram
        .iter()
        .position(|&count| {
            seen += count;
            seen * 2 >= pixels.len()
        })
        .unwrap_or(255) as u8;
    let ink = pixels
        .iter()
        .filter(|pixel| pixel.abs_diff(background) > BLANK_PAGE_INK_LEVEL)
        .count();
    Some((ink as f64) < BLANK_PAGE_INK_SHARE * pixels.len() as f64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::ExtractionResult;

    const TEXT: &str = "BT /F1 24 Tf 72 600 Td (Wages rise with experience) Tj ET";
    const DRAWING: &str = "0 0 0 rg 100 100 300 400 re f";

    /// A PDF with one page for each content stream.
    fn pdf_with_pages(contents: &[&str]) -> (tempfile::TempDir, PathBuf) {
        use lopdf::{dictionary, Document, Object, Stream};
        let mut document = Document::with_version("1.5");
        let pages_id = document.new_object_id();
        let font = document.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
        });
        let kids = contents
            .iter()
            .map(|content| {
                let contents =
                    document.add_object(Stream::new(dictionary! {}, content.as_bytes().to_vec()));
                Object::Reference(document.add_object(dictionary! {
                    "Type" => "Page",
                    "Parent" => pages_id,
                    "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
                    "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
                    "Contents" => contents,
                }))
            })
            .collect::<Vec<_>>();
        let count = kids.len() as i64;
        document.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }),
        );
        let catalog = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        document.trailer.set("Root", catalog);
        let dir = tempfile::tempdir().unwrap();
        let pdf = dir.path().join("scan.pdf");
        document.save(&pdf).unwrap();
        (dir, pdf)
    }

    /// What a Review with the pdftotext method reads, or None when this
    /// computer lacks Poppler.
    fn read_natively(contents: &[&str]) -> Option<Result<ExtractionResult, String>> {
        let tools = ["pdftotext", "pdftoppm"];
        if tools.iter().any(|tool| find_command(tool).is_none()) {
            return None;
        }
        let (_dir, pdf) = pdf_with_pages(contents);
        let app: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
        Some(super::super::super::document::extract_pdf_native(
            &app,
            &pdf,
            "pdftotext",
        ))
    }

    #[test]
    fn pages_that_hold_a_scan_are_named_and_blank_ones_are_not() {
        let Some(read) = read_natively(&[TEXT, DRAWING, DRAWING, "", DRAWING]) else {
            return;
        };
        let read = read.unwrap();
        assert!(read.text.contains("Wages rise"), "{}", read.text);
        assert_eq!(
            read.quality_notes[1..],
            ["pdftotext returned nothing for page(s) 2–3, 5, which have no text layer; they are not blank, so they may be scanned images or drawings. Consult the page images, or read the PDF with the Full Parser."]
        );

        let read = read_natively(&[TEXT, TEXT, ""]).unwrap().unwrap();
        assert_eq!(read.quality_notes.len(), 1, "{:?}", read.quality_notes);
    }

    #[test]
    fn a_pdf_without_any_text_names_the_reader_for_scans() {
        let Some(read) = read_natively(&[DRAWING, DRAWING]) else {
            return;
        };
        let error = read.unwrap_err();
        assert!(error.contains("scanned images"), "{error}");
        assert!(error.contains("Try the Full Parser"), "{error}");
    }

    #[test]
    fn every_page_without_text_is_named_when_pages_cannot_be_rendered() {
        assert_eq!(
            unread_pages_note(&[2, 3, 4, 9], false).unwrap(),
            "pdftotext returned nothing for page(s) 2–4, 9, which have no text layer; they may be blank or scanned images. Check them in the PDF, or read it with the Full Parser."
        );
        assert_eq!(unread_pages_note(&[], true), None);
    }

    #[test]
    fn the_page_check_sees_a_drawing_without_text_and_passes_a_blank_page() {
        if find_command("pdftoppm").is_none() {
            return;
        }
        let (_dir, pdf) = pdf_with_pages(&[DRAWING, ""]);

        assert_eq!(pdftotext_page_baseline(&pdf).unwrap(), [0, 0]);
        assert_eq!(
            inked_pages(&pdf, &[1, 2])
                .unwrap()
                .into_iter()
                .collect::<Vec<_>>(),
            [1]
        );
        assert_eq!(gray_page_is_blank(b"P5\n2 1\n255\n\xff\xff"), Some(true));
        assert_eq!(
            gray_page_is_blank(b"P5\n# note\n2 1\n255\n\x00\xff"),
            Some(false)
        );
        assert_eq!(gray_page_is_blank(b"P6\n1 1\n255\n\x00"), None);
    }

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
