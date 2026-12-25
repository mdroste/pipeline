//! What the bundle builder reads out of LaTeX and Word files: nodes, tables and
//! figure files, within fixed size limits.

use super::{
    docx_text, node, stable_suffix, DocumentBundle, DocumentRepresentation, ExtractionResult,
    MAX_DOCX_ARCHIVE_ENTRIES, MAX_DOCX_MEDIA_BYTES, MAX_DOCX_MEDIA_FILES,
    MAX_DOCX_TOTAL_MEDIA_BYTES, MAX_DOCX_XML_BYTES, MAX_REPRESENTATION_BYTES,
};
use regex::Regex;
use std::collections::HashSet;
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

pub(super) fn is_markdown_separator(line: &str) -> bool {
    let trimmed = line.trim().trim_matches('|');
    !trimmed.is_empty()
        && trimmed
            .split('|')
            .all(|cell| cell.trim().trim_matches(':').chars().all(|ch| ch == '-'))
}

pub(super) fn capitalize(value: &str) -> String {
    let mut chars = value.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().collect::<String>() + chars.as_str())
        .unwrap_or_default()
}

pub(super) fn closest_assets(
    bundle: &DocumentBundle,
    kind: &str,
    page: Option<u32>,
    number: &str,
) -> Vec<String> {
    let label = Regex::new(&format!(
        r"(?i)\b{}\s+{}(?:\b|$)",
        regex::escape(kind),
        regex::escape(number)
    ))
    .unwrap();
    let mut matches: Vec<_> = bundle
        .assets
        .iter()
        .filter_map(|asset| {
            let rank = if !number.is_empty() && label.is_match(&asset.label) {
                0
            } else if page.is_some() && asset.page == page && asset.kind == kind {
                1
            } else if page.is_some() && asset.page == page && asset.kind == "page" {
                2
            } else {
                return None;
            };
            Some((rank, asset.id.clone()))
        })
        .collect();
    matches.sort_by_key(|(rank, _)| *rank);
    let best = matches.first().map(|(rank, _)| *rank);
    matches
        .into_iter()
        .filter(|(rank, _)| Some(*rank) == best)
        .take(3)
        .map(|(_, id)| id)
        .collect()
}

/// `graphics` lists the figures `copy_tex_assets` copied, as (run-relative
/// path, `\includegraphics` name, group).
pub(super) fn add_tex_nodes(
    bundle: &mut DocumentBundle,
    source: &str,
    method: &str,
    graphics: &[(String, String, String)],
) {
    // What a comment holds isn't in the paper.
    let source = crate::latex_text::latex_without_comments(source);
    let source = source.as_str();
    let without_label = |text: &str| TEX_LABEL.replace_all(text, "").trim().to_string();
    let section_re = crate::regex_cache::regex(r"\\(?:section|subsection|subsubsection)\*?");
    for command in section_re.find_iter(source) {
        let Some(title) = crate::latex_text::braced(&source[command.end()..])
            .map(without_label)
            .filter(|title| (1..=500).contains(&title.len()))
        else {
            continue;
        };
        let representation = DocumentRepresentation {
            format: "latex".to_string(),
            content: serde_json::Value::String(format!("{}{{{title}}}", command.as_str())),
        };
        let section = node(
            bundle,
            "section",
            None,
            Some(title.clone()),
            None,
            title,
            Vec::new(),
            vec![representation],
            method,
        );
        bundle.nodes.push(section);
    }

    for environment in [
        "equation",
        "equation*",
        "align",
        "align*",
        "gather",
        "multline",
    ] {
        let pattern = format!(
            r"(?s)\\begin\{{{}\}}(.*?)\\end\{{{}\}}",
            regex::escape(environment),
            regex::escape(environment)
        );
        // Built from a fixed list, so the cache stays bounded.
        let regex = crate::regex_cache::regex(&pattern);
        for capture in regex.captures_iter(source) {
            let latex = capture.get(1).unwrap().as_str().trim().to_string();
            let equation = node(
                bundle,
                "equation",
                None,
                Some("LaTeX equation".to_string()),
                extract_tex_label(capture.get(0).unwrap().as_str()),
                latex.clone(),
                Vec::new(),
                vec![DocumentRepresentation {
                    format: "latex".to_string(),
                    content: serde_json::Value::String(latex),
                }],
                method,
            );
            bundle.nodes.push(equation);
        }
    }

    for float in crate::latex_text::latex_floats(source) {
        let kind = float.kind.slug();
        let caption = without_label(&float.caption);
        let caption = if caption.len() <= 4_000 {
            caption
        } else {
            String::new()
        };
        let asset_ids = if kind == "figure" {
            figure_asset_ids(bundle, &tex_graphic_names(float.body), graphics)
        } else {
            Vec::new()
        };
        let structure = node(
            bundle,
            kind,
            None,
            Some(if caption.is_empty() {
                capitalize(kind)
            } else {
                caption.clone()
            }),
            extract_tex_label(float.body),
            caption,
            asset_ids,
            vec![DocumentRepresentation {
                format: "latex".to_string(),
                content: serde_json::Value::String(float.body.trim().to_string()),
            }],
            method,
        );
        bundle.nodes.push(structure);
    }
}

