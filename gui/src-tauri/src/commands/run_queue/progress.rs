//! What the queue keeps of a run's progress so a reloaded window can show it
//! again: each stage it reported with every reviewer's status and timing, the
//! reviewers it chose, and the tokens it used. A reload does not replay the run's events, so this
//! record follows the window's own rules for those events (`runViews.ts`).

use super::{lock_queue, now_ms, publish, Queue};
use std::collections::BTreeMap;

/// One stage the run reported, in the window's runtime stage shape.
#[derive(Clone, Debug, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct QueuedStage {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub step_ids: Vec<String>,
    pub step_labels: Vec<String>,
    pub merge_step_ids: Vec<String>,
    pub merge_step_labels: Vec<String>,
    /// Each reviewer's latest status while this stage was the active one.
    pub passes: BTreeMap<String, String>,
    /// What each run of a repeated step works on, such as "Pages 1–6".
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub items: BTreeMap<String, String>,
    /// active, done or skipped. The window settles a stopped run's stage.
    pub status: &'static str,
}

/// When a reviewer started and, once it stopped, when it stopped (ms epoch).
#[derive(Clone, Debug, serde::Serialize, PartialEq, Eq)]
pub struct PassTiming {
    pub start: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<u64>,
}

/// Records a stage, reviewer, routing or usage event on the run's queue entry.
pub(super) fn note(key: &str, event: &str, payload: &serde_json::Value) {
    let changed = record(&mut lock_queue(), key, event, payload, now_ms());
    if changed {
        publish();
    }
}

