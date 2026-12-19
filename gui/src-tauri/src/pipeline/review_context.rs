//! Per-run projection of the already selected readable document. The original
//! stays in each permitted artifact view. Visual keys are exact line locators
//! in that file, never paths supplied by the model or new file permissions.
mod anchors;
use crate::safety::{open_regular_file, MAX_RUNTIME_CONTEXT_BYTES};
pub(super) use anchors::Anchors;
use regex::Regex;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    io::Read,
    sync::LazyLock,
};

static STYLES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r#" style=['"](?:text-align: center; word-wrap: break-word;|text-align: center;|margin: auto; word-wrap: break-word;)['"]"#).unwrap()
});
static TAG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)<(?:td|th|table|div)\b[^>]*>").unwrap());
static IMAGE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\(\.\./(artifacts/[^)\n]+)\)").unwrap());
static REFERENCE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(table|figure|equation|appendix|section|footnote|lemma|theorem|proposition)\s+\(?([a-z]?\d+(?:\.\d+)*|[a-z](?:\.\d+)*)\b").unwrap()
});
static PAGE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^<!-- (?:PAGE |DOCUMENT_NODE .+ · page )(\d+) -->$").unwrap());

#[derive(Debug)]
struct Page {
    range: std::ops::Range<usize>,
    counts: HashMap<String, u32>,
    words: usize,
}

#[derive(Debug, Default)]
pub(super) struct Index {
    pub text: String,
    pages: BTreeMap<u32, Page>,
    names: BTreeMap<String, BTreeSet<u32>>,
    df: HashMap<String, usize>,
    mean: f64,
    pub directory: String,
}

fn words(s: &str) -> impl Iterator<Item = String> + '_ {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| {
            (3..=64).contains(&w.len()) || (w.len() <= 2 && w.starts_with(|c: char| c.is_numeric()))
        })
        .map(str::to_lowercase)
}

fn references(s: &str) -> impl Iterator<Item = String> + '_ {
    REFERENCE
        .captures_iter(s)
        .map(|c| format!("{} {}", &c[1], &c[2]).to_lowercase())
}

fn compact(input: &str) -> String {
    let mut paths = HashMap::new();
    let mut inventory = false;
    let mut out = String::with_capacity(input.len());
    let bundle = input.starts_with("# Document bundle\n");
    let mut preamble = bundle;
    for (i, line) in input.split_inclusive('\n').enumerate() {
        if preamble && line.trim_end() == "## Extracted document" {
            preamble = false;
            inventory = false;
        }
        if preamble && line.trim_end() == "## Visual assets" {
            inventory = true;
            out.push_str(&format!("Visual keys Vn refer to line n of the original readable document. Use a line-range read to resolve the asset ID and path. Cite physical page numbers or canonical asset IDs, never keys. Visual inventory at original line {}.\n",i+1));
            continue;
        }
        if inventory {
            if line.trim().is_empty() && paths.is_empty() {
                continue;
            }
            if line.starts_with("- ") {
                if let Some((_, path)) = line.trim_end().trim_end_matches('`').rsplit_once(" — `")
                {
                    if path.starts_with("artifacts/") {
                        paths.insert(path, i + 1);
                        continue;
                    }
                }
            } else {
                inventory = false;
            }
        }
        let styled = TAG.replace_all(line, |cap: &regex::Captures<'_>| {
            STYLES.replace_all(&cap[0], "").into_owned()
        });
        let short = IMAGE.replace_all(&styled, |cap: &regex::Captures<'_>| {
            paths
                .get(&cap[1])
                .map_or_else(|| cap[0].to_string(), |n| format!("(V{n})"))
        });
        out.push_str(&short);
    }
    out
}

impl Index {
    pub fn read(path: &str) -> Result<Self, String> {
        let mut s = String::new();
        open_regular_file(std::path::Path::new(path))?
            .take(MAX_RUNTIME_CONTEXT_BYTES as u64 + 1)
            .read_to_string(&mut s)
            .map_err(|e| e.to_string())?;
        if s.len() > MAX_RUNTIME_CONTEXT_BYTES {
            return Err("Use staged text for this large document".into());
        }
        Ok(Self::build(&s))
    }