/// The assets a figure's `\includegraphics` names were copied to. Names
/// match exactly: `fig1` is not `fig10`, and `plots/fig1` is found although
/// the copied file is named after its last component.
fn figure_asset_ids(
    bundle: &DocumentBundle,
    names: &[String],
    graphics: &[(String, String, String)],
) -> Vec<String> {
    let mut ids = Vec::new();
    for name in names {
        for (rel_path, _, _) in graphics.iter().filter(|(_, raw, _)| raw == name) {
            let id = format!("asset-{}", stable_suffix(rel_path));
            if !ids.contains(&id) && bundle.assets.iter().any(|asset| asset.id == id) {
                ids.push(id);
            }
        }
    }
    ids
}

static TEX_LABEL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)\\label\s*\{([^{}]{0,4000})\}").unwrap());

fn extract_tex_label(source: &str) -> Option<String> {
    TEX_LABEL
        .captures(source)
        .map(|label| label[1].trim().to_string())
}

fn tex_graphic_names(source: &str) -> Vec<String> {
    let regex = crate::regex_cache::regex(crate::latex_text::TEX_GRAPHICS_PATTERN);
    regex
        .captures_iter(source)
        .filter_map(|capture| capture.get(1))
        .map(|value| crate::latex_text::tex_file_name(value.as_str()))
        .collect()
}

fn resolve_tex_graphic(
    captured: &crate::pipeline::extract::Captured,
    root: &Path,
    raw: &str,
) -> Option<PathBuf> {
    if let Some(captured) = captured.reference(
        crate::pipeline::extract::CapturedResource::Graphic,
        root,
        root,
        raw,
    ) {
        return captured;
    }
    let raw_path = Path::new(raw);
    if raw_path.is_absolute()
        || raw_path
            .components()
            .any(|component| matches!(component, Component::ParentDir))
    {
        return None;
    }
    let candidates: Vec<PathBuf> = if raw_path.extension().is_some() {
        vec![root.join(raw_path)]
    } else {
        ["pdf", "png", "jpg", "jpeg", "webp"]
            .iter()
            .map(|extension| root.join(raw_path).with_extension(extension))
            .collect()
    };
    let canonical_root = root.canonicalize().ok()?;
    candidates.into_iter().find_map(|candidate| {
        let resolved = candidate.canonicalize().ok()?;
        (resolved.starts_with(&canonical_root) && resolved.is_file()).then_some(resolved)
    })
}

