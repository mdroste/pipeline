//! Page images of a PDF, for models that look at pages and for previews in the
//! app.

use super::{
    env, exhibits, find_command, pdftotext_page_count, run_bounded_output, stage_pdf_input,
    BoundedOutput, MAX_RENDERED_PDF_PAGES,
};
use std::fs;
use std::path::{Path, PathBuf};

/// Render each page of a PDF to a compact JPEG in `out_dir` using bundled
/// pdftoppm. Page images are visual references rather than archival copies:
/// 120 DPI preserves readable text and figures while avoiding the much higher
/// CPU and disk cost of lossless 150-DPI PNGs on long papers.
/// Returns the sorted file names. Used to populate the run's page-image
/// artifacts; independent of which extraction method ran.
pub struct RenderedPdfPages {
    pub names: Vec<String>,
    pub truncated: bool,
}

/// One requested PDF page rendered for a preview, plus whether a following
/// page exists. A [`PreviewSpan::WithNext`] preview also renders the successor
/// in the same bounded Poppler call, so the artifact explorer can reuse it
/// without another Poppler startup.
pub struct RenderedPdfPagePreview {
    pub name: String,
    pub has_next: bool,
    pub next_name: Option<String>,
    pub next_has_next: bool,
}

/// Which pages a preview renders. Page counts come from `pdfinfo`, so neither
/// span renders a page only to learn whether it exists, unless `pdfinfo`
/// cannot read the file; then one extra page is rendered as a probe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewSpan {
    /// Only the requested page. `next_name` is always `None`.
    Single,
    /// The requested page and its successor, for prefetching.
    WithNext,
}

pub(super) fn rendered_page_limit(requested: u32) -> u32 {
    requested.clamp(1, MAX_RENDERED_PDF_PAGES)
}

pub fn render_pdf_pages(
    pdf: &Path,
    out_dir: &Path,
    max_pages: u32,
) -> Result<RenderedPdfPages, String> {
    // pdftoppm reads a staged private copy, never the user's original path —
    // a child reading the original can be silently denied on macOS (TCC).
    // (The page-preview entry point renders app-owned run copies and needs
    // no staging.)
    let staging = tempfile::Builder::new()
        .prefix("pipeline_pdf_render_input_")
        .tempdir()
        .map_err(|error| format!("Failed to create private PDF input directory: {error}"))?;
    let staged = stage_pdf_input(pdf, staging.path())?;
    // A run's page images are on the critical path before orientation.
    let processes = std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .min(MAX_RENDER_PROCESSES);
    render_page_images(&staged, out_dir, max_pages, processes)
}

/// Render the pages of `span` with the preview settings (2400 px JPEG,
/// quality 90). `page_count` is the document's page count if the caller
/// already knows it; otherwise `pdfinfo` reads it. Without a count, one extra
/// page is rendered to learn whether navigation can continue.
pub fn render_pdf_page_span(
    pdf: &Path,
    out_dir: &Path,
    page: u32,
    span: PreviewSpan,
    page_count: Option<u32>,
) -> Result<RenderedPdfPagePreview, String> {
    check_preview_page(page)?;
    let page_count = page_count.or_else(|| pdf_page_count(pdf));
    render_span_with_count(pdf, out_dir, page, span, page_count)
}

/// [`render_pdf_page_span`] once the page count is settled; `None` probes.
pub(super) fn render_span_with_count(
    pdf: &Path,
    out_dir: &Path,
    page: u32,
    span: PreviewSpan,
    page_count: Option<u32>,
) -> Result<RenderedPdfPagePreview, String> {
    check_preview_page(page)?;
    let wanted = match span {
        PreviewSpan::Single => 0,
        PreviewSpan::WithNext => 1,
    };
    // pdftoppm stops at the document's last page, so a range past it is safe.
    let probe = u32::from(page_count.is_none());
    let last_page = page.saturating_add(wanted + probe);
    let names = render_preview_pages(pdf, out_dir, page, last_page)?;
    let name = preview_page_name(&names, page)?;
    let rendered = |offset: u32| {
        page.checked_add(offset)
            .and_then(|number| find_preview_page(&names, number))
    };
    let next_name = match span {
        PreviewSpan::Single => None,
        PreviewSpan::WithNext => rendered(1),
    };
    // Navigation never passes the preview cap, with or without a count.
    let exists = |offset: u32| match page_count {
        Some(count) => page
            .checked_add(offset)
            .is_some_and(|number| number <= count.min(MAX_RENDERED_PDF_PAGES)),
        None => rendered(offset).is_some(),
    };
    let has_next = exists(1);
    let next_has_next = span == PreviewSpan::WithNext && next_name.is_some() && exists(2);
    Ok(RenderedPdfPagePreview {
        name,
        has_next,
        next_name,
        next_has_next,
    })
}