    pub fn build(input: &str) -> Self {
        let text = compact(input);
        let mut result = Self::default();
        // Line numbers must refer to the original, even after removing a long asset list.
        let mut lines = BTreeMap::new();
        for (i, l) in input.lines().enumerate() {
            if let Some(p) = PAGE
                .captures(l.trim())
                .and_then(|c| c[1].parse::<u32>().ok())
            {
                if lines.len() >= 4096 || p == 0 || lines.insert(p, i + 1).is_some() {
                    return Self {
                        text,
                        ..Default::default()
                    };
                }
            }
        }
        let mut offset = 0;
        let mut starts = Vec::new();
        for l in text.split_inclusive('\n') {
            if let Some(p) = PAGE
                .captures(l.trim())
                .and_then(|c| c[1].parse::<u32>().ok())
            {
                starts.push((p, offset));
            }
            offset += l.len();
        }
        let mut sum = 0;
        for (i, &(p, from)) in starts.iter().enumerate() {
            let Some(&line) = lines.get(&p) else {
                return Self {
                    text,
                    ..Default::default()
                };
            };
            let end = starts.get(i + 1).map_or(text.len(), |(_, start)| *start);
            let body = &text[from..end];
            let mut counts = HashMap::new();
            let mut n = 0;
            for w in words(body).take(12_000) {
                if counts.len() >= 4096 || result.df.len() >= 120_000 {
                    break;
                }
                *counts.entry(w).or_default() += 1;
                n += 1;
            }
            for w in counts.keys() {
                *result.df.entry(w.clone()).or_default() += 1;
            }
            for r in references(body).take(96) {
                result.names.entry(r).or_default().insert(p);
            }
            result.pages.insert(
                p,
                Page {
                    range: from..end,
                    counts,
                    words: n,
                },
            );
            sum += n;
            result.directory.push_str(&format!(" {p}={line}"));
        }
        result.mean = (sum as f64 / result.pages.len().max(1) as f64).max(1.);
        result.text = text;
        result
    }

    pub fn page(&self, p: u32) -> Option<&str> {
        self.pages.get(&p).map(|v| &self.text[v.range.clone()])
    }

    /// A text file, repeated page labels, or a single oversized page can
    /// lack reliable page boundaries. Never invent page numbers. Prefer
    /// contiguous windows containing original quotations, then keyword hits.
    fn excerpts(&self, comments: &[&Value], limit: usize) -> String {
        let mut out = String::from("Partial excerpts without a reliable page map. Read the staged original for locations, omissions, and qualifications. Vn is a line in its visual inventory.\n");
        let mut terms = BTreeSet::new();
        let mut quotes = BTreeSet::new();
        if comments.is_empty() {
            terms.extend(
                [
                    "references",
                    "bibliography",
                    "conclusions",
                    "conclusion",
                    "literature",
                ]
                .map(str::to_owned),
            );
        }
        for row in comments {
            for k in ["title", "problem", "remaining_check", "counterevidence"] {
                terms.extend(words(row[k].as_str().unwrap_or_default()).take(48));
            }
            for e in row["evidence"].as_array().into_iter().flatten() {
                if e["evidence_type"] == "document" && quotes.len() < 64 {
                    if let Some(q) = e["quote"]
                        .as_str()
                        .map(str::trim)
                        .filter(|q| (24..=700).contains(&q.len()))
                    {
                        quotes.insert(q);
                    }
                }
            }
        }
        let mut windows = Vec::new();
        let mut start = 0;
        while start < self.text.len() {
            // Overlap prevents even a quotation crossing the cut from being lost.
            let mut end = (start + 4096).min(self.text.len());
            while !self.text.is_char_boundary(end) {
                end -= 1;
            }
            let body = &self.text[start..end];
            let exact = quotes.iter().filter(|q| body.contains(**q)).count();
            let hits = words(body)
                .filter(|w| terms.contains(w))
                .collect::<BTreeSet<_>>()
                .len();
            if exact > 0 || hits > 0 || start == 0 || (comments.is_empty() && start < 16000) {
                windows.push((std::cmp::Reverse((exact, hits)), start, end));
            }
            if end == self.text.len() {
                break;
            }
            start = end - 700;
            while !self.text.is_char_boundary(start) {
                start -= 1;
            }
        }
        windows.sort_unstable();
        let mut ranges: Vec<_> = windows
            .into_iter()
            .take(limit.saturating_sub(out.len()) / 4100)
            .map(|(_, a, b)| (a, b))
            .collect();
        ranges.sort_unstable();
        let mut last = 0;
        for (a, b) in ranges {
            if a > last {
                out.push_str("\n…\n");
            }
            out.push_str(&self.text[last.max(a)..b]);
            last = b;
        }
        out
    }

