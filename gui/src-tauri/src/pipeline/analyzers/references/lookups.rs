//! Crossref lookups for the reference check: picking the candidate that fits a
//! reference, classifying the match, applying notices only to a record
//! confirmed as the cited work, and recording what went unchecked. A
//! bibliography DOI Crossref does not know gets one more lookup joined with
//! the word after it (a line break in the PDF can cut a DOI), then a search
//! by the entry's details, before it is reported as not found.

use super::{counted, crossref, Limitation, LocalChecks, Reference};
use serde_json::{json, Value};

const DEFAULT_MAX_REFERENCES: usize = 150;
const STRONG_TITLE: f64 = 0.85;
const WEAK_TITLE: f64 = 0.6;
const MAX_CONSECUTIVE_FAILURES: usize = 3;
/// Why a document bibliography entry was not sent to a Crossref search.
pub(super) const NOT_ENTRY_SHAPED: &str = "Not sent to Crossref, because this text does not read like a bibliography entry: it has no DOI or arXiv ID, and does not open with author names and a year.";

fn work_json(work: &crossref::Work) -> Value {
    json!({
        "doi": work.doi,
        "title": work.title,
        "authors": work.families.iter().take(5).collect::<Vec<_>>(),
        "year": work.year,
        "container": work.container,
        "type": work.kind,
    })
}

/// Classifies a reference against its best Crossref candidate.
pub(super) fn classify(reference: &mut Reference, work: &crossref::Work, by_doi: bool) {
    let coverage = if omits_subtitle(reference, work, by_doi) {
        1.0
    } else {
        crossref::title_coverage(&work.title, &reference.text)
    };
    let author = crossref::author_match(work, reference.first_author.as_deref());
    let year_gap = match (reference.year, work.year) {
        (Some(cited), Some(found)) => cited.abs_diff(found),
        _ => 0,
    };
    reference.matched = Some(work_json(work));
    let detailed = super::super::fold::tokens(&reference.text).len() >= 6;
    // A DOI record without a title cannot contradict the cited title, so its
    // authors and year decide.
    let titled = crossref::title_words(&work.title) > 0;
    let (status, reason) = if by_doi && titled && detailed && coverage < 0.5 {
        (
            "metadata_mismatch",
            "The DOI belongs to a work with a different title.",
        )
    } else if !by_doi && coverage < WEAK_TITLE {
        (
            "not_found",
            "No Crossref record closely matched this reference.",
        )
    } else if !by_doi && coverage < STRONG_TITLE {
        (
            "ambiguous",
            "The closest Crossref record matched only part of the title.",
        )
    } else if author == Some(false) {
        (
            "metadata_mismatch",
            "The matching Crossref record lists different authors.",
        )
    } else if year_gap > 1
        || (crossref::looks_unpublished(&reference.text) && work.kind == "journal-article")
    {
        ("other_version", "Crossref lists this work with a different year or as a published article; the cited version may be a working paper or an earlier draft.")
    } else {
        ("matched", "")
    };
    if status == "not_found" {
        reference.matched = None;
    }
    reference.status = status;
    reference.reason = reason.to_string();
}

pub struct Options {
    pub network: bool,
    pub check_retractions: bool,
    pub max_references: usize,
}

impl Options {
    pub fn from_value(options: &Value) -> Self {
        Self {
            network: options
                .get("network")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            check_retractions: options
                .get("check_retractions")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            max_references: options
                .get("max_references")
                .and_then(Value::as_u64)
                .map(|count| count as usize)
                .unwrap_or(DEFAULT_MAX_REFERENCES),
        }
    }
}

/// Crossref's list of update types is open-ended, so anything worded as a
/// retraction or withdrawal counts as one rather than passing as clean.
fn retracts(kind: &str) -> bool {
    kind == "removal" || kind.contains("retract") || kind.contains("withdraw")
}

pub(super) fn notice_flag(notices: &[crossref::Notice]) -> Option<&'static str> {
    let has = |kinds: &[&str]| {
        notices
            .iter()
            .any(|notice| kinds.contains(&notice.kind.as_str()))
    };
    let retractions = || notices.iter().filter(|notice| retracts(&notice.kind));
    if retractions().any(|notice| !notice.kind.contains("partial")) {
        Some("retracted")
    } else if retractions().next().is_some() {
        Some("partially_retracted")
    } else if has(&["expression_of_concern"]) {
        Some("expression_of_concern")
    } else if has(&[
        "correction",
        "erratum",
        "corrigendum",
        "addendum",
        "clarification",
    ]) {
        Some("corrected")
    } else {
        None
    }
}