/// The document's page count, or `None` when it cannot be read. Blocking. The
/// installers bundle `pdftotext` but no `pdfinfo`, which is only quicker.
pub fn pdf_page_count(pdf: &Path) -> Option<u32> {
    find_command("pdfinfo")
        .and_then(|bin| pdfinfo_page_count(bin, pdf))
        .or_else(|| pdftotext_page_count(pdf).ok())
}

fn pdfinfo_page_count(bin: crate::env::ResolvedCommand, pdf: &Path) -> Option<u32> {
    let mut command = bin.command([pdf.as_os_str()]);
    command.env("LC_ALL", "C");
    let output =
        crate::process::run_bounded(&mut command, std::time::Duration::from_secs(5), 16 * 1024)
            .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .find_map(|line| line.strip_prefix("Pages:")?.trim().parse().ok())
}

fn check_preview_page(page: u32) -> Result<(), String> {
    if page == 0 || page > MAX_RENDERED_PDF_PAGES {
        return Err(format!(
            "PDF preview page must be between 1 and {MAX_RENDERED_PDF_PAGES}"
        ));
    }
    Ok(())
}

/// Render pages `first..=last` (capped at the preview limit) into `out_dir`
/// and list the page files pdftoppm wrote.
fn render_preview_pages(
    pdf: &Path,
    out_dir: &Path,
    first: u32,
    last: u32,
) -> Result<Vec<String>, String> {
    let bin = find_command("pdftoppm").ok_or("pdftoppm not found on PATH")?;
    let pdf_str = pdf
        .to_str()
        .ok_or_else(|| format!("Path contains invalid UTF-8: {}", pdf.display()))?;
    fs::create_dir_all(out_dir).map_err(|e| {
        format!(
            "Failed to create {}: {e}",
            crate::external_path::display_path(out_dir)
        )
    })?;
    let prefix = out_dir.join("page");
    let prefix_str = prefix
        .to_str()
        .ok_or_else(|| format!("Path contains invalid UTF-8: {}", prefix.display()))?;
    let first_page = first.to_string();
    let last_page = last.min(MAX_RENDERED_PDF_PAGES).to_string();
    let args = vec![
        "-jpeg".into(),
        "-scale-to".into(),
        "2400".into(),
        "-jpegopt".into(),
        "quality=90".into(),
        "-f".into(),
        first_page,
        "-l".into(),
        last_page,
        pdf_str.into(),
        prefix_str.into(),
    ];
    let mut command = bin.command(args);
    command.env("PATH", env::full_path());
    let output =
        crate::process::run_bounded(&mut command, std::time::Duration::from_secs(60), 1_000_000)
            .map_err(|error| format!("pdftoppm PDF preview failed: {error}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let suffix = if output.stderr_truncated {
            " (truncated)"
        } else {
            ""
        };
        return Err(format!(
            "pdftoppm failed to render PDF page {first}: {}{suffix}",
            stderr.trim()
        ));
    }

    Ok(fs::read_dir(out_dir)
        .map_err(|e| {
            format!(
                "Failed to list {}: {e}",
                crate::external_path::display_path(out_dir)
            )
        })?
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| entry.file_name().to_str().map(str::to_string))
        .filter(|name| name.starts_with("page-") && name.ends_with(".jpg"))
        .collect())
}

/// The file of `page` among rendered preview files. pdftoppm pads the number
/// to the document's page count, so names are matched by value.
fn find_preview_page(names: &[String], page: u32) -> Option<String> {
    names
        .iter()
        .find(|name| {
            name.strip_prefix("page-")
                .and_then(|value| value.strip_suffix(".jpg"))
                .and_then(|value| value.parse::<u32>().ok())
                == Some(page)
        })
        .cloned()
}

fn preview_page_name(names: &[String], page: u32) -> Result<String, String> {
    find_preview_page(names, page).ok_or_else(|| format!("PDF page {page} is not available"))
}