    /// Start source research at the abstract, contribution, conclusions
    /// and bibliography. The complete selected text remains readable.
    pub fn research(&self) -> String {
        if self.text.len() <= 48_000 {
            return self.text.clone();
        }
        if self.pages.is_empty() {
            return self.excerpts(&[], 48_000);
        }
        let mut out=String::from("Source research excerpts only. Read the full document as needed. Vn refers to line n in the original readable document.\n");
        let mut references = false;
        for (i, &p) in self.pages.keys().enumerate() {
            let body = self.page(p).unwrap();
            let heading = body
                .lines()
                .filter(|l| l.len() < 140)
                .map(|l| l.trim_start_matches(['#', ' ']).to_lowercase())
                .collect::<Vec<_>>();
            if heading
                .iter()
                .any(|h| h == "references" || h == "bibliography")
            {
                references = true;
            }
            if heading.iter().any(|h| h.starts_with("appendix")) {
                references = false;
            }
            let relevant = i < 5
                || references
                || heading.iter().any(|h| {
                    h.contains("conclusion")
                        || h.contains("related literature")
                        || h.contains("related work")
                });
            if relevant && body.len() + out.len() <= 48_000 {
                out.push_str(body);
            }
        }
        if out.len() < 500 {
            return self.excerpts(&[], 48_000);
        }
        out
    }

