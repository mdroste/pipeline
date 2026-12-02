//! Bounded model-facing receipts; the saved receipt remains complete.
use super::ResearchExecution;
use crate::workbench::store::{WorkbenchError, WorkbenchResult};
use serde_json::{json, Value};

const PAGE_BYTES: usize = 16 * 1024;
const FIELD_BYTES: usize = 32 * 1024;

/// Receipts saved by older versions may contain full logs. Replay the same
/// outcome and identity through the bounded view without rerunning anything.
pub(crate) fn compact_tool_replay(response: Value) -> WorkbenchResult<Value> {
    let execution = response["contentItems"][0]["text"]
        .as_str()
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        // A bounded receipt already has locators for its omitted material.
        // Deserializing it as a full receipt would discard those locators.
        .filter(|value| value.get("detailLookup").is_none())
        .and_then(|value| serde_json::from_value::<ResearchExecution>(value).ok());
    match execution {
        Some(execution) if response["success"] == true => Ok(
            crate::workbench::research::tools::tool_response(true, &tool_summary(&execution)?),
        ),
        _ => Ok(response),
    }
}

fn encoded(execution: &ResearchExecution) -> WorkbenchResult<Value> {
    serde_json::to_value(execution)
        .map_err(|e| WorkbenchError::storage("Failed to encode execution receipt", e))
}

pub(crate) fn tool_summary(execution: &ResearchExecution) -> WorkbenchResult<Value> {
    let mut value = encoded(execution)?;
    let mut details = serde_json::Map::new();
    for (section, field) in value.as_object_mut().expect("receipt object") {
        if matches!(section.as_str(), "stdout" | "stderr") {
            if let Some(text) = field.as_str().filter(|text| text.len() > PAGE_BYTES) {
                let mut start = text.len() - PAGE_BYTES;
                while !text.is_char_boundary(start) {
                    start += 1;
                }
                details.insert(section.clone(), json!({"executionId":execution.id,"section":section,"offset":0,"totalBytes":text.len(),"preview":"tail"}));
                *field = json!(&text[start..]);
            }
        } else if field.to_string().len() > FIELD_BYTES {
            details.insert(
                section.clone(),
                json!({"executionId":execution.id,"section":section,"offset":0,"encoding":"json"}),
            );
            *field = json!({"omitted":true,"reason":"Read this section with workbench_run_lookup"});
        }
    }
    value["detailLookup"] = json!(details);
    Ok(value)
}

/// Offsets count UTF-8 bytes. JSON sections can be reconstructed by concatenating
/// pages; stdout and stderr are plain text. Never split a Unicode character.
pub(crate) fn tool_detail(
    execution: &ResearchExecution,
    section: &str,
    offset: usize,
) -> WorkbenchResult<Value> {
    let detail;
    let text = match section {
        "stdout" => execution.stdout.as_deref().unwrap_or(""),
        "stderr" => execution.stderr.as_deref().unwrap_or(""),
        _ => {
            let value = encoded(execution)?;
            let field = value
                .get(section)
                .ok_or_else(|| WorkbenchError::invalid("Unknown execution receipt section"))?;
            detail = field.to_string();
            &detail
        }
    };
    let mut start = offset.min(text.len());
    while !text.is_char_boundary(start) {
        start += 1;
    }
    let mut end = (start + PAGE_BYTES).min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    Ok(
        json!({"executionId":execution.id,"outcome":execution.outcome,"section":section,"offset":start,"nextOffset":end,"totalBytes":text.len(),"hasMore":end < text.len(),"text":&text[start..end]}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verbose_receipt_keeps_outcome_and_evidence_and_details_round_trip() {
        let execution: ResearchExecution = serde_json::from_value(json!({
            "id":"execution-verbose", "workspaceId":"ws", "adapter":"command", "command":["python"], "cwd":"/project",
            "inputManifest":{}, "dependencyHash":"hash", "outcome":"failed", "exitStatus":23,
            "stdout":"α\n\"".repeat(900_000), "stderr":"\u{0000}".repeat(4 * 1024 * 1024),
            "outputManifest":{"artifacts":[{"artifactId":"artifact-result","path":"result.json"}]},
            "validation":{"processStarted":true,"diagnostic":"x".repeat(100_000)},
            "snapshotConsistency":"declared", "createdAt":"now"
        })).unwrap();
        let summary = tool_summary(&execution).unwrap();
        let response = crate::workbench::research::tools::tool_response(true, &summary);
        let legacy =
            crate::workbench::research::tools::tool_response(true, &encoded(&execution).unwrap());
        assert!(legacy.to_string().len() > 4 * 1024 * 1024);
        assert!(
            compact_tool_replay(legacy).unwrap() == response,
            "Legacy receipts must retain the same bounded summary"
        );
        assert!(
            compact_tool_replay(response.clone()).unwrap() == response,
            "Replaying a compact receipt must preserve its detail locators"
        );
        assert!(response.to_string().len() < 512 * 1024);
        assert_eq!(summary["id"], execution.id);
        assert_eq!(summary["outcome"], "failed");
        assert_eq!(summary["exitStatus"], 23);
        assert_eq!(
            summary["outputManifest"]["artifacts"][0]["artifactId"],
            "artifact-result"
        );
        for section in ["stdout", "stderr", "validation"] {
            assert_eq!(summary["detailLookup"][section]["section"], section);
            let mut offset = 0;
            let mut reconstructed = String::new();
            loop {
                let page = tool_detail(&execution, section, offset).unwrap();
                assert!(page.to_string().len() < 128 * 1024);
                reconstructed.push_str(page["text"].as_str().unwrap());
                offset = page["nextOffset"].as_u64().unwrap() as usize;
                if page["hasMore"] == false {
                    break;
                }
            }
            let expected = match section {
                "stdout" => execution.stdout.as_ref().unwrap().clone(),
                "stderr" => execution.stderr.as_ref().unwrap().clone(),
                _ => execution.validation.to_string(),
            };
            assert_eq!(reconstructed, expected);
        }
        assert!(tool_detail(&execution, "unknown", 0).is_err());
    }
}