pub(super) fn copy_tex_assets(
    extraction: &ExtractionResult,
    run_dir: &Path,
) -> Result<Vec<(String, String, String)>, String> {
    let source_path = Path::new(&extraction.source_path);
    let root = source_path.parent().unwrap_or_else(|| Path::new("."));
    let names = tex_graphic_names(&extraction.text);
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let destination = run_dir.join("artifacts/document/figures");
    fs::create_dir_all(&destination)
        .map_err(|error| format!("Failed to create document figure directory: {error}"))?;
    let mut added = Vec::new();
    let mut seen = HashSet::new();
    let mut copied_names = HashSet::new();
    let captured = crate::pipeline::extract::open_captured(root);
    for (index, raw) in names.iter().enumerate() {
        // A graphic shown twice is copied once.
        if !copied_names.insert(raw.as_str()) {
            continue;
        }
        let Some(source) = resolve_tex_graphic(&captured, root, raw) else {
            continue;
        };
        let Some(file_name) = source.file_name().and_then(|value| value.to_str()) else {
            continue;
        };
        let safe_name = format!("{:03}_{}", index + 1, file_name.replace(['/', '\\'], "_"));
        let rel_path = format!("artifacts/document/figures/{safe_name}");
        if !seen.insert(rel_path.clone()) {
            continue;
        }
        fs::copy(&source, run_dir.join(&rel_path)).map_err(|error| {
            format!(
                "Failed to copy {}: {error}",
                crate::external_path::display_path(&source)
            )
        })?;
        added.push((rel_path, raw.clone(), "figures".to_string()));
    }
    Ok(added)
}

pub(super) fn xml_text(fragment: &str) -> String {
    super::docx_xml::text(fragment)
}

pub(super) fn read_docx_entry_limited(
    reader: &mut impl std::io::Read,
    limit: u64,
    label: &str,
) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::with_capacity((limit.min(64 * 1024)) as usize);
    reader
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Failed to read {label}: {error}"))?;
    if bytes.len() as u64 > limit {
        return Err(format!(
            "{label} exceeds the {} MB decompressed safety limit",
            limit / 1_000_000
        ));
    }
    Ok(bytes)
}

#[derive(Default)]
pub(super) struct ParsedDocx {
    pub(super) markdown: String,
    /// `markdown` with only the headings whose style is named as English Word
    /// names it. A review knows its Word file by this text, so it doesn't
    /// change when more headings are recognized.
    pub(super) identity: String,
    pub(super) tables: Vec<Vec<Vec<String>>>,
    pub(super) equations: Vec<String>,
    /// What extraction left out, for the report as well as the text.
    pub(super) notes: Vec<String>,
}

fn read_docx_xml(path: &Path) -> Result<String, String> {
    read_docx_optional_xml(path, "word/document.xml")?
        .ok_or_else(|| "DOCX is missing word/document.xml".to_string())
}

/// Read one XML part with the bounded entry reader. `Ok(None)` means the part
/// is absent (footnotes/endnotes are optional); an oversized or malformed
/// present part is an error the caller decides how to survive.
fn read_docx_optional_xml(path: &Path, name: &str) -> Result<Option<String>, String> {
    let file = crate::safety::open_regular_file(path)?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|error| format!("Invalid DOCX archive: {error}"))?;
    let mut entry = match archive.by_name(name) {
        Ok(entry) => entry,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(error) => return Err(format!("Failed to open {name}: {error}")),
    };
    if entry.size() > MAX_DOCX_XML_BYTES {
        return Err(format!(
            "{name} exceeds the {} MB safety limit",
            MAX_DOCX_XML_BYTES / 1_000_000
        ));
    }
    let bytes = read_docx_entry_limited(&mut entry, MAX_DOCX_XML_BYTES, name)?;
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|error| format!("{name} is not valid UTF-8: {error}"))
}

/// A Word table cell as one Markdown table cell: its lines become `<br>` and
/// a literal pipe is escaped, so neither ends the row early.
fn markdown_cell(cell: Option<&String>) -> String {
    cell.map_or_else(String::new, |cell| {
        cell.replace('|', "\\|").replace('\n', "<br>")
    })
}