/// A short title can occur verbatim inside a different paper's title. Score
/// agreement in both directions when the cited title can be isolated.
fn cited_title(reference: &Reference) -> Option<&str> {
    if reference.origin == "bibtex" {
        reference.bibtex_title.as_deref()
    } else {
        super::bibliography::author_year_title(&reference.text)
    }
}

fn title_agreement(cited: &str, found: &str) -> f64 {
    crossref::title_coverage(cited, found).min(crossref::title_coverage(found, cited))
}

/// Whether the reference gives a record's main title without its subtitle, as
/// "Prospect Theory" does for "Prospect Theory: An Analysis of Decision under
/// Risk". A citation that has a different subtitle does not qualify. A search
/// result needs more to go on than a cited DOI does: a longer main title, the
/// same first author, and a year within one.
fn omits_subtitle(reference: &Reference, work: &crossref::Work, by_doi: bool) -> bool {
    let same_author = crossref::author_match(work, reference.first_author.as_deref()) == Some(true);
    let near_year = reference
        .year
        .zip(work.year)
        .is_some_and(|(cited, found)| cited.abs_diff(found) <= 1);
    if !by_doi && !(same_author && near_year) {
        return false;
    }
    let least_words = if by_doi { 2 } else { 3 };
    crossref::main_titles(&work.title).any(|main| {
        // Text that lacks the main title was not the title: the entry's style
        // hid it, so the whole entry is searched, which only a DOI can support.
        let isolated = cited_title(reference)
            .filter(|cited| crossref::title_coverage(main, cited) >= STRONG_TITLE);
        crossref::title_words(main) >= least_words
            && match isolated {
                Some(cited) => crossref::title_coverage(cited, main) >= STRONG_TITLE,
                None => {
                    by_doi
                        && same_author
                        && crossref::title_coverage(main, &reference.text) >= STRONG_TITLE
                }
            }
    })
}

/// The closest of Crossref's candidates: title coverage first, then the named
/// author, the nearest year, and the kind of record the reference describes.
/// Crossref's own order settles anything still equal.
pub(super) fn best_candidate<'a>(
    works: &'a [crossref::Work],
    reference: &Reference,
) -> Option<&'a crossref::Work> {
    let unpublished = crossref::looks_unpublished(&reference.text);
    let title = cited_title(reference);
    let rank = |work: &crossref::Work| {
        let year_gap = match (reference.year, work.year) {
            (None, _) => 0,
            (Some(cited), Some(found)) => cited.abs_diff(found),
            (Some(_), None) => u16::MAX,
        };
        (
            crossref::author_match(work, reference.first_author.as_deref()) == Some(true),
            std::cmp::Reverse(year_gap),
            (work.kind == "journal-article") != unpublished,
        )
    };
    // A main title without its subtitle ranks as a strong match, below a
    // record whose whole title is cited.
    let coverage = |work: &crossref::Work| {
        let coverage = crossref::title_coverage(&work.title, &reference.text);
        if omits_subtitle(reference, work, false) {
            coverage.max(STRONG_TITLE)
        } else {
            coverage
        }
    };
    works.iter().rev().max_by(|left, right| {
        coverage(left)
            .total_cmp(&coverage(right))
            .then_with(|| {
                title.map_or(std::cmp::Ordering::Equal, |cited| {
                    title_agreement(cited, &left.title)
                        .total_cmp(&title_agreement(cited, &right.title))
                })
            })
            .then_with(|| rank(left).cmp(&rank(right)))
    })
}

/// A notice on a search result requires a strong title and an independent
/// author match. A DOI can identify an earlier version directly.
fn confirmed_work(reference: &Reference, work: &crossref::Work, by_doi: bool) -> bool {
    if by_doi {
        return matches!(reference.status, "matched" | "other_version");
    }
    reference.status == "matched"
        && crossref::author_match(work, reference.first_author.as_deref()) == Some(true)
        && crossref::title_words(&work.title) >= 3
        && (omits_subtitle(reference, work, false)
            || cited_title(reference)
                .is_some_and(|cited| title_agreement(cited, &work.title) >= STRONG_TITLE))
}

const UNREGISTERED_DOI: &str = "This DOI is not registered with Crossref. It may belong to another registration agency such as DataCite; check it manually.";