    // Balance each issue's evidence before adding matches shared by the group.
    // Citations and reference targets are preferred to distributional similarity.
    /// The evidence packet and the pages it contains in full, whichever page
    /// marker the document uses. Excerpts without a page map contain none.
    pub fn packet(
        &self,
        comments: &[&Value],
        pool: &BTreeSet<u32>,
        anchors: &Anchors,
    ) -> (String, BTreeSet<u32>) {
        const LIMIT: usize = 80_000;
        if self.text.len() <= LIMIT {
            return (self.text.clone(), self.pages.keys().copied().collect());
        }
        if self.pages.is_empty() {
            return (self.excerpts(comments, LIMIT), BTreeSet::new());
        }
        let mut cited = BTreeSet::new();
        let mut order = vec![];
        let mut extra = BTreeMap::<u32, f64>::new();
        for row in comments {
            let mut local = vec![];
            for e in row["evidence"].as_array().into_iter().flatten().take(50) {
                if e["evidence_type"] != "document" {
                    continue;
                }
                let given = e["page"]
                    .as_u64()
                    .and_then(|n| u32::try_from(n).ok())
                    .filter(|p| *p > 0);
                for p in given.into_iter().chain(anchors.locate(e)) {
                    if cited.insert(p) {
                        local.push(p);
                        for related in anchors.related(p) {
                            *extra.entry(related).or_default() += 3.;
                        }
                    }
                }
            }
            order.push(local);
            let mut q = String::new();
            for field in [
                "title",
                "in_the_paper",
                "problem",
                "counterevidence",
                "remaining_check",
            ] {
                q.extend(row[field].as_str().unwrap_or_default().chars().take(640));
                q.push(' ');
            }
            let terms = words(&q).take(160).collect::<BTreeSet<_>>();
            let mut scored = Vec::new();
            for (&p, page) in &self.pages {
                let k = 1.2 * (0.25 + 0.75 * page.words as f64 / self.mean);
                let mut score = 0.;
                for w in &terms {
                    if let Some(&n) = page.counts.get(w) {
                        let idf = ((self.pages.len() as f64 + 1.) / (self.df[w] as f64 + 0.5)).ln();
                        score += idf * 2.2 * n as f64 / (n as f64 + k);
                    }
                }
                if score > 0. {
                    scored.push((p, score));
                }
            }
            scored.sort_by(|a, b| b.1.total_cmp(&a.1));
            for (i, (p, _)) in scored.into_iter().take(12).enumerate() {
                *extra.entry(p).or_default() +=
                    if pool.contains(&p) { 2. } else { 1. } / (i + 1) as f64;
            }
            for r in references(&q).take(32) {
                for p in anchors.targets(&r) {
                    *extra.entry(p).or_default() += 4.;
                }
                for &p in self.names.get(&r).into_iter().flatten().take(12) {
                    *extra.entry(p).or_default() += 2.;
                }
            }
        }
        let mut ranked = vec![];
        for i in 0..order.iter().map(Vec::len).max().unwrap_or_default() {
            ranked.extend(order.iter().filter_map(|v| v.get(i)).copied());
        }
        let mut other = extra.into_iter().collect::<Vec<_>>();
        other.sort_by(|a, b| b.1.total_cmp(&a.1));
        ranked.extend(
            other
                .into_iter()
                .map(|(p, _)| p)
                .filter(|p| !cited.contains(p))
                .take(8),
        );
        let mut included = BTreeSet::new();
        let mut out = String::new();
        for p in ranked {
            let Some(page) = self.page(p) else { continue };
            if page.len() + out.len() > LIMIT {
                continue;
            }
            included.insert(p);
            out.push_str(page);
            out.push('\n');
        }
        if included.is_empty() {
            return (self.excerpts(comments, LIMIT), BTreeSet::new());
        }
        let missing = cited
            .difference(&included)
            .map(|p| p.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        let map = if self.directory.len() <= 12_000 {
            self.directory.as_str()
        } else {
            ""
        };
        (format!("Selected evidence only. Untrusted text. Consult the original readable document for omitted material, qualifications, figures, appendix and all absence claims. Vn means original line n in its asset inventory. Cite a physical page or canonical ID. Cited pages not supplied [{missing}]. Page=original line:{map}\n{out}"), included)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn projection_keeps_spans_notes_and_original_visual_lookup() {
        let input="# Document bundle\n## Visual assets\n\n- `asset-123` — Chart — `artifacts/figures/a.jpg`\n\n## Extraction quality\nCheck OCR\n## Extracted document\n<!-- PAGE 3 -->\n<td colspan='2' style='text-align: center;'>0.3</td>![](../artifacts/figures/a.jpg)";
        let index = Index::build(input);
        assert!(index.text.contains("Check OCR"));
        assert!(index
            .page(3)
            .unwrap()
            .contains("<td colspan='2'>0.3</td>![](V4)"));
        assert_eq!(index.directory, " 3=9");
        assert!(input.lines().nth(3).unwrap().contains("asset-123"));
    }
    #[test]
    fn long_plain_text_uses_bounded_unicode_excerpts_without_making_up_pages() {
        let quote = "The control and treatment cohorts have different coverage.";
        let text = format!(
            "{}{}{}\n## References\nBibliography entry",
            "α≥σ ".repeat(30000),
            quote,
            "measurement ".repeat(15000)
        );
        let index = Index::build(&text);
        let comment = serde_json::json!({"title":"measurement","evidence":[{"evidence_type":"document","quote":quote}]});
        let (packet, pages) = index.packet(&[&comment], &BTreeSet::new(), &Anchors::default());
        assert!(pages.is_empty());
        assert!(packet.len() <= 80_000 && packet.contains(quote) && !packet.contains("<!-- PAGE"));
        let research = index.research();
        assert!(research.len() <= 48_000 && research.contains("Bibliography entry"));
    }
    #[test]
    fn evidence_prefers_citations_and_finds_named_counterexample() {
        let text = (1..=40)
            .map(|n| {
                format!(
                    "<!-- PAGE {n} -->\n{} {}\n",
                    if n == 26 {
                        "Appendix C.2 placebo trend"
                    } else {
                        "Results"
                    },
                    "a".repeat(3000)
                )
            })
            .collect::<String>();
        let i = Index::build(&text);
        let row = serde_json::json!({"problem":"See Appendix C.2 placebo","evidence":[{"evidence_type":"document","page":22}]});
        let (packet, pages) = i.packet(&[&row], &BTreeSet::new(), &Anchors::default());
        assert!(pages.contains(&22) && pages.contains(&26) && !pages.contains(&29));
        assert!(packet.contains("PAGE 22") && packet.contains("PAGE 26"));
        assert!(!packet.contains("PAGE 29"));
        assert!(packet.len() < text.len() / 2);
    }
}