/// Returns whether the window needs a new queue snapshot now: only when a
/// stage starts. An open window has the other events already.
fn record(
    queue: &mut Queue,
    key: &str,
    event: &str,
    payload: &serde_json::Value,
    now: u64,
) -> bool {
    let Some(entry) = queue.entries.iter_mut().find(|entry| entry.info.key == key) else {
        return false;
    };
    let info = &mut entry.info;
    let text = |field: &str| payload.get(field).and_then(serde_json::Value::as_str);
    let texts = |field: &str| -> Vec<String> {
        payload
            .get(field)
            .and_then(serde_json::Value::as_array)
            .map(|items| {
                let strings = items.iter().filter_map(serde_json::Value::as_str);
                strings.map(str::to_string).collect()
            })
            .unwrap_or_default()
    };
    match event {
        "pipeline:stage" => {
            let Some(kind) = text("stage") else {
                return false;
            };
            // Skipped stages announce the schedule; they do not start.
            let skipped = payload.get("skipped").and_then(serde_json::Value::as_bool) == Some(true);
            if let Some(last) = info
                .stages
                .last_mut()
                .filter(|last| last.status == "active")
            {
                last.status = "done";
            }
            let label = text("label").unwrap_or_default();
            let starts = !skipped && kind != "done";
            if starts {
                info.stage = Some(kind.into());
                info.stage_label = text("label").map(str::to_string);
            }
            let id = text("id").filter(|id| !id.is_empty()).map(str::to_string);
            let sequence = info.stages.len() + 1;
            info.stages.push(QueuedStage {
                id: id.unwrap_or_else(|| format!("runtime-{sequence}")),
                kind: kind.into(),
                label: label.into(),
                step_ids: texts("stepIds"),
                step_labels: texts("stepLabels"),
                merge_step_ids: texts("mergeStepIds"),
                merge_step_labels: texts("mergeStepLabels"),
                passes: BTreeMap::new(),
                items: BTreeMap::new(),
                status: if skipped { "skipped" } else { "active" },
            });
            starts
        }
        "pipeline:pass" => {
            let (Some(name), Some(status)) = (text("name"), text("status")) else {
                return false;
            };
            match (status, info.pass_times.get_mut(name)) {
                ("pending", _) => {}
                // A retry after the reviewer stopped starts its clock again.
                ("running", Some(timing)) if timing.end.is_none() => {}
                ("running", _) => {
                    info.pass_times.insert(
                        name.into(),
                        PassTiming {
                            start: now,
                            end: None,
                        },
                    );
                }
                (_, Some(timing)) => timing.end = Some(now),
                (_, None) => {
                    info.pass_times.insert(
                        name.into(),
                        PassTiming {
                            start: now,
                            end: Some(now),
                        },
                    );
                }
            }
            if let Some(last) = info
                .stages
                .last_mut()
                .filter(|last| last.status == "active")
            {
                last.passes.insert(name.into(), status.into());
                if let Some(item) = text("item") {
                    last.items.insert(name.into(), item.into());
                }
            }
            false
        }
        "pipeline:routing" => {
            let mut routing = payload.clone();
            if let Some(fields) = routing.as_object_mut() {
                fields.remove("runKey");
            }
            info.review_routing = Some(routing);
            false
        }
        "pipeline:usage" => {
            if let Ok(usage) = serde_json::from_value(payload.clone()) {
                info.usage.add_usage(usage);
            }
            false
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::super::{snapshot, tests::finished, QueuedRunStatus};
    use super::*;
    use serde_json::json;

    fn stage(kind: &str, id: &str, step_ids: &[&str]) -> serde_json::Value {
        json!({"stage": kind, "id": id, "label": "Parallel agent wave", "stepIds": step_ids, "runKey": "progress"})
    }

    fn pass(name: &str, status: &str) -> serde_json::Value {
        json!({"name": name, "status": status, "runKey": "progress"})
    }

    #[test]
    fn keeps_what_each_run_of_a_repeated_step_works_on() {
        let mut queue = Queue::default();
        let mut entry = finished("progress", 0, false);
        entry.info.status = QueuedRunStatus::Running;
        queue.entries.push(entry);
        let mut note = |event: &str, payload: serde_json::Value| {
            record(&mut queue, "progress", event, &payload, 10)
        };
        note(
            "pipeline:stage",
            stage("dispatching", "wave-1-parallel", &["find"]),
        );
        let mut announced = pass("find/item_001", "pending");
        announced["item"] = json!("Pages 1–6");
        note("pipeline:pass", announced);
        note("pipeline:pass", pass("find/item_001", "running"));
        let stage = &queue.entries[0].info.stages[0];
        assert_eq!(stage.items["find/item_001"], "Pages 1–6");
        assert_eq!(stage.passes["find/item_001"], "running");
    }

    #[test]
    fn adds_up_the_tokens_used_so_far() {
        let mut queue = Queue::default();
        queue.entries.push(finished("progress", 0, false));
        for (input, output) in [(1_000, 40), (2_500, 60)] {
            let usage = json!({
                "session": 3, "label": "Claims", "input_tokens": input,
                "output_tokens": output, "cached_input_tokens": 900,
                "cache_write_input_tokens": 0, "provider_attempts": 1,
                "model_round_trips": 2, "tool_calls": {"web": 1}, "runKey": "progress"
            });
            assert!(!record(
                &mut queue,
                "progress",
                "pipeline:usage",
                &usage,
                10
            ));
        }
        let run = serde_json::to_value(&snapshot(&queue, 1).runs[0]).unwrap();
        assert_eq!(run["usage"]["input_tokens"], 3_500);
        assert_eq!(run["usage"]["output_tokens"], 100);
        assert_eq!(run["usage"]["cached_input_tokens"], 1_800);
        assert_eq!(run["usage"]["model_round_trips"], 4);
        assert_eq!(run["usage"]["tool_calls"]["web"], 2);
    }

    #[test]
    fn keeps_every_stage_reviewer_and_schedule_for_a_reloaded_window() {
        let mut queue = Queue::default();
        let mut entry = finished("progress", 0, false);
        entry.info.status = QueuedRunStatus::Running;
        entry.info.plan = crate::pipeline::executor::execution_plan(
            &crate::pipeline_config::workflow_template().unwrap().config,
        )
        .unwrap();
        queue.entries.push(entry);
        let mut note = |event: &str, payload: serde_json::Value, now: u64| {
            record(&mut queue, "progress", event, &payload, now)
        };

        let wave = stage("dispatching", "wave-1-parallel", &["claims", "challenge"]);
        assert!(note("pipeline:stage", wave, 10));
        assert!(!note("pipeline:pass", pass("claims", "running"), 10));
        assert!(!note("pipeline:pass", pass("challenge", "running"), 12));
        assert!(!note("pipeline:pass", pass("claims", "running"), 15));
        assert!(!note("pipeline:pass", pass("claims", "done"), 20));
        assert!(!note("pipeline:pass", pass("challenge", "error"), 25));
        assert!(!note("pipeline:pass", pass("challenge", "running"), 30));
        let routing = json!({"subject": "Public finance", "runKey": "progress"});
        assert!(!note("pipeline:routing", routing, 30));
        let skipped = json!({"stage": "merging", "id": "wave-1-merge", "skipped": true});
        assert!(!note("pipeline:stage", skipped, 31));
        // Only the active stage collects reviewers.
        assert!(!note("pipeline:pass", pass("late", "done"), 32));
        assert!(note("pipeline:stage", stage("synthesizing", "", &[]), 40));
        assert!(!record(
            &mut queue,
            "elsewhere",
            "pipeline:pass",
            &pass("claims", "error"),
            50
        ));

        let run = serde_json::to_value(&snapshot(&queue, 1).runs[0]).unwrap();
        assert_eq!(run["stage"], "synthesizing");
        assert_eq!(run["stageLabel"], "Parallel agent wave");
        assert_eq!(
            run["stages"],
            json!([
                {"id": "wave-1-parallel", "kind": "dispatching", "label": "Parallel agent wave",
                 "stepIds": ["claims", "challenge"], "stepLabels": [], "mergeStepIds": [],
                 "mergeStepLabels": [], "passes": {"claims": "done", "challenge": "running"},
                 "status": "done"},
                {"id": "wave-1-merge", "kind": "merging", "label": "", "stepIds": [],
                 "stepLabels": [], "mergeStepIds": [], "mergeStepLabels": [], "passes": {},
                 "status": "skipped"},
                {"id": "runtime-3", "kind": "synthesizing", "label": "Parallel agent wave",
                 "stepIds": [], "stepLabels": [], "mergeStepIds": [], "mergeStepLabels": [],
                 "passes": {}, "status": "active"},
            ])
        );
        assert_eq!(
            run["passTimes"],
            json!({"claims": {"start": 10, "end": 20}, "challenge": {"start": 30},
                   "late": {"start": 32, "end": 32}})
        );
        assert_eq!(run["reviewRouting"], json!({"subject": "Public finance"}));
        assert_eq!(run["plan"][0]["id"], "extracting");
    }
}
