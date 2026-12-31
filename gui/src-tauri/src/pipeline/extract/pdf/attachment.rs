//! What a direct-API extraction call attaches. Each page range sends an
//! excerpt holding only its own pages, split from one shared parse of the
//! staged PDF and kept within the provider's attachment limits. The whole
//! file is sent instead only when it is itself within those limits; a call
//! that would exceed them is refused before anything is sent.

use std::path::Path;

/// `source` parsed at most once per extraction and shared by its range calls,
/// each of which splits its own copy. Holds None when the file isn't a
/// readable PDF.
type ParsedSource = std::sync::Arc<std::sync::OnceLock<Option<lopdf::Document>>>;

/// A PDF holding only pages `start..=end` of `source`, written beside it, so
/// a direct-API call sends the pages it transcribes rather than the whole
/// document. None when the file can't be split (for example, encrypted);
/// the caller then attaches the whole PDF only if it is within the limits.
#[cfg(test)]
fn page_excerpt(source: &Path, start: u32, end: u32) -> Option<tempfile::TempPath> {
    page_excerpt_from(source, &ParsedSource::default(), start, end)
}

/// `page_excerpt`, splitting a copy of `parsed`, which is filled from
/// `source` on first use. A copy equals a fresh parse of the same file.
fn page_excerpt_from(
    source: &Path,
    parsed: &ParsedSource,
    start: u32,
    end: u32,
) -> Option<tempfile::TempPath> {
    let mut document = parsed
        .get_or_init(|| lopdf::Document::load(source).ok())
        .clone()?;
    if document.is_encrypted() {
        return None;
    }
    let pages = document.get_pages();
    if !(start..=end).all(|page| pages.contains_key(&page)) {
        return None;
    }
    let outside = pages
        .keys()
        .copied()
        .filter(|page| !(start..=end).contains(page))
        .collect::<Vec<_>>();
    document.delete_pages(&outside);
    document.prune_objects();
    document.compress();
    let file = tempfile::Builder::new()
        .prefix(&format!("pages_{start}_{end}_"))
        .suffix(".pdf")
        .tempfile_in(source.parent()?)
        .ok()?;
    let path = file.into_temp_path();
    document.save(&path).ok()?;
    let written = lopdf::Document::load(&path).ok()?.get_pages().len();
    (written == (end - start + 1) as usize).then_some(path)
}

/// What one direct-API request may attach. Anthropic and OpenAI cap PDF
/// inputs at 100 pages per request, and base64 inflates the body by 4/3, so
/// the raw size stays well under their 32 MB request limit. Google's inline
/// path caps the raw PDF lower and has no page cap a paper reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct AttachLimits {
    pages: Option<usize>,
    bytes: u64,
}

impl AttachLimits {
    pub(super) fn for_provider(provider: &str) -> Self {
        match provider {
            "antigravity" => Self {
                pages: None,
                bytes: crate::pipeline::api_common::MAX_ATTACH_PDF_GOOGLE as u64,
            },
            _ => Self {
                pages: Some(100),
                bytes: 24 * 1024 * 1024,
            },
        }
    }

    fn admits(self, pages: usize, bytes: u64) -> bool {
        self.pages.is_none_or(|limit| pages <= limit) && bytes <= self.bytes
    }

    fn describe(self) -> String {
        let megabytes = self.bytes / 1024 / 1024;
        match self.pages {
            Some(pages) => format!("{pages} pages, {megabytes} MB"),
            None => format!("{megabytes} MB"),
        }
    }
}

fn file_bytes(path: &Path) -> u64 {
    std::fs::metadata(path).map_or(0, |meta| meta.len())
}

/// The staged PDF as range calls on a direct API attach it. Each range
/// attaches only its own pages, at most `LLM_CHUNK_MAX_PAGES`, split from one
/// shared parse. The whole file is sent instead only when it is within the
/// limits, so a document over them never goes in one request.
#[derive(Clone)]
pub(in crate::pipeline::extract) struct Attachment {
    parsed: ParsedSource,
    limits: AttachLimits,
    pages: usize,
    bytes: u64,
}

