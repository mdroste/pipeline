//! Immutable Review results, abandoned pins and recovery conversion.
use super::execute::{resolve, starting, ActionCx};
use super::{atomic_json, review_input, save_version, working_folder};
use crate::commands::orchestration::{RecordRun, TaskOwner};
use crate::orchestration::definition::Binding;
use crate::orchestration::store::{err, Result, Store};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::sync::watch;

/// The most text of a paper a later step can include in its prompt, which also
/// holds the review and stays within its own limit.
pub(in crate::orchestration) const MAX_REVISION_TEXT: usize = 128 * 1024;

fn normalize_review(value: Value, artifact: Value) -> Result<Value> {
    let report: crate::models::PipelineReport =
        serde_json::from_value(value["report"].clone()).map_err(err)?;
    let findings = report.products.findings.as_ref();
    let high = findings
        .map(|f| f.findings.iter().filter(|f| f.priority == "high").count())
        .unwrap_or(0);
    let unknown = findings
        .map(|f| {
            f.findings
                .iter()
                .filter(|f| !["high", "medium", "low"].contains(&f.priority.as_str()))
                .count()
        })
        .unwrap_or(1);
    let complete = crate::output::review_is_complete(&report.quality)
        && report.failed_steps.is_empty()
        && findings.is_some();
    let mut markdown = value["markdown"].as_str().unwrap_or_default().to_string();
    if markdown.len() > 128 * 1024 {
        let n = markdown.floor_char_boundary(128 * 1024);
        markdown.truncate(n);
        markdown.push_str(
            "\n[Report excerpt truncated; open the retained Review run for the full report.]",
        );
    }
    let text = value["extracted_text"]
        .as_str()
        .filter(|v| v.len() <= MAX_REVISION_TEXT && !v.trim().is_empty());
    let mut selected = Vec::new();
    let mut bytes = 0usize;
    if let Some(product) = findings {
        for finding in &product.findings {
            let value = serde_json::to_value(finding).map_err(err)?;
            let size = value.to_string().len();
            if bytes + size > 128 * 1024 || selected.len() >= 200 {
                break;
            }
            bytes += size;
            selected.push(value);
        }
    }
    Ok(
        json!({"revisionTextAvailable":text.is_some(),"findingsTruncated":findings.is_some_and(|f|f.findings.len()>selected.len()),"runId":value["run_id"],"complete":complete,"highPriorityCount":high,"unknownPriorityCount":unknown,"report":markdown,"paperText":text,"reviewedArtifact":artifact,"quality":report.quality,"findings":selected}),
    )
}