pub(super) fn parse_docx(path: &Path) -> Result<ParsedDocx, String> {
    let xml = read_docx_xml(path)?;
    // Without its styles a document only has fewer headings.
    let styles = read_docx_optional_xml(path, "word/styles.xml")
        .ok()
        .flatten()
        .map(|styles| super::docx_styles::headings(&styles))
        .unwrap_or_default();
    let body = super::docx_xml::body(&xml, &styles)?;
    let written = |level: fn(&super::docx_xml::Paragraph) -> Option<usize>| {
        let mut written = String::new();
        for paragraph in &body.paragraphs {
            let text = paragraph.text.trim();
            if text.is_empty() {
                continue;
            }
            if let Some(level) = level(paragraph) {
                written.push_str(&"#".repeat(level));
                written.push(' ');
            }
            written.push_str(text);
            written.push_str("\n\n");
        }
        written
    };
    let paragraphs = written(|paragraph| paragraph.heading.or(paragraph.outline));
    let identity = written(|paragraph| paragraph.heading);
    // What follows the document's own paragraphs.
    let mut markdown = String::new();

    let mut notes_out = Vec::new();
    let mut unreadable_symbols = body.unreadable_symbols;
    let tables = body.tables;
    if !tables.is_empty() {
        markdown.push_str(&format!("## {}\n\n", docx_text::TABLES));
        for (index, grid) in tables.iter().enumerate() {
            markdown.push_str(&format!("### Table {}\n\n", index + 1));
            let width = grid.iter().map(Vec::len).max().unwrap_or(0);
            if width == 0 {
                continue;
            }
            let first = &grid[0];
            markdown.push('|');
            for column in 0..width {
                markdown.push(' ');
                markdown.push_str(&markdown_cell(first.get(column)));
                markdown.push_str(" |");
            }
            markdown.push('\n');
            markdown.push('|');
            for _ in 0..width {
                markdown.push_str(" --- |");
            }
            markdown.push('\n');
            for row in grid.iter().skip(1) {
                markdown.push('|');
                for column in 0..width {
                    markdown.push(' ');
                    markdown.push_str(&markdown_cell(row.get(column)));
                    markdown.push_str(" |");
                }
                markdown.push('\n');
            }
            markdown.push('\n');
        }
    }

    // Footnotes and endnotes live in separate parts that word/document.xml
    // never references textually; without these sections they vanish from the
    // extraction entirely. A part that exists but cannot be read within
    // bounds costs its section, not the document — with an inline note, since
    // this stage has no other quality-note channel.
    for (name, heading, element) in [
        ("word/footnotes.xml", "Footnotes", "w:footnote"),
        ("word/endnotes.xml", "Endnotes", "w:endnote"),
    ] {
        let notes = read_docx_optional_xml(path, name).and_then(|part| {
            part.map(|xml| super::docx_xml::notes(&xml, element))
                .transpose()
        });
        match notes {
            Ok(Some(notes)) => {
                unreadable_symbols += notes.unreadable_symbols;
                if !notes.items.is_empty() {
                    markdown.push_str(&format!("## {heading}\n\n"));
                    for (index, item) in notes.items.iter().enumerate() {
                        markdown.push_str(&format!("{}. {item}\n", index + 1));
                    }
                    markdown.push('\n');
                }
                if notes.omitted > 0 {
                    let note = format!(
                        "{} {} omitted. Only the first {} are read.",
                        notes.omitted,
                        heading.to_lowercase(),
                        super::docx_xml::MAX_NOTES,
                    );
                    markdown.push_str(&format!("{}{note}\n\n", docx_text::REMARK));
                    notes_out.push(note);
                }
            }
            Ok(None) => {}
            Err(error) => {
                let note = format!("{heading} were omitted ({error}).");
                markdown.push_str(&format!("{}{note}\n\n", docx_text::REMARK));
                notes_out.push(note);
            }
        }
    }
    if unreadable_symbols > 0 {
        let note = if unreadable_symbols == 1 {
            "1 symbol in a font Pipeline cannot read is shown as \u{FFFD}.".to_string()
        } else {
            format!(
                "{unreadable_symbols} symbols in fonts Pipeline cannot read are shown as \u{FFFD}."
            )
        };
        markdown.push_str(&format!("{}{note}\n\n", docx_text::REMARK));
        notes_out.push(note);
    }

    let (equations, omitted) = super::docx_xml::equations(&xml, MAX_REPRESENTATION_BYTES, 1_000)?;
    if omitted > 0 {
        let note =
            format!("{omitted} equations exceeded the representation limits and were omitted.");
        markdown.push_str(&format!("\n{}{note}\n", docx_text::REMARK));
        notes_out.push(note);
    }
    Ok(ParsedDocx {
        identity: identity + &markdown,
        markdown: paragraphs + &markdown,
        tables,
        equations,
        notes: notes_out,
    })
}