impl Attachment {
    /// Measure the staged PDF. One over the limits that cannot be split (an
    /// encrypted or unreadable file) is refused before the first model call,
    /// with the actual constraint rather than a provider error mid-run.
    pub(super) fn prepare(
        source: &Path,
        pages: usize,
        limits: AttachLimits,
    ) -> Result<Self, String> {
        let attachment = Self {
            parsed: ParsedSource::default(),
            limits,
            pages,
            bytes: file_bytes(source),
        };
        if attachment.whole_file_fits() {
            return Ok(attachment);
        }
        let splittable = attachment
            .parsed
            .get_or_init(|| lopdf::Document::load(source).ok())
            .as_ref()
            .is_some_and(|document| {
                !document.is_encrypted() && document.get_pages().len() == pages
            });
        if splittable {
            Ok(attachment)
        } else {
            Err(attachment.cannot_split())
        }
    }

    fn whole_file_fits(&self) -> bool {
        self.limits.admits(self.pages, self.bytes)
    }

    fn cannot_split(&self) -> String {
        format!(
            "This PDF ({} pages, {} MB) cannot be split into page ranges, and it is over \
             the direct-API attachment limits for LLM extraction ({}). \
             Use a CLI provider, or choose Full Parser or Text layer to read the PDF.",
            self.pages,
            self.bytes / 1024 / 1024,
            self.limits.describe()
        )
    }

    fn too_large(&self, start: u32, end: u32, bytes: u64) -> String {
        let pages = if start == end {
            format!("Page {start} of this PDF is")
        } else {
            format!("Pages {start}-{end} of this PDF are")
        };
        format!(
            "{pages} {:.1} MB as an excerpt, over the {} MB direct-API attachment limit for \
             LLM extraction. Use a CLI provider, or choose Full Parser or Text layer to read the PDF.",
            bytes as f64 / (1024.0 * 1024.0),
            self.limits.bytes / 1024 / 1024
        )
    }

    /// What one range call attaches: its excerpt when that is within the
    /// byte limit, otherwise the whole file (None) when that is within the
    /// limits. Otherwise the call is refused before anything is sent.
    pub(super) fn for_range(
        &self,
        source: &Path,
        start: u32,
        end: u32,
    ) -> Result<Option<tempfile::TempPath>, String> {
        let excerpt = (start > 0 && end >= start)
            .then(|| page_excerpt_from(source, &self.parsed, start, end))
            .flatten();
        let oversized = match excerpt {
            Some(excerpt) => {
                let bytes = file_bytes(&excerpt);
                if bytes <= self.limits.bytes {
                    return Ok(Some(excerpt));
                }
                Some(bytes)
            }
            None => None,
        };
        if self.whole_file_fits() {
            return Ok(None);
        }
        Err(match oversized {
            Some(bytes) => self.too_large(start, end, bytes),
            None => self.cannot_split(),
        })
    }

    /// Split `ranges`, down to single pages, until each one's excerpt is
    /// within the byte limit. An excerpt is practically never larger than its
    /// file, so a file within that limit keeps its ranges unmeasured; each
    /// call still checks its own excerpt before sending it.
    fn fit_ranges(&self, source: &Path, ranges: &[(u32, u32)]) -> Result<Vec<(u32, u32)>, String> {
        if self.bytes <= self.limits.bytes {
            return Ok(ranges.to_vec());
        }
        let mut fitted = Vec::new();
        let mut pending: Vec<(u32, u32)> = ranges.iter().rev().copied().collect();
        while let Some((start, end)) = pending.pop() {
            let Some(excerpt) = page_excerpt_from(source, &self.parsed, start, end) else {
                return Err(self.cannot_split());
            };
            let bytes = file_bytes(&excerpt);
            if bytes <= self.limits.bytes {
                fitted.push((start, end));
            } else if start == end {
                return Err(self.too_large(start, end, bytes));
            } else {
                let middle = start + (end - start) / 2;
                pending.push((middle + 1, end));
                pending.push((start, middle));
            }
        }
        Ok(fitted)
    }
}

