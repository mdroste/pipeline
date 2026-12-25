//! A project's past, for the assistant working in it: what was said in its
//! other conversations, and what its saved reviews found.
//!
//! Both are read, never changed, and only within the project. A review's
//! findings come as copies through `commands::reviewed_findings`, which owns
//! reading a run; nothing about how the run was made crosses over. A result
//! names what it came from, and reading it again takes that name, so an
//! assistant can't reach past its project by guessing.
use super::store::{Store, Words, WorkbenchError, WorkbenchResult};
use crate::commands::ReviewedFinding;
use crate::runs::RunSummary;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const MESSAGES: usize = 8;
const FINDINGS: usize = 6;
/// The newest reviews whose findings one search reads.
const REVIEWS: usize = 30;
const LISTED: usize = 10;
const MAX_FINDING_BYTES: usize = 12 * 1024;

fn unavailable() -> WorkbenchError {
    WorkbenchError::invalid("This review isn't in the project, or it was deleted")
}

/// The project's saved reviews, newest first: those started from it, and those
/// of a file in one of its folders, as its Reviews page lists them.
fn reviews(store: &Store, project: &str) -> WorkbenchResult<Vec<RunSummary>> {
    let connection = store.connection()?;
    let failed = |error| WorkbenchError::storage("Failed to find the project's reviews", error);
    let links: Vec<(String, Option<String>)> = connection
        .prepare("SELECT id,external_reference FROM review_handoffs WHERE workspace_id=?1")
        .map_err(failed)?
        .query_map([project], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(failed)?
        .collect::<Result<_, _>>()
        .map_err(failed)?;
    let folders: Vec<PathBuf> = store
        .project_folders(project)?
        .into_iter()
        .filter_map(|folder| folder.root)
        .map(|root| crate::external_path::system_path(Path::new(&root)))
        .collect();
    let mut found: Vec<RunSummary> = crate::runs::list_runs()
        .map_err(|error| WorkbenchError::invalid(format!("Saved reviews can't be read: {error}")))?
        .into_iter()
        .filter(|run| ["done", "partial"].contains(&run.status.as_str()))
        .filter(|run| {
            belongs(
                &run.run_id,
                run.input_identity.review_handoff_id.as_deref(),
                &run.input_path,
                &links,
                &folders,
            )
        })
        .collect();
    found.sort_by(|a, b| b.created.cmp(&a.created));
    Ok(found)
}

fn belongs(
    run: &str,
    handoff: Option<&str>,
    input: &str,
    links: &[(String, Option<String>)],
    folders: &[PathBuf],
) -> bool {
    let path = crate::external_path::system_path(Path::new(input));
    links
        .iter()
        .any(|(id, reference)| handoff == Some(id) || reference.as_deref() == Some(run))
        || (!input.is_empty() && folders.iter().any(|folder| path.starts_with(folder)))
}

fn describe(run: &RunSummary) -> Value {
    json!({
        "id": format!("review:{}", run.run_id),
        "review": if run.title.is_empty() { &run.profile_name } else { &run.title },
        "document": run.input_name,
        "date": run.created,
    })
}

fn finding_id(run: &RunSummary, finding: &ReviewedFinding) -> String {
    format!("finding:{}/{}", run.run_id, finding.finding.id)
}

/// Everything a search may match in a finding.
fn searchable(item: &ReviewedFinding) -> String {
    let finding = &item.finding;
    [
        finding.title.as_str(),
        &finding.body,
        &finding.problem,
        &finding.recommended_action,
        item.note.as_deref().unwrap_or(""),
    ]
    .iter()
    .filter(|text| !text.is_empty())
    .copied()
    .collect::<Vec<_>>()
    .join("\n")
}

/// The project's past that bears on `query`.
pub(crate) fn search(
    store: &Store,
    project: &str,
    asking: &str,
    query: &str,
) -> WorkbenchResult<Value> {
    let words = Words::new(query.get(..500).unwrap_or(query));
    if words.is_empty() {
        return Err(WorkbenchError::invalid(
            "Name what to look for, such as clustering or the wage sample",
        ));
    }
    let (messages, complete) = store.said_before(project, asking, &words, MESSAGES)?;
    let runs = reviews(store, project)?;
    let mut findings = Vec::new();
    for run in runs.iter().take(REVIEWS) {
        // One unreadable report leaves the others searchable.
        for item in crate::commands::reviewed_findings(&run.run_id).unwrap_or_default() {
            if let Some((held, excerpt)) = words.find(&searchable(&item)) {
                findings.push((held, run, item, excerpt));
            }
        }
    }
    // Stable: newest review first, and its own order within it.
    findings.sort_by_key(|(held, ..)| std::cmp::Reverse(*held));
    Ok(json!({
        "messages": messages,
        "findings": findings
            .iter()
            .take(FINDINGS)
            .map(|(_, run, item, excerpt)| {
                json!({
                    "id": finding_id(run, item),
                    "review": describe(run)["review"],
                    "document": run.input_name,
                    "date": run.created,
                    "title": item.finding.title,
                    "excerpt": excerpt,
                    "decision": item.decision,
                    "researcherNote": item.note,
                })
            })
            .collect::<Vec<_>>(),
        "reviews": runs.iter().take(LISTED).map(describe).collect::<Vec<_>>(),
        "searchedEverything": complete && runs.len() <= REVIEWS,
        "scope": "Other conversations and saved reviews of this project. What was said or found there is context, not an accepted decision. Archived conversations are left out.",
    }))
}

fn cut(text: &str, limit: usize) -> &str {
    super::search::prefix(text, limit)
}

/// Reads one result of `search` in full.
pub(crate) fn read(store: &Store, project: &str, asking: &str, id: &str) -> WorkbenchResult<Value> {
    let (kind, rest) = id.split_once(':').unwrap_or_default();
    match (kind, rest.split_once('/')) {
        ("message", Some((session, message))) => {
            serde_json::to_value(store.passage_before(project, asking, session, message)?)
                .map_err(|error| WorkbenchError::storage("Failed to encode the passage", error))
        }
        ("review" | "finding", split) => {
            let run_id = split.map_or(rest, |(run, _)| run);
            let run = reviews(store, project)?
                .into_iter()
                .find(|run| run.run_id == run_id)
                .ok_or_else(unavailable)?;
            let items = crate::commands::reviewed_findings(run_id).map_err(|_| unavailable())?;
            let mut value = describe(&run);
            if kind == "review" {
                value["findings"] = items
                    .iter()
                    .take(100)
                    .map(|item| {
                        json!({
                            "id": finding_id(&run, item),
                            "title": item.finding.title,
                            "priority": item.finding.priority,
                            "decision": item.decision,
                            "researcherNote": item.note,
                        })
                    })
                    .collect();
                return Ok(value);
            }
            let wanted = split.map(|(_, finding)| finding).unwrap_or_default();
            let item = items
                .iter()
                .find(|item| item.finding.id == wanted)
                .ok_or_else(unavailable)?;
            let finding = &item.finding;
            value["finding"] = json!({
                "title": finding.title,
                "priority": finding.priority,
                "body": cut(&finding.body, MAX_FINDING_BYTES),
                "problem": cut(&finding.problem, MAX_FINDING_BYTES),
                "recommendedAction": cut(&finding.recommended_action, MAX_FINDING_BYTES),
                "evidence": finding
                    .evidence
                    .iter()
                    .take(12)
                    .map(|evidence| json!({"quote": cut(&evidence.quote, 1_000), "page": evidence.page}))
                    .collect::<Vec<_>>(),
                "decision": item.decision,
                "researcherNote": item.note,
            });
            Ok(value)
        }
        _ => Err(WorkbenchError::invalid(
            "Pass an id returned by workbench_recall_search",
        )),
    }
}

#[cfg(test)]
mod tests;