pub fn extract_docx_text(path: &Path) -> Result<String, String> {
    docx_text_and_identity(path).map(|(text, _)| text)
}

/// The text of a Word file, and the text that reviews know the file by.
pub(crate) fn docx_text_and_identity(path: &Path) -> Result<(String, String), String> {
    let parsed = parse_docx(path)?;
    if parsed.markdown.trim().is_empty() {
        Err("DOCX extraction produced empty output".to_string())
    } else {
        Ok((parsed.markdown, parsed.identity))
    }
}

/// Media copied into the run, as (run-relative path, name, group), and notes
/// on the media left out.
pub(super) type MediaCopy = (Vec<(String, String, String)>, Vec<String>);

/// Images a Word or PowerPoint file holds that its bundle leaves out.
#[derive(Default)]
pub(super) struct SkippedMedia {
    pub(super) oversized: Vec<String>,
    pub(super) too_many: usize,
    pub(super) over_total: usize,
    pub(super) missing: Vec<String>,
}

impl SkippedMedia {
    pub(super) fn notes(
        &self,
        kind: &str,
        max_entry_bytes: u64,
        max_total_bytes: u64,
        max_files: usize,
    ) -> Vec<String> {
        fn names(names: &[String]) -> String {
            let mut listed = names.iter().take(5).cloned().collect::<Vec<_>>().join(", ");
            if names.len() > 5 {
                listed.push_str(&format!(" and {} more", names.len() - 5));
            }
            listed
        }
        let mut notes = Vec::new();
        if !self.oversized.is_empty() {
            notes.push(format!(
                "Left out {} {kind} image(s) larger than {} MB: {}.",
                self.oversized.len(),
                max_entry_bytes / 1_000_000,
                names(&self.oversized)
            ));
        }
        if self.too_many > 0 {
            notes.push(format!(
                "Left out {} {kind} image(s) past the first {max_files}.",
                self.too_many
            ));
        }
        if self.over_total > 0 {
            notes.push(format!(
                "Left out {} {kind} image(s) once the images reached {} MB in total.",
                self.over_total,
                max_total_bytes / 1_000_000
            ));
        }
        if !self.missing.is_empty() {
            notes.push(format!(
                "Left out {} {kind} image(s) the file refers to but does not contain: {}.",
                self.missing.len(),
                names(&self.missing)
            ));
        }
        notes
    }
}