/// The pdftoppm settings of a run's page images. A page rendered again with
/// them matches the stored image byte for byte, which is what lets a finished
/// run drop its page images and rebuild them from the retained PDF.
const PAGE_IMAGE_PROFILE: [&str; 5] = ["-jpeg", "-r", "120", "-jpegopt", "quality=85"];

/// Render a PDF that a run keeps with the page-image settings. Run-owned copies
/// need no private staging. Compaction renders in the background, so this
/// keeps to one pdftoppm process.
pub fn render_retained_pdf_pages(
    pdf: &Path,
    out_dir: &Path,
    max_pages: u32,
) -> Result<RenderedPdfPages, String> {
    render_page_images(pdf, out_dir, max_pages, 1)
}

/// One page of a PDF that a run keeps, rendered as
/// [`render_retained_pdf_pages`] would render it.
pub fn render_retained_pdf_page(
    pdf: &Path,
    out_dir: &Path,
    page: u32,
) -> Result<std::path::PathBuf, String> {
    if page == 0 || page > MAX_RENDERED_PDF_PAGES {
        return Err(format!(
            "Page images cover pages 1 to {MAX_RENDERED_PDF_PAGES}"
        ));
    }
    let bin = find_command("pdftoppm").ok_or("pdftoppm not found on PATH")?;
    let pdf_str = pdf
        .to_str()
        .ok_or_else(|| format!("Path contains invalid UTF-8: {}", pdf.display()))?;
    fs::create_dir_all(out_dir).map_err(|e| {
        format!(
            "Failed to create {}: {e}",
            crate::external_path::display_path(out_dir)
        )
    })?;
    let prefix = out_dir.join("page");
    let prefix_str = prefix
        .to_str()
        .ok_or_else(|| format!("Path contains invalid UTF-8: {}", prefix.display()))?;
    let number = page.to_string();
    let mut args: Vec<String> = PAGE_IMAGE_PROFILE
        .iter()
        .map(|arg| arg.to_string())
        .collect();
    args.extend([
        "-f".into(),
        number.clone(),
        "-l".into(),
        number,
        pdf_str.into(),
        prefix_str.into(),
    ]);
    let mut command = bin.command(args);
    command.env("PATH", env::full_path());
    let output = run_bounded_output(
        command,
        "pdftoppm",
        std::time::Duration::from_secs(60),
        1_000_000,
        Some(out_dir),
    )?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        if stderr.contains("Wrong page range") {
            return Err(format!("PDF page {page} is not available"));
        }
        return Err(format!(
            "pdftoppm failed to render page {page}: {}",
            stderr.trim()
        ));
    }
    // pdftoppm pads the number to the document's page count.
    fs::read_dir(out_dir)
        .map_err(|e| {
            format!(
                "Failed to list {}: {e}",
                crate::external_path::display_path(out_dir)
            )
        })?
        .flatten()
        .map(|entry| entry.path())
        .find(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .and_then(|name| name.strip_prefix("page-"))
                .and_then(|name| name.strip_suffix(".jpg"))
                .and_then(|digits| digits.parse::<u32>().ok())
                == Some(page)
        })
        .ok_or_else(|| format!("PDF page {page} is not available"))
}

/// Fine print in a chart stays readable at this resolution.
const EXHIBIT_DPI: u32 = 200;
/// Charts are small as PNG. A photograph or scan past this size is kept as a
/// JPEG instead.
const MAX_EXHIBIT_PNG_BYTES: u64 = 2 * 1024 * 1024;

