//! The Workspace owner supplies a bounded, read-only projection of terminal
//! project executions. A result recorded for a different check cannot enter the packet.
//! A receipt imported from a project package is marked `imported`: it records a
//! run on the sender's computer, so the assessment never counts it as a check
//! run here, whatever outcome the package reports.
use super::{json, Store, Value, WorkbenchError, WorkbenchResult};
fn structured(store: &Store, id: &str) -> WorkbenchResult<Vec<Value>> {
    let connection = store.connection()?;
    let mut q = connection
        .prepare(
            "SELECT body_json FROM structured_results WHERE execution_id=?1 ORDER BY id LIMIT 32",
        )
        .map_err(super::error)?;
    let rows = q
        .query_map([id], |r| r.get::<_, String>(0))
        .map_err(super::error)?;
    let mut out = Vec::new();
    for row in rows {
        let body = row.map_err(super::error)?;
        if body.len() > 32 * 1024 {
            return Err(WorkbenchError::invalid(
                "Structured result exceeds the assessment limit",
            ));
        }
        let v: Value = serde_json::from_str(&body).map_err(super::error)?;
        out.push(json!({"id":v["resultId"],"estimate":v["estimate"],"sample":v["sampleId"],"specification":v["specificationId"],"location":v["artifactLocator"]}));
    }
    Ok(out)
}
/// Read terminal receipts from this project without granting or launching any computation.
pub(crate) fn execution_evidence(
    store: &Store,
    ws: &str,
    ids: Vec<String>,
) -> WorkbenchResult<Vec<Value>> {
    let mut checks = Vec::new();
    for id in ids {
        let r = crate::workbench::research::get_execution(store, &id)?;
        if r.workspace_id != ws
            || !matches!(
                r.outcome.as_str(),
                "completed" | "failed" | "interrupted" | "timed_out"
            )
        {
            return Err(WorkbenchError::invalid(
                "Execution is not a finished check in this project",
            ));
        }
        let results = structured(store, &r.id)?;
        let imported = !r.validation["importedFrom"].is_null();
        let value = json!({"kind":"executionReceipt","imported":imported,"result":{"passed":r.outcome=="completed","receipt":{"id":r.id,"outcome":r.outcome,"inputManifest":r.input_manifest,"command":r.command,"outputManifest":r.output_manifest,"dependencyHash":r.dependency_hash,"structuredResults":results,"stdout":r.stdout.as_deref().map(|s|s.chars().take(4000).collect::<String>())}}});
        if value.to_string().len() > 128 * 1024 {
            return Err(WorkbenchError::invalid(
                "Execution evidence exceeds its size limit",
            ));
        }
        checks.push(value);
    }
    Ok(checks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::store::CreateWorkspaceRequest;
    #[test]
    fn a_receipt_from_a_project_package_is_marked_imported() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("project");
        std::fs::create_dir(&root).unwrap();
        let store = Store::open_at(&temp.path().join("store")).unwrap();
        let ws = store
            .create_workspace(CreateWorkspaceRequest {
                name: "Imported receipts".into(),
                root: Some(root.to_string_lossy().into()),
                operation_id: "workspace".into(),
            })
            .unwrap()
            .record
            .id;
        let c = store.connection().unwrap();
        for (id, validation) in [
            ("local-check", "{}"),
            ("package-check", r#"{"importedFrom":"ns"}"#),
        ] {
            c.execute("INSERT INTO research_executions(id,workspace_id,adapter,command_json,cwd,input_manifest_json,dependency_hash,outcome,output_manifest_json,validation_json,snapshot_consistency,created_at) VALUES(?1,?2,'python','[\"python\"]','/tmp','{}','test','completed','{}',?3,'complete','2026-09-07')",rusqlite::params![id, ws, validation]).unwrap();
        }
        let r = execution_evidence(
            &store,
            &ws,
            vec!["local-check".into(), "package-check".into()],
        )
        .unwrap();
        assert_eq!(r[0]["imported"], false);
        assert_eq!(r[1]["imported"], true);
        // The sender's outcome stays visible; the flag, not `passed`, keeps it
        // from counting as a check run here.
        assert_eq!(r[1]["result"]["passed"], true);
        assert_eq!(r[1]["result"]["receipt"]["outcome"], "completed");
    }
}