pub(super) fn copy_docx_media_with_limits(
    path: &Path,
    run_dir: &Path,
    max_entry_bytes: u64,
    max_total_bytes: u64,
    max_files: usize,
    max_archive_entries: usize,
) -> Result<MediaCopy, String> {
    let file = crate::safety::open_regular_file(path)?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|error| format!("Invalid DOCX archive: {error}"))?;
    if archive.len() > max_archive_entries {
        return Err(format!(
            "DOCX archive contains {} entries; the safety limit is {max_archive_entries}",
            archive.len()
        ));
    }
    let destination = run_dir.join("artifacts/document/figures");
    let staging = tempfile::Builder::new()
        .prefix(".pipeline-docx-media-")
        .tempdir_in(run_dir)
        .map_err(|error| format!("Failed to create DOCX media staging directory: {error}"))?;
    let staged_destination = staging.path().join("figures");
    let mut added = Vec::new();
    let mut skipped = SkippedMedia::default();
    let mut total_bytes = 0u64;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| format!("Failed to inspect DOCX media: {error}"))?;
        let name = entry
            .name()
            .map_err(|error| format!("Invalid DOCX media name: {error}"))?
            .into_owned();
        if !name.starts_with("word/media/") || entry.is_dir() {
            continue;
        }
        let Some(file_name) = Path::new(&name)
            .file_name()
            .and_then(|value| value.to_str())
        else {
            continue;
        };
        if !matches!(
            Path::new(file_name)
                .extension()
                .and_then(|value| value.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase()
                .as_str(),
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg"
        ) {
            continue;
        }
        // A limit costs the images past it, never the document's text,
        // tables and equations.
        if added.len() >= max_files {
            skipped.too_many += 1;
            continue;
        }
        let remaining = max_total_bytes.saturating_sub(total_bytes);
        if entry.size() > max_entry_bytes {
            skipped.oversized.push(name);
            continue;
        }
        if entry.size() > remaining {
            skipped.over_total += 1;
            continue;
        }
        fs::create_dir_all(&staged_destination)
            .map_err(|error| format!("Failed to create DOCX media directory: {error}"))?;
        let safe_name = format!("{:03}_{}", added.len() + 1, file_name);
        let rel_path = format!("artifacts/document/figures/{safe_name}");
        let limit = max_entry_bytes.min(remaining);
        let staged_file = staged_destination.join(&safe_name);
        let mut output = fs::File::create(&staged_file)
            .map_err(|error| format!("Failed to stage DOCX media artifact: {error}"))?;
        let copied = std::io::copy(&mut (&mut entry).take(limit.saturating_add(1)), &mut output)
            .map_err(|error| format!("Failed to extract DOCX media: {error}"))?;
        if copied > limit {
            // The entry's recorded size understated it.
            drop(output);
            let _ = fs::remove_file(&staged_file);
            skipped.oversized.push(name);
            continue;
        }
        output
            .flush()
            .map_err(|error| format!("Failed to flush DOCX media artifact: {error}"))?;
        total_bytes = total_bytes.saturating_add(copied);
        added.push((rel_path, file_name.to_string(), "figures".to_string()));
    }
    if !added.is_empty() {
        let parent = destination
            .parent()
            .ok_or("DOCX media destination has no parent")?;
        fs::create_dir_all(parent)
            .map_err(|error| format!("Failed to create DOCX artifact directory: {error}"))?;
        if destination.exists() {
            return Err(format!(
                "DOCX media destination already exists: {}",
                crate::external_path::display_path(&destination)
            ));
        }
        fs::rename(&staged_destination, &destination)
            .map_err(|error| format!("Failed to publish DOCX media artifacts: {error}"))?;
    }
    let notes = skipped.notes("Word", max_entry_bytes, max_total_bytes, max_files);
    Ok((added, notes))
}

pub(super) fn copy_docx_media(path: &Path, run_dir: &Path) -> Result<MediaCopy, String> {
    copy_docx_media_with_limits(
        path,
        run_dir,
        MAX_DOCX_MEDIA_BYTES,
        MAX_DOCX_TOTAL_MEDIA_BYTES,
        MAX_DOCX_MEDIA_FILES,
        MAX_DOCX_ARCHIVE_ENTRIES,
    )
}

pub fn companion_pdf(source_path: &str) -> Option<PathBuf> {
    let source = Path::new(source_path);
    let resolved = if source.is_dir() {
        crate::pipeline::extract::find_main_tex(source)?
    } else {
        source.to_path_buf()
    };
    let source = resolved.as_path();
    if !source
        .extension()
        .and_then(|value| value.to_str())
        .is_some_and(|value| value.eq_ignore_ascii_case("tex"))
    {
        return None;
    }
    let parent = source.parent()?;
    let same_stem = source.with_extension("pdf");
    if same_stem.is_file() {
        return Some(same_stem);
    }
    for name in ["paper.pdf", "main.pdf", "manuscript.pdf"] {
        let candidate = parent.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}