/// The Review an operation ran, from its ownership journal.
pub(crate) fn journaled_review(store: &Store, operation: &str) -> Result<Option<String>> {
    if !crate::orchestration::store::is_operation(operation) {
        return Err("Invalid Task operation".into());
    }
    let path = store.journal(operation).review_run();
    if !path.try_exists().map_err(err)? {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    crate::safety::open_regular_file(&path)?
        .take(4097)
        .read_to_end(&mut bytes)
        .map_err(err)?;
    if bytes.len() > 4096 {
        return Err("Review ownership journal exceeds its limit".into());
    }
    let metadata: Value = serde_json::from_slice(&bytes).map_err(err)?;
    let id = metadata["runId"]
        .as_str()
        .ok_or("Review ownership journal omitted its run")?;
    Ok(Some(id.to_string()))
}

/// Reconstruct abandonment from durable stop/retry records, including a crash
/// after Task state committed but before its Review pin was released.
pub fn reconcile_abandoned_reviews(store: &Store) -> Result<()> {
    for operation in store.abandoned_operations()? {
        if let Some(id) = journaled_review(store, &operation)? {
            crate::commands::orchestration::release_abandoned_pin(&id, &operation)?;
        }
    }
    Ok(())
}

/// A pin outlives its Review only if the app stopped between saving a completed
/// step and releasing it. One that can't be released doesn't hold up the rest.
pub fn reconcile_adopted_reviews(store: &Store) -> Result<()> {
    release_adopted(store, crate::commands::orchestration::release_abandoned_pin)
}

pub(crate) fn release_adopted(
    store: &Store,
    release: impl Fn(&str, &str) -> Result<()>,
) -> Result<()> {
    let mut errors = Vec::new();
    for operation in store.adopted_operations()? {
        let released = journaled_review(store, &operation).and_then(|id| match id {
            Some(id) => release(&id, &operation),
            None => Ok(()),
        });
        if let Err(error) = released {
            errors.push(format!("{operation}: {error}"));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

/// A Review's complete result holds its report data, up to the run's report
/// limit, and its report and captured document (64 MiB each), escaped as JSON.
const MAX_REVIEW_RESULT: usize = 2 * crate::runs::MAX_REPORT_BYTES;

pub fn recover_review(store: &Store, operation: &str) -> Result<Option<Value>> {
    let root = store.journal(operation);
    let input = root.review_input();
    if !input.is_file() {
        return Ok(None);
    }
    let read = |path: &Path, limit: usize| -> Result<Value> {
        super::contract::read(path, limit)?.ok_or_else(|| "Review receipt disappeared".into())
    };
    let artifact = read(&input, super::MAX_ACTION_OUTPUT)?;
    let raw = root.review_raw();
    let result = if raw.is_file() {
        Some(read(&raw, MAX_REVIEW_RESULT)?)
    } else if root.review_run().is_file() {
        let metadata = read(&root.review_run(), 4096)?;
        crate::commands::orchestration::recovered_result(
            metadata["runId"]
                .as_str()
                .ok_or("Review receipt omitted run identity")?,
            operation,
        )?
    } else {
        None
    };
    if let Some(value) = result {
        atomic_json(&raw, &value)?;
        let result = super::bounded_output(normalize_review(value, artifact)?);
        atomic_json(&root.result(), &result)?;
        Ok(Some(result))
    } else {
        Ok(None)
    }
}

/// Notes in the run's folder which operation owns it, then in the operation's own
/// folder which run it is. Recovery reads both.
fn record_run(operation: &str, review_run: PathBuf) -> RecordRun {
    let operation = operation.to_string();
    Arc::new(move |dir| {
        atomic_json(
            &dir.join("task-operation.json"),
            &json!({"operation":operation}),
        )?;
        let name = dir.file_name().ok_or("Invalid Review run directory")?;
        atomic_json(&review_run, &json!({"runId":name.to_string_lossy()}))
    })
}

/// Runs a saved Review of one captured file.
pub(super) async fn review(
    cx: &ActionCx<'_>,
    stop: &mut watch::Receiver<bool>,
    profile_id: &str,
    input: &Binding,
    interpretation: &str,
    variables: &BTreeMap<String, String>,
) -> Result<Value> {
    let ActionCx {
        app,
        store,
        run,
        ready,
        operation,
        journal,
    } = *cx;

    let mut chosen = resolve(input, run, ready)?;
    let mut scope = run.scope.clone();
    if chosen.get("hash").is_none() {
        (scope, chosen) = working_folder(&scope, chosen, starting(run)).await?;
    }
    let (local, wanted) = (store.clone(), interpretation.to_string());
    let (artifact, path, interpretation) = tokio::task::spawn_blocking(move || {
        // A file or folder named in the step itself is saved first, so
        // the Review reads a version that can't change under it.
        let artifact = match chosen["path"].as_str() {
            Some(path) if chosen.get("hash").is_none() => {
                let name = std::path::Path::new(path)
                    .file_name()
                    .map_or_else(|| "paper".into(), |name| name.to_string_lossy());
                save_version(&local, &scope, chosen.clone(), &name)?
            }
            _ => chosen,
        };
        let (path, read_as) = review_input(&local, &artifact, &wanted)?;
        Ok::<_, String>((artifact, path, read_as))
    })
    .await
    .map_err(err)??;
    atomic_json(&journal.review_input(), &artifact)?;
    let pinned = run
        .scope
        .profiles
        .get(profile_id)
        .cloned()
        .ok_or("Review profile was not prepared")?;
    cx.mark()?;
    let future = crate::commands::orchestration::execute(
        TaskOwner {
            operation: operation.to_string(),
            record_run: record_run(operation, journal.review_run()),
        },
        pinned,
        path,
        interpretation,
        variables.clone(),
        run.schedule_id.is_some() && run.scope.session_id.is_some(),
        crate::emit::background(&crate::emit::from_app(
            app.clone()
                .ok_or("Review execution requires the desktop runtime")?,
        )),
        stop.clone(),
    );
    tokio::pin!(future);
    let value = tokio::select! {v=&mut future=>v?,_=stop.changed()=>{crate::commands::orchestration::cancel(operation);let _=future.await;return Err("Task review stopped".into());}};
    atomic_json(&journal.review_raw(), &value)?;
    normalize_review(value, artifact)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{FindingSet, ReportQuality, RunProducts};

    fn complete(quality: ReportQuality, failed_steps: Value, findings: bool) -> bool {
        let products = RunProducts {
            findings: findings.then(FindingSet::default),
            ..Default::default()
        };
        let report = json!({
            "quality": quality,
            "products": products,
            "failed_steps": failed_steps,
            "report_date": "2026-11-01",
            "paper_hash": "abc",
        });
        normalize_review(json!({"report": report}), json!({})).unwrap()["complete"] == true
    }

    #[test]
    fn a_revision_gets_the_papers_text_only_when_there_is_some_that_fits() {
        let revision = |text: &str| {
            let report = json!({
                "quality": ReportQuality::default(),
                "failed_steps": [],
                "report_date": "2026-11-01",
                "paper_hash": "abc",
            });
            normalize_review(json!({"report": report, "extracted_text": text}), json!({})).unwrap()
        };
        let fits = revision(&"a".repeat(MAX_REVISION_TEXT));
        assert_eq!(fits["revisionTextAvailable"], true);
        for text in ["a".repeat(MAX_REVISION_TEXT + 1), " \n".into()] {
            let review = revision(&text);
            assert_eq!(review["revisionTextAvailable"], false);
            assert!(review["paperText"].is_null());
        }
    }

    #[test]
    fn a_misquotation_does_not_mark_a_review_incomplete() {
        let misquoted = || ReportQuality {
            status: "degraded".into(),
            unverified_evidence: 1,
            ..Default::default()
        };
        assert!(complete(misquoted(), json!([]), true));
        assert!(!complete(misquoted(), json!([]), false));
        assert!(!complete(
            misquoted(),
            json!([{"step_id": "a", "step_label": "A", "error": "stopped"}]),
            true
        ));
    }
}
