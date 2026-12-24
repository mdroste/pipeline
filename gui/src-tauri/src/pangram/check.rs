//! One Pangram Check, from the readable document to the saved report.
//!
//! The order matters: everything that can stop a check happens before its
//! receipt is written, and the receipt is on disk before the text leaves. From
//! then on the check only ever collects.

use super::client::{self, Answer, Collected, Submitted};
use super::place::{self, Piece};
use super::receipt::{Receipt, Receipts, State};
use super::text::{self, Selection};
use super::{cost, layout, MIN_WORDS};
use crate::models::{
    PangramLabel, PangramParagraph, PangramPiece, PangramPlacement, PangramReport, PangramSection,
    PangramSegment,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::time::Duration;

/// Marks the record this module writes, so a finished run is recognized.
const STAGE: &str = "pangram-check-v1";
/// How long Pangram gets before the review stops waiting. The result can
/// still be collected later.
const PATIENCE: Duration = Duration::from_secs(10 * 60);
const TRIES: usize = 4;

/// What New review fixed when it showed the price.
#[derive(Debug, Clone, Default, Deserialize)]
pub(super) struct Options {
    #[serde(default)]
    pub approval: String,
    #[serde(default)]
    pub appendices: bool,
    #[serde(default)]
    pub max_words: usize,
}

pub(super) struct Request<'a> {
    pub options: Options,
    pub source: &'a str,
    /// How the document was read.
    pub method: &'a str,
    /// The review this check belongs to.
    pub run: &'a str,
    pub key: &'a str,
    pub api: &'a str,
    pub receipts: &'a Receipts,
    /// The most this review may spend, when Settings has a limit.
    pub limit: Option<f64>,
    /// Between questions to Pangram; tests shorten it.
    pub pause: Duration,
}