/// Looks a cited DOI up, returning the candidates and whether they came from
/// the DOI. A bibliography's DOI that Crossref does not know may have been
/// cut at a line break in the PDF, so the word after it is joined for one
/// more lookup, and then the entry's details are searched.
async fn lookup_doi(
    client: &mut crossref::Client,
    reference: &mut Reference,
    doi: &str,
) -> Result<(Vec<crossref::Work>, bool), crossref::LookupError> {
    if let Some(work) = client.work(doi).await? {
        return Ok((vec![work], true));
    }
    if reference.origin != "bibliography" {
        return Ok((Vec::new(), true));
    }
    if let Some(joined) = super::bibliography::wrapped_doi(&reference.text, doi) {
        if let Some(work) = client.work(&joined).await? {
            reference.doi = Some(joined);
            return Ok((vec![work], true));
        }
    }
    Ok((client.search(&reference.text).await?, false))
}

/// A searched record for a reference whose cited DOI Crossref does not know.
/// A record whose DOI continues the cited one is the same DOI cut short.
/// Another DOI for a matching work means the cited DOI needs checking.
fn settle_missing_doi(reference: &mut Reference, work: &crossref::Work, cited: &str) {
    let found = work.doi.to_ascii_lowercase();
    if !found.is_empty() && found.starts_with(cited) {
        reference.doi = Some(found);
        return;
    }
    match reference.status {
        "matched" | "other_version" => {
            reference.status = "metadata_mismatch";
            reference.reason = format!(
                "The cited DOI is not registered with Crossref, but the reference matches the Crossref record with DOI {}. Check the DOI.",
                work.doi
            );
        }
        "not_found" => reference.reason = UNREGISTERED_DOI.into(),
        _ => {
            reference.reason = format!(
                "The cited DOI is not registered with Crossref. {}",
                reference.reason
            )
        }
    }
}

/// What to say about a notice on a record that may not be the cited work. It
/// names the record, never the citation.
fn unconfirmed_notice(flag: &str) -> &'static str {
    match flag {
        "retracted" => "Crossref has a retraction or withdrawal notice for this record, but the record could not be confirmed as the cited work, so whether the cited work was retracted could not be confirmed.",
        "partially_retracted" => "Crossref has a partial retraction notice for this record, but the record could not be confirmed as the cited work, so whether it applies to the cited work could not be confirmed.",
        "expression_of_concern" => "Crossref has an expression of concern for this record, but the record could not be confirmed as the cited work, so whether it applies to the cited work could not be confirmed.",
        _ => "Crossref has a correction for this record, but the record could not be confirmed as the cited work, so whether it applies to the cited work could not be confirmed.",
    }
}

/// Resolves references against Crossref. Stops after repeated failures and
/// marks the rest `not_checked`.
pub(super) async fn resolve(
    client: &mut crossref::Client,
    references: &mut [Reference],
    options: &Options,
) -> Result<(), String> {
    let mut failures = 0usize;
    for reference in references.iter_mut().take(options.max_references) {
        if failures >= MAX_CONSECUTIVE_FAILURES {
            reference.reason = "Stopped after repeated Crossref failures.".into();
            continue;
        }
        // A search sends the entry's text, so text a list ran on into, such
        // as an appendix paragraph, must not reach it.
        if reference.doi.is_none()
            && reference.origin == "bibliography"
            && !super::bibliography::may_search(&reference.text)
        {
            reference.reason = NOT_ENTRY_SHAPED.into();
            continue;
        }
        let cited_doi = reference.doi.clone();
        let lookup = match &cited_doi {
            Some(doi) => lookup_doi(client, reference, doi).await,
            None => client
                .search(&reference.text)
                .await
                .map(|works| (works, false)),
        };
        // A cited DOI Crossref does not know, after which the entry's details
        // were searched instead.
        let missing_doi = cited_doi.filter(|_| matches!(lookup, Ok((_, false))));
        let (works, by_doi) = match lookup {
            Ok(found) => {
                failures = 0;
                found
            }
            Err(crossref::LookupError::Cancelled) => return Err("Pipeline cancelled".into()),
            Err(crossref::LookupError::Failed(error)) => {
                failures += 1;
                reference.status = "lookup_failed";
                reference.reason = error;
                continue;
            }
        };
        let mut confirmed = false;
        match best_candidate(&works, reference) {
            Some(work) => {
                classify(reference, work, by_doi);
                if let Some(cited) = &missing_doi {
                    settle_missing_doi(reference, work, cited);
                }
                confirmed = confirmed_work(reference, work, by_doi);
            }
            None if by_doi || missing_doi.is_some() => {
                reference.status = "not_found";
                reference.reason = UNREGISTERED_DOI.into();
            }
            None => {
                reference.status = "not_found";
                reference.reason = "No Crossref record matched this reference.".into();
            }
        }
        let matched_doi = reference
            .matched
            .as_ref()
            .and_then(|work| work.get("doi"))
            .and_then(Value::as_str)
            .filter(|doi| !doi.is_empty())
            .map(str::to_string);
        if let (true, Some(doi)) = (options.check_retractions, matched_doi) {
            match client.notices(&doi).await {
                Ok(notices) if confirmed => {
                    reference.notices = notices
                        .iter()
                        .map(|notice| json!({"type": notice.kind, "doi": notice.notice_doi, "source": notice.source}))
                        .collect();
                    if let Some(flag) = notice_flag(&notices) {
                        reference.status = flag;
                    }
                }
                Ok(notices) => {
                    if let Some(flag) = notice_flag(&notices) {
                        reference.reason =
                            format!("{} {}", reference.reason, unconfirmed_notice(flag))
                                .trim()
                                .to_string();
                        // A clean status would keep this out of the report.
                        if reference.status == "matched" {
                            reference.status = "ambiguous";
                        }
                    }
                }
                Err(crossref::LookupError::Cancelled) => return Err("Pipeline cancelled".into()),
                Err(crossref::LookupError::Failed(error)) => {
                    reference.notices_unchecked = true;
                    reference.reason =
                        format!("{} Retraction check failed: {error}", reference.reason)
                            .trim()
                            .to_string();
                }
            }
        }
    }
    Ok(())
}