/// `ranges`, fitted to the attachment byte limit when the PDF is attached.
pub(super) async fn fitted_ranges(
    attachment: Option<&Attachment>,
    source: &Path,
    ranges: Vec<(u32, u32)>,
) -> Result<Vec<(u32, u32)>, String> {
    let Some(attachment) = attachment.cloned() else {
        return Ok(ranges);
    };
    let source = source.to_path_buf();
    crate::run_scope::spawn_blocking(move || attachment.fit_ranges(&source, &ranges))
        .await
        .map_err(|error| format!("PDF excerpt task failed: {error}"))?
}

#[cfg(test)]
mod tests {
    use super::super::llm::LLM_CHUNK_MAX_PAGES;
    use super::super::page_quality::llm_initial_ranges;
    use super::*;

    /// A PDF whose page n shows the text "Page n".
    fn numbered_pdf(pages: u32) -> Vec<u8> {
        use lopdf::{dictionary, Document, Object, Stream};
        let mut document = Document::with_version("1.5");
        let pages_id = document.new_object_id();
        let font = document.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
        });
        let kids = (1..=pages)
            .map(|page| {
                let content = format!("BT /F1 18 Tf 72 720 Td (Page {page}) Tj ET");
                let contents =
                    document.add_object(Stream::new(dictionary! {}, content.into_bytes()));
                Object::Reference(document.add_object(dictionary! {
                    "Type" => "Page",
                    "Parent" => pages_id,
                    "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
                    "Contents" => contents,
                    "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
                }))
            })
            .collect::<Vec<_>>();
        document.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Kids" => kids, "Count" => pages,
            }),
        );
        let catalog = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        document.trailer.set("Root", catalog);
        let mut bytes = Vec::new();
        document.save_to(&mut bytes).unwrap();
        bytes
    }

    #[test]
    fn a_range_call_attaches_only_its_own_pages() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("input.pdf");
        std::fs::write(&source, numbered_pdf(20)).unwrap();
        let excerpt = page_excerpt(&source, 9, 12).unwrap();
        let mut document = lopdf::Document::load(&excerpt).unwrap();
        document.decompress();
        let pages = document.get_pages();
        assert_eq!(pages.len(), 4);
        let first = document.get_page_content(pages[&1]);
        assert!(String::from_utf8_lossy(&first).contains("Page 9"));
        let last = document.get_page_content(pages[&4]);
        assert!(String::from_utf8_lossy(&last).contains("Page 12"));
        assert!(
            std::fs::metadata(&excerpt).unwrap().len() < std::fs::metadata(&source).unwrap().len()
        );
        // Ranges outside the document, and files that aren't PDFs, cannot be
        // split; the whole file is attached instead only within the limits.
        assert!(page_excerpt(&source, 19, 21).is_none());
        std::fs::write(&source, b"not a pdf").unwrap();
        assert!(page_excerpt(&source, 1, 1).is_none());
        // The excerpt is removed when the call is done with it.
        let path = excerpt.to_path_buf();
        drop(excerpt);
        assert!(!path.exists());
    }

    const API: AttachLimits = AttachLimits {
        pages: Some(100),
        bytes: 24 * 1024 * 1024,
    };

    #[test]
    fn a_long_pdf_is_refused_for_attachment_only_when_it_cannot_be_split() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("input.pdf");
        std::fs::write(&source, numbered_pdf(120)).unwrap();
        let attachment = Attachment::prepare(&source, 120, API).unwrap();
        // Every range then attaches only its own pages, from the same parse.
        for (start, end) in llm_initial_ranges(&vec![10; 120]) {
            let excerpt = attachment.for_range(&source, start, end).unwrap().unwrap();
            let pages = lopdf::Document::load(&excerpt).unwrap().get_pages().len();
            assert!(pages <= LLM_CHUNK_MAX_PAGES, "pages {start}-{end}");
        }

        // A file that cannot be split, such as an encrypted one, is refused.
        use lopdf::dictionary;
        let mut document = lopdf::Document::load_mem(&numbered_pdf(120)).unwrap();
        document.trailer.set(
            "Encrypt",
            dictionary! {
                "Filter" => "Standard", "V" => 1, "R" => 2, "P" => -4,
                "O" => lopdf::Object::string_literal(vec![1u8; 32]),
                "U" => lopdf::Object::string_literal(vec![2u8; 32]),
            },
        );
        document.save(&source).unwrap();
        let refusal = Attachment::prepare(&source, 120, API).err().unwrap();
        assert!(refusal.contains("cannot be split"), "{refusal}");
        assert!(refusal.contains("(100 pages, 24 MB)"), "{refusal}");
        // A short document needs no split.
        std::fs::write(&source, b"not a pdf").unwrap();
        assert!(Attachment::prepare(&source, 12, API).is_ok());
        // Google has no page cap a paper reaches, only a lower size cap.
        let google = AttachLimits::for_provider("antigravity");
        assert!(google.admits(1_500, 1024));
        assert!(!google.admits(1, 15 * 1024 * 1024));
        assert_eq!(AttachLimits::for_provider("claude"), API);
        assert_eq!(AttachLimits::for_provider("codex"), API);
    }

    #[test]
    fn a_pdf_over_the_limits_is_never_attached_whole_when_an_excerpt_fails() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("input.pdf");
        std::fs::write(&source, numbered_pdf(120)).unwrap();
        // Lopdf parsed the file at the attachment check, but splitting it
        // fails at the range call, for example on a malformed page tree.
        let unsplittable = |pages| {
            let parsed = ParsedSource::default();
            parsed.set(None).unwrap();
            Attachment {
                parsed,
                limits: API,
                pages,
                bytes: file_bytes(&source),
            }
        };
        let refusal = unsplittable(120).for_range(&source, 9, 16).unwrap_err();
        assert!(refusal.contains("cannot be split"), "{refusal}");
        // A document within the limits is still attached whole, as before.
        assert!(unsplittable(60)
            .for_range(&source, 9, 16)
            .unwrap()
            .is_none());
    }

    #[test]
    fn excerpts_over_the_size_limit_are_split_down_to_single_pages() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("input.pdf");
        std::fs::write(&source, numbered_pdf(8)).unwrap();
        let size = |start, end| file_bytes(&page_excerpt(&source, start, end).unwrap());
        let with_limit = |bytes| Attachment {
            parsed: ParsedSource::default(),
            limits: AttachLimits {
                pages: Some(100),
                bytes,
            },
            pages: 8,
            bytes: file_bytes(&source),
        };
        // Two pages fit, three do not.
        let attachment = with_limit((size(1, 2) + size(1, 3)) / 2);
        assert!(attachment.bytes > attachment.limits.bytes);
        assert_eq!(
            attachment.fit_ranges(&source, &[(1, 8)]).unwrap(),
            [(1, 2), (3, 4), (5, 6), (7, 8)]
        );
        // A range call checks its own excerpt before anything is sent.
        assert!(attachment.for_range(&source, 3, 4).unwrap().is_some());
        let refusal = attachment.for_range(&source, 1, 8).unwrap_err();
        assert!(refusal.contains("Pages 1-8 of this PDF are"), "{refusal}");
        // A single page over the limit cannot be sent at all.
        let refusal = with_limit(size(1, 1) / 2)
            .fit_ranges(&source, &[(1, 8)])
            .unwrap_err();
        assert!(refusal.contains("Page 1 of this PDF is"), "{refusal}");
        assert!(refusal.contains("attachment limit"), "{refusal}");
        // A file within the byte limit keeps its planned ranges.
        let roomy = with_limit(24 * 1024 * 1024);
        assert_eq!(
            roomy.fit_ranges(&source, &[(1, 8), (9, 9)]).unwrap(),
            [(1, 8), (9, 9)]
        );
    }

    #[test]
    fn ranges_split_copies_of_one_shared_parse() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("input.pdf");
        std::fs::write(&source, numbered_pdf(20)).unwrap();
        let parsed = ParsedSource::default();
        let read = |path: tempfile::TempPath| std::fs::read(&path).unwrap();
        for (start, end) in [(9, 12), (1, 8), (9, 12), (19, 21), (17, 20)] {
            let shared = page_excerpt_from(&source, &parsed, start, end).map(read);
            let fresh = page_excerpt(&source, start, end).map(read);
            assert_eq!(shared, fresh, "pages {start}-{end}");
        }
        // Later ranges split the first parse rather than reading the file again.
        std::fs::write(&source, b"not a pdf").unwrap();
        assert!(page_excerpt_from(&source, &parsed, 1, 1).is_some());
        assert!(page_excerpt(&source, 1, 1).is_none());
    }
}
