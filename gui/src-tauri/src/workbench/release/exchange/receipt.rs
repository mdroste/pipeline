//! Portable evidence for a completed run. Local receipts include command lines,
//! host paths, authorizations and nested observations. Only explicitly listed
//! fields may leave the machine. Logs and research text are user content.
use serde_json::{json, Value};

fn fields(value: &Value, names: &[&str]) -> Value {
    Value::Object(
        names
            .iter()
            .filter_map(|&key| {
                let field = value.get(key)?;
                (!field.is_object() && !field.is_array()).then(|| (key.into(), field.clone()))
            })
            .collect(),
    )
}

fn files(value: &Value, keys: &[&str]) -> Vec<Value> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .map(|file| fields(file, keys))
        .collect()
}

fn result(value: &Value) -> Value {
    let mut body = fields(
        value,
        &[
            "resultId",
            "estimand",
            "specificationId",
            "sampleId",
            "estimate",
            "standardError",
            "n",
            "units",
            "transformation",
            "uncertaintyMethod",
            "sourceExecutionId",
        ],
    );
    body["confidenceInterval"] = json!(value["confidenceInterval"]
        .as_array()
        .filter(|v| v.len() == 2 && v.iter().all(Value::is_number)));
    // Keep the required string field for readers of ResearchResultV1.
    body["artifactLocator"] = json!("");
    body
}

/// Also projects earlier version-one receipts for content comparison, after
/// their original fingerprint has been checked against the manifest.
pub(super) fn portable(value: &Value) -> Value {
    let mut receipt = fields(
        value,
        &[
            "id",
            "workspaceId",
            "adapter",
            "dependencyHash",
            "outcome",
            "startedAt",
            "endedAt",
            "exitStatus",
            "stdout",
            "stderr",
            "snapshotConsistency",
            "createdAt",
        ],
    );
    receipt["inputManifest"] = json!({
        "files": files(&value["inputManifest"]["files"], &["contentHash", "sizeBytes", "missing"]),
    });
    receipt["outputManifest"] = json!({
        "artifacts": files(&value["outputManifest"]["artifacts"], &["contentHash", "sizeBytes", "artifactId", "sourceExecutionId"]),
        "notRetained": files(&value["outputManifest"]["notRetained"], &["contentHash", "sizeBytes"]),
    });
    receipt["validation"] = fields(
        &value["validation"],
        &[
            "inputsChanged",
            "processStarted",
            "stdoutTruncated",
            "stderrTruncated",
        ],
    );
    receipt["structuredResults"] = Value::Array(
        value["structuredResults"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|r| json!({"resultId":r["resultId"].as_str(), "body":result(&r["body"])}))
            .collect(),
    );
    receipt
}