fn number(words: usize) -> String {
    let digits = words.to_string();
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

/// A saved report of this check, when the review that has it is still here.
type Saved<'a> = &'a (dyn Fn(&str) -> Option<Value> + Sync);

pub(super) async fn run(request: Request<'_>, saved: Saved<'_>) -> Result<Value, String> {
    let hash_of =
        |selection: &Selection| format!("{:x}", Sha256::digest(selection.text.as_bytes()));
    let receipts = request.receipts;
    let approval = &request.options.approval;
    let receipt = receipts.find(approval)?;
    let source = layout::document(request.source);
    let mut selection = text::select(source, request.method, request.options.appendices);
    if let Some(receipt) = receipt.as_ref().filter(|r| r.text != hash_of(&selection)) {
        // Earlier versions sent a Word file's text with its table cells, and
        // read every document with Pipeline's description above it. The text
        // that was sent is the one the labels are for.
        let earlier = [request.method, ""]
            .map(|method| text::select(request.source, method, request.options.appendices))
            .into_iter()
            .find(|earlier| receipt.text == hash_of(earlier));
        selection = earlier.unwrap_or(selection);
    }
    let words = selection.words();
    if words < MIN_WORDS {
        return Err(format!(
            "Pangram needs at least {MIN_WORDS} words, and Pipeline found {words} it could send. Tables, figures, equations, and references are left out."
        ));
    }
    let hash = hash_of(&selection);
    let task = match receipt {
        Some(receipt) => {
            // An approval was given for one text. A resumed review reads its
            // saved copy, so a difference means something else changed.
            if receipt.text != hash {
                return Err(
                    "The text changed after this check was sent. Start a new review to check it."
                        .into(),
                );
            }
            match receipt.state {
                State::Done => {
                    if let Some(value) = saved(&receipt.run) {
                        return Ok(value);
                    }
                    receipt.task
                }
                State::Sent => receipt.task,
                State::Sending => {
                    return Err("Pipeline closed, or lost its connection, while it was sending this text, so Pangram may have charged for it. Look at your usage on Pangram’s website before you start a new review.".into())
                }
                State::Failed => {
                    return Err("Pangram couldn’t finish this check. Start a new review to try again.".into())
                }
            }
        }
        None => {
            if super::mixes_columns(source, request.method) {
                return Err(super::two_columns());
            }
            if words > request.options.max_words {
                return Err(format!(
                    "This paper has {} words to check, more than the {} New review counted, so nothing was sent. Start the review again with a different PDF reading method, or as LaTeX or Word.",
                    number(words),
                    number(request.options.max_words)
                ));
            }
            if let Some(limit) = request.limit.filter(|limit| cost(words) > *limit) {
                return Err(format!(
                    "This check costs about ${:.2}, more than your ${limit:.2} limit for a review, so nothing was sent. Change the limit in Settings → Reviews.",
                    cost(words)
                ));
            }
            send(&request, &selection, words, hash.clone()).await?
        }
    };
    let (answer, raw) = wait(&request, &task).await?;
    let report = report(&selection, &answer, &request.options, words, &task);
    let mut receipt = receipts.find(approval)?.ok_or("Missing receipt")?;
    receipt.state = State::Done;
    receipt.run = request.run.to_string();
    // The result is in hand. Failing to note that only means asking again.
    let _ = receipts.save(&receipt);
    receipts.prune();
    let markdown = markdown(&report);
    Ok(json!({
        "stage": STAGE,
        "report": report,
        "response": raw,
        crate::pipeline::analyzers::REPORT_MARKDOWN_KEY: markdown,
    }))
}

async fn send(
    request: &Request<'_>,
    selection: &Selection,
    words: usize,
    hash: String,
) -> Result<String, String> {
    let mut receipt = Receipt {
        approval: request.options.approval.clone(),
        state: State::Sending,
        task: String::new(),
        text: hash,
        words,
        appendices: request.options.appendices,
        run: request.run.to_string(),
        created: chrono::Utc::now().to_rfc3339(),
    };
    request.receipts.save(&receipt)?;
    let mut tries = 0;
    loop {
        tries += 1;
        match client::submit(request.api, request.key, &selection.text).await? {
            Submitted::Task(task) => {
                receipt.state = State::Sent;
                receipt.task = task.clone();
                // Without the number, a restart couldn't collect the result.
                // This review still can, so it goes on.
                let _ = request.receipts.save(&receipt);
                return Ok(task);
            }
            Submitted::Busy(wait) if tries < TRIES => {
                tokio::time::sleep(wait.min(request.pause * 60)).await;
            }
            Submitted::Busy(_) => {
                request.receipts.forget(&receipt.approval);
                return Err("Pangram is getting too many requests. Nothing was sent. Wait a minute and try again.".into());
            }
            Submitted::Refused(reason) => {
                request.receipts.forget(&receipt.approval);
                return Err(reason);
            }
            Submitted::Unknown => {
                return Err("Pangram didn’t answer after Pipeline sent the text, so it may have charged for this check. Look at your usage on Pangram’s website before you start a new review.".into());
            }
        }
    }
}

async fn wait(request: &Request<'_>, task: &str) -> Result<(Box<Answer>, Value), String> {
    let started = tokio::time::Instant::now();
    let mut pause = request.pause;
    let mut problem = String::new();
    while started.elapsed() < PATIENCE {
        match client::collect(request.api, request.key, task).await {
            Ok(Collected::Done(answer, raw)) => return Ok((answer, raw)),
            Ok(Collected::Working) => problem.clear(),
            Ok(Collected::Failed) => {
                if let Some(mut receipt) = request.receipts.find(&request.options.approval)? {
                    receipt.state = State::Failed;
                    let _ = request.receipts.save(&receipt);
                }
                return Err("Pangram started this check but couldn’t finish it. Look at your credits on Pangram’s website before you start a new review.".into());
            }
            Ok(Collected::Gone) => {
                return Err("Pangram no longer has the result of this check. Start a new review to check the text again.".into())
            }
            // A dropped connection doesn't lose the result; asking is free.
            Err(error) if problem == error && started.elapsed() > request.pause * 60 => {
                return Err(format!("{error} The text was sent. Resume this review to collect the result without sending it again."));
            }
            Err(error) => problem = error,
        }
        tokio::time::sleep(pause).await;
        pause = (pause * 3 / 2).min(request.pause * 5);
    }
    Err("Pangram hasn’t finished this check yet. Resume this review later to collect the result without sending the text again.".into())
}

fn label(value: &str) -> PangramLabel {
    let value = value.to_lowercase();
    let has = |word: &str| {
        value
            .split(|c: char| !c.is_alphanumeric())
            .any(|part| part == word)
    };
    if has("assisted") {
        PangramLabel::Assisted
    } else if has("human") {
        PangramLabel::Human
    } else if has("ai") {
        PangramLabel::Generated
    } else {
        PangramLabel::Unknown
    }
}

fn count(pieces: &[PangramPiece], segments: &[PangramSegment], wanted: PangramLabel) -> usize {
    pieces
        .iter()
        .filter(|piece| {
            piece
                .segment
                .and_then(|index| segments.get(index))
                .is_some_and(|segment| segment.label == wanted)
        })
        .map(|piece| letters(&piece.text))
        .sum()
}

fn letters(text: &str) -> usize {
    text.chars().filter(|c| !c.is_whitespace()).count()
}

fn report(
    selection: &Selection,
    answer: &Answer,
    options: &Options,
    words: usize,
    task: &str,
) -> PangramReport {
    let mut segments: Vec<PangramSegment> = answer
        .windows
        .iter()
        .map(|window| PangramSegment {
            label: label(&window.label),
            confidence: window.confidence.trim().to_lowercase(),
            words: 0,
            page: None,
            score: window.ai_assistance_score,
        })
        .collect();
    let piece = |piece: Piece| PangramPiece {
        text: piece.text,
        segment: piece.segment,
    };
    let on_document = place::on_document(selection, &answer.text, &answer.windows);
    let (placement, paragraphs) = if let Some(placed) = on_document {
        let paragraphs = selection
            .paragraphs
            .iter()
            .zip(placed)
            .map(|(paragraph, pieces)| PangramParagraph {
                chapter: tidy(&paragraph.chapter),
                section: tidy(&paragraph.section),
                page: paragraph.page,
                footnote: paragraph.footnote,
                pieces: pieces.into_iter().map(piece).collect(),
            })
            .collect::<Vec<_>>();
        (PangramPlacement::Document, paragraphs)
    } else if let Some(own) = place::on_returned(&answer.text, &answer.windows) {
        let paragraphs = own
            .into_iter()
            .map(|pieces| PangramParagraph {
                pieces: pieces.into_iter().map(piece).collect(),
                ..Default::default()
            })
            .collect();
        (PangramPlacement::Returned, paragraphs)
    } else {
        (PangramPlacement::Missing, Vec::new())
    };
    for paragraph in &paragraphs {
        for piece in &paragraph.pieces {
            if let Some(segment) = piece.segment.and_then(|index| segments.get_mut(index)) {
                segment.words += piece.text.split_whitespace().count();
                segment.page = segment.page.or(paragraph.page);
            }
        }
    }
    let mut sections: Vec<PangramSection> = Vec::new();
    for paragraph in &paragraphs {
        if sections
            .last()
            .is_none_or(|last| last.name != paragraph.chapter)
        {
            sections.push(PangramSection {
                name: paragraph.chapter.clone(),
                ..Default::default()
            });
        }
        let section = sections.last_mut().expect("a section was just added");
        let text = |piece: &PangramPiece| piece.text.split_whitespace().count();
        section.words += paragraph.pieces.iter().map(text).sum::<usize>();
        section.letters += paragraph
            .pieces
            .iter()
            .map(|piece| letters(&piece.text))
            .sum::<usize>();
        section.generated += count(&paragraph.pieces, &segments, PangramLabel::Generated) as f64;
        section.assisted += count(&paragraph.pieces, &segments, PangramLabel::Assisted) as f64;
    }
    let total: usize = sections.iter().map(|section| section.letters).sum();
    let share = |value: fn(&PangramSection) -> f64| {
        sections.iter().map(value).sum::<f64>() / total.max(1) as f64
    };
    let generated = answer.fraction_ai.unwrap_or_else(|| share(|s| s.generated));
    let assisted = answer
        .fraction_ai_assisted
        .unwrap_or_else(|| share(|s| s.assisted));
    let human = answer
        .fraction_human
        .unwrap_or_else(|| (1.0 - generated - assisted).max(0.0));
    for section in &mut sections {
        let all = section.letters.max(1) as f64;
        section.generated /= all;
        section.assisted /= all;
    }
    PangramReport {
        schema_version: 1,
        version: answer.version.chars().take(20).collect(),
        task: task.to_string(),
        checked_at: chrono::Utc::now().to_rfc3339(),
        words,
        cost_usd: cost(words),
        appendices: options.appendices,
        generated,
        assisted,
        human,
        placement,
        segments,
        sections,
        paragraphs,
        unchecked: selection.unchecked.clone(),
    }
}

/// A heading on one line, as text from a page's layout has wide gaps.
fn tidy(heading: &str) -> String {
    text::plain(&heading.split_whitespace().collect::<Vec<_>>().join(" ")).0
}

fn percent(share: f64) -> String {
    format!("{:.0}%", (share * 100.0).clamp(0.0, 100.0))
}

/// The report as text, for exports and for readers without the app.
fn markdown(report: &PangramReport) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    let _ = writeln!(
        out,
        "Pangram {} labeled {} words: **{} AI-generated**, **{} AI-assisted**, {} human-written.\n",
        report.version,
        number(report.words),
        percent(report.generated),
        percent(report.assisted),
        percent(report.human)
    );
    let _ = writeln!(
        out,
        "These are Pangram’s labels. They don’t prove who wrote a passage. Pangram counts help with grammar and wording as AI-assisted.\n"
    );
    if report.sections.len() > 1 {
        out.push_str("| Section | Words | AI-generated | AI-assisted |\n|---|---:|---:|---:|\n");
        for section in &report.sections {
            let _ = writeln!(
                out,
                "| {} | {} | {} | {} |",
                section.name.replace('|', "\\|"),
                number(section.words),
                percent(section.generated),
                percent(section.assisted)
            );
        }
        out.push('\n');
    }
    if !report.unchecked.is_empty() {
        let _ = writeln!(out, "Not checked: {}.\n", report.unchecked.join(", "));
    }
    let mut passages: Vec<(usize, String)> = Vec::new();
    for paragraph in &report.paragraphs {
        for piece in &paragraph.pieces {
            let Some(index) = piece.segment else { continue };
            match passages.last_mut() {
                Some((last, text)) if *last == index => {
                    text.push_str("\n>\n> ");
                    text.push_str(piece.text.trim());
                }
                _ => passages.push((index, piece.text.trim().to_string())),
            }
        }
    }
    let labeled: Vec<_> = passages
        .into_iter()
        .filter_map(|(index, text)| {
            let segment = report.segments.get(index)?;
            let name = match segment.label {
                PangramLabel::Generated => "AI-generated",
                PangramLabel::Assisted => "AI-assisted",
                _ => return None,
            };
            Some((name, segment, text))
        })
        .collect();
    if labeled.is_empty() {
        return out;
    }
    out.push_str("## Labeled passages\n\n");
    for (name, segment, text) in labeled {
        let mut facts = vec![format!("**{name}**")];
        if let Some(page) = segment.page {
            facts.push(format!("p. {page}"));
        }
        if !segment.confidence.is_empty() {
            facts.push(format!("{} confidence", segment.confidence));
        }
        let _ = writeln!(out, "{}\n\n> {text}\n", facts.join(" · "));
    }
    out
}

/// The report in a finished step's output, if the step was a Pangram Check.
pub(super) fn from_output(text: &str) -> Option<PangramReport> {
    #[derive(Deserialize)]
    struct Record {
        stage: String,
        report: PangramReport,
    }
    // Most steps' reports are long and not this, so look before parsing.
    text.contains(STAGE)
        .then(|| serde_json::from_str::<Record>(text.trim()).ok())
        .flatten()
        .filter(|record| record.stage == STAGE)
        .map(|record| record.report)
}

#[cfg(test)]
#[path = "check_tests.rs"]
pub(crate) mod tests;