/// Says what the lookups left unchecked. When none succeeded the local results
/// still stand, and a finding says which online checks did not run, because
/// without one the report would read as though the references were fine.
pub(super) fn record_lookup_gaps(
    references: &[Reference],
    options: &Options,
    checks: &mut LocalChecks,
) {
    let total = references.len();
    let failed: Vec<&Reference> = references
        .iter()
        .filter(|reference| reference.status == "lookup_failed")
        .collect();
    let kept_back = references
        .iter()
        .filter(|reference| {
            reference.status == "not_checked" && reference.reason == NOT_ENTRY_SHAPED
        })
        .count();
    let not_checked = |stopped: bool| {
        references
            .iter()
            .filter(|reference| {
                reference.status == "not_checked"
                    && reference.reason != NOT_ENTRY_SHAPED
                    && reference.reason.is_empty() != stopped
            })
            .count()
    };
    let stopped = not_checked(true);
    let over_limit = not_checked(false);
    if let Some(first) = failed.first() {
        if failed.len() + stopped + over_limit + kept_back == total {
            let notices = if options.check_retractions {
                ", and retractions, expressions of concern, and corrections"
            } else {
                ""
            };
            checks.crossref_outage = Some(format!(
                "Crossref could not be reached or did not answer, so none of the {total} references was checked against it. These online checks did not run: whether each work can be found, whether its details match, other versions{notices}. The checks that need no network are still in this report. Last error: {}",
                first.reason
            ));
            return;
        }
        checks.lookup_limitations.push(Limitation::new(
            "failed-lookups",
            "Some references were not checked because Crossref lookups failed",
            format!(
                "{} of {total} references were not checked against Crossref, because lookups failed: {}",
                failed.len() + stopped,
                first.reason
            ),
        ));
    }
    if kept_back > 0 {
        checks.lookup_limitations.push(Limitation::new(
            "unclear-entries",
            "Some references do not read like bibliography entries",
            format!("{kept_back} of {total} references were not sent to Crossref, because their text does not read like a bibliography entry: no DOI or arXiv ID, and no author names and year at the start. Check them by hand."),
        ));
    }
    if over_limit > 0 {
        checks.lookup_limitations.push(Limitation::new(
            "over-limit",
            "Only the first references were checked against Crossref",
            format!(
                "Only the first {} of {total} references were checked against Crossref. The other {over_limit} were not.",
                options.max_references
            ),
        ));
    }
    let unchecked = references
        .iter()
        .filter(|reference| reference.notices_unchecked)
        .count();
    if unchecked > 0 {
        checks.lookup_limitations.push(Limitation::new(
            "failed-retraction-checks",
            "Some references were not checked for retractions",
            format!(
                "The retraction check failed for {}, so a retraction or correction of {} would not appear in this report.",
                counted(unchecked, "reference", "references"),
                if unchecked == 1 { "this work" } else { "these works" }
            ),
        ));
    }
}