/// Render one region of a page of a run-owned PDF to `out_dir`, as `stem.png`
/// or, for a photograph, `stem.jpg`. `region` is in the parser's page pixels.
/// `Ok(None)` when nothing is printed there.
pub(crate) fn render_pdf_region(
    pdf: &Path,
    out_dir: &Path,
    stem: &str,
    page: u32,
    region: exhibits::Region,
) -> Result<Option<PathBuf>, String> {
    let [left, top, right, bottom] = region;
    if page == 0
        || page > MAX_RENDERED_PDF_PAGES
        || !region.iter().all(|edge| (0.0..=20_000.0).contains(edge))
        || right - left < 8.0
        || bottom - top < 8.0
    {
        return Err(format!("The region on page {page} is not valid"));
    }
    let bin = find_command("pdftoppm").ok_or("pdftoppm not found on PATH")?;
    let path = |path: &Path| {
        path.to_str()
            .map(str::to_string)
            .ok_or_else(|| format!("Path contains invalid UTF-8: {}", path.display()))
    };
    let (pdf, prefix) = (path(pdf)?, path(&out_dir.join(stem))?);
    let pixels = |edge: f64| (edge * f64::from(EXHIBIT_DPI) / exhibits::PARSER_DPI).round() as u32;
    let render = |format: &[&str], extension: &str| -> Result<PathBuf, String> {
        let mut args: Vec<String> = format.iter().map(|arg| arg.to_string()).collect();
        // The parser measures from the crop box, so this does too.
        args.extend(["-cropbox", "-singlefile"].map(String::from));
        for (flag, value) in [
            ("-r", EXHIBIT_DPI),
            ("-f", page),
            ("-l", page),
            ("-x", pixels(left)),
            ("-y", pixels(top)),
            ("-W", pixels(right) - pixels(left)),
            ("-H", pixels(bottom) - pixels(top)),
        ] {
            args.extend([flag.to_string(), value.to_string()]);
        }
        args.extend([pdf.clone(), prefix.clone()]);
        let mut command = bin.command(args);
        command.env("PATH", env::full_path());
        let output = run_bounded_output(
            command,
            "pdftoppm",
            std::time::Duration::from_secs(60),
            1_000_000,
            None,
        )?;
        let image = out_dir.join(format!("{stem}.{extension}"));
        if !output.status.success() || !image.is_file() {
            return Err(format!(
                "pdftoppm failed to render part of page {page}: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        Ok(image)
    };
    let png = render(&["-png"], "png")?;
    let bytes = fs::metadata(&png).map_or(0, |file| file.len());
    // Empty paper packs about 200 pixels into a byte, and the sparsest
    // figures about 25.
    let area = u64::from(pixels(right) - pixels(left)) * u64::from(pixels(bottom) - pixels(top));
    if bytes > area / 130 + 200 && bytes <= MAX_EXHIBIT_PNG_BYTES {
        return Ok(Some(png));
    }
    let _ = fs::remove_file(&png);
    if bytes <= MAX_EXHIBIT_PNG_BYTES {
        return Ok(None);
    }
    render(&["-jpeg", "-jpegopt", "quality=88"], "jpg").map(Some)
}

/// Render several page regions, a few at a time. Results keep the order of
/// `regions`; one that fails does not stop the rest.
pub(crate) fn render_pdf_regions(
    pdf: &Path,
    out_dir: &Path,
    regions: &[(String, u32, exhibits::Region)],
) -> Vec<Result<Option<PathBuf>, String>> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let scope = crate::run_scope::current();
    let work = || {
        let mut done = Vec::new();
        loop {
            let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let Some((stem, page, region)) = regions.get(index) else {
                return done;
            };
            done.push((index, render_pdf_region(pdf, out_dir, stem, *page, *region)));
        }
    };
    let mut results: Vec<(usize, Result<Option<PathBuf>, String>)> =
        std::thread::scope(|threads| {
            let handles: Vec<_> = (0..MAX_RENDER_PROCESSES.min(regions.len()))
                .map(|_| {
                    let (scope, work) = (scope.clone(), &work);
                    threads.spawn(move || crate::run_scope::enter_blocking(scope, work))
                })
                .collect();
            handles
                .into_iter()
                .flat_map(|handle| {
                    handle
                        .join()
                        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
                })
                .collect()
        });
    results.sort_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}

/// Documents longer than this render in several pdftoppm processes at once.
const PARALLEL_RENDER_MIN_PAGES: u32 = 8;
/// The most pdftoppm processes one document renders with.
const MAX_RENDER_PROCESSES: usize = 4;

/// The `-f`/`-l` page ranges that render pages `1..=probe_pages`. `None` is a
/// single process with today's `-l probe_pages` arguments, used for short
/// documents, one core, or when `pdfinfo` cannot read the page count.
/// pdftoppm pads file numbers to the document's page count, not the range,
/// so every split writes the same names as one process would.
pub(super) fn page_image_ranges(
    probe_pages: u32,
    page_count: Option<u32>,
    processes: usize,
) -> Option<Vec<(u32, u32)>> {
    let pages = page_count?.min(probe_pages);
    let processes = u32::try_from(processes.clamp(1, MAX_RENDER_PROCESSES)).ok()?;
    if pages <= PARALLEL_RENDER_MIN_PAGES || processes < 2 {
        return None;
    }
    let base = pages / processes;
    let extra = pages % processes;
    let mut first = 1;
    let ranges = (0..processes)
        .map(|index| {
            let len = base + u32::from(index < extra);
            let range = (first, first + len - 1);
            first += len;
            range
        })
        .collect();
    Some(ranges)
}

/// Render pages `1..=max_pages` with the page-image settings, in up to
/// `processes` pdftoppm runs at once, and list them. One extra page is
/// rendered and removed to learn whether the document was truncated.
pub(super) fn render_page_images(
    pdf: &Path,
    out_dir: &Path,
    max_pages: u32,
    processes: usize,
) -> Result<RenderedPdfPages, String> {
    let bin = find_command("pdftoppm").ok_or("pdftoppm not found on PATH")?;
    let pdf_str = pdf
        .to_str()
        .ok_or_else(|| format!("Path contains invalid UTF-8: {}", pdf.display()))?;
    fs::create_dir_all(out_dir).map_err(|e| {
        format!(
            "Failed to create {}: {e}",
            crate::external_path::display_path(out_dir)
        )
    })?;
    let prefix = out_dir.join("page");
    let prefix_str = prefix
        .to_str()
        .ok_or_else(|| format!("Path contains invalid UTF-8: {}", prefix.display()))?;
    let max_pages = rendered_page_limit(max_pages);
    let probe_pages = max_pages.saturating_add(1);
    let extension = ".jpg";
    let page_count = if processes > 1 {
        pdf_page_count(pdf)
    } else {
        None
    };
    let ranges = page_image_ranges(probe_pages, page_count, processes);
    let range_args: Vec<Vec<String>> = match ranges {
        None => vec![vec!["-l".into(), probe_pages.to_string()]],
        Some(ranges) => ranges
            .into_iter()
            .map(|(first, last)| {
                vec![
                    "-f".into(),
                    first.to_string(),
                    "-l".into(),
                    last.to_string(),
                ]
            })
            .collect(),
    };
    let timeout = std::time::Duration::from_secs(
        crate::review_run::settings::load().pdf_extraction_timeout_secs,
    );
    let render = |range: &[String]| {
        let mut args: Vec<String> = PAGE_IMAGE_PROFILE
            .iter()
            .map(|arg| arg.to_string())
            .collect();
        args.extend(range.iter().cloned());
        args.extend([pdf_str.into(), prefix_str.into()]);
        let mut command = bin.command(args);
        command.env("PATH", env::full_path());
        // Every process watches the whole output directory, so the generated
        // output limit still bounds the document, not each range.
        run_bounded_output(command, "pdftoppm", timeout, 1_000_000, Some(out_dir))
    };
    // Each range runs under the same timeout, cancellation, run-scope child
    // registration and process-tree cleanup as a single process would.
    let scope = crate::run_scope::current();
    let results: Vec<Result<BoundedOutput, String>> = std::thread::scope(|threads| {
        let (first, rest) = range_args.split_first().expect("at least one range");
        let handles: Vec<_> = rest
            .iter()
            .map(|range| {
                let scope = scope.clone();
                let render = &render;
                threads.spawn(move || crate::run_scope::enter_blocking(scope, || render(range)))
            })
            .collect();
        let mut results = vec![render(first)];
        results.extend(handles.into_iter().map(|handle| {
            handle
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
        }));
        results
    });
    let mut outputs = Vec::with_capacity(results.len());
    for result in results {
        match result {
            Ok(output) => outputs.push(output),
            Err(error) => {
                let _ = fs::remove_dir_all(out_dir);
                return Err(error);
            }
        }
    }
    if let Some(output) = outputs.iter().find(|output| !output.status.success()) {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let suffix = if output.stderr_truncated {
            " (truncated)"
        } else {
            ""
        };
        return Err(format!("pdftoppm failed: {}{suffix}", stderr.trim()));
    }
    let mut names: Vec<String> = fs::read_dir(out_dir)
        .map_err(|e| {
            format!(
                "Failed to list {}: {e}",
                crate::external_path::display_path(out_dir)
            )
        })?
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().to_str().map(|s| s.to_string()))
        .filter(|n| n.starts_with("page") && n.ends_with(extension))
        .collect();
    names.sort();
    let truncated = names.len() > max_pages as usize;
    for excess in names.iter().skip(max_pages as usize) {
        let _ = fs::remove_file(out_dir.join(excess));
    }
    names.truncate(max_pages as usize);
    if names.is_empty() {
        return Err("pdftoppm produced no page images".to_string());
    }
    Ok(RenderedPdfPages { names, truncated })
}
