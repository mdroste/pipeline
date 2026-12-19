//! Existing target resolution, blob staging, and transactional record import.
//! Two questions about one object are the same when both values match as sent
//! (fingerprints) at the same local revision, so bookkeeping such as evidence
//! freshness never reopens a settled question. A new project's folder must not
//! already belong to a project. New blobs take their stored names only while
//! the import holds the write lock, just before it commits, and are removed
//! again unless it commits; blobs that were already stored are never touched.
use super::authority::{as_sent, claim_status, evidence_status, note_status, record_body, stamp};
use super::conflicts::{taken, write_taken};
use super::import_plan::{
    conflicts_unchanged, local_artifact, media_kind, plan, remap_artifacts_by_hash, rewrite_ids,
    Plan,
};
use super::package::extract_blobs_into;
use super::types::{BlobEntry, ExchangeTarget, ImportExchangeRequest, ImportReport};
use super::{err, fingerprint, hash_file, json_text, now, random_id, str_of, text};
use crate::workbench::research::{self, imported_mark};
use crate::workbench::store::{CreateWorkspaceRequest, Store, WorkbenchError, WorkbenchResult};
use rusqlite::{params, OptionalExtension as _, TransactionBehavior};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

pub fn import_reviewed(
    store: &Store,
    request: ImportExchangeRequest,
    preview_token: &str,
) -> WorkbenchResult<ImportReport> {
    apply(store, request, Some(preview_token))
}

#[cfg(test)]
pub fn import_exchange(
    store: &Store,
    request: ImportExchangeRequest,
) -> WorkbenchResult<ImportReport> {
    apply(store, request, None)
}

/// New blobs this import stored. Unless the import commits, they are removed:
/// nothing outside it could have referred to them yet.
#[derive(Default)]
struct PlacedBlobs(Vec<PathBuf>);

impl Drop for PlacedBlobs {
    fn drop(&mut self) {
        for path in &self.0 {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
thread_local! {
    /// Runs once the import is planned, just before it takes the write lock.
    pub(super) static BEFORE_WRITE: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
}

/// Changes whenever another connection commits to the store.
fn data_version(conn: &rusqlite::Connection) -> WorkbenchResult<i64> {
    conn.pragma_query_value(None, "data_version", |row| row.get(0))
        .map_err(err)
}

/// The refusal when what the preview showed no longer holds.
fn preview_again() -> WorkbenchError {
    WorkbenchError::conflict("The package or target changed. Preview the import again.")
}

fn apply(
    store: &Store,
    request: ImportExchangeRequest,
    expected: Option<&str>,
) -> WorkbenchResult<ImportReport> {
    let blob_dir = store.root_path().join("blobs");
    std::fs::create_dir_all(&blob_dir).map_err(err)?;
    // Blobs stream into temporary files beside the store's own, checked as they
    // arrive, and take their stored names only as the import commits.
    let mut x = extract_blobs_into(&request.path, &blob_dir)?;
    // The connection that takes the write lock. Its data version changes when
    // any other connection commits, so an unchanged one at the lock means the
    // store is still as planning read it.
    let mut conn = store.connection()?;
    let planned_version = data_version(&conn)?;
    // A new Workspace is saved with the import, so a failed one leaves nothing.
    let (workspace_id, mut new_workspace) = match &request.target {
        ExchangeTarget::ExistingWorkspace { workspace_id } => {
            let w = store.workspace(workspace_id)?;
            if w.archived_at.is_some() {
                return Err(WorkbenchError::invalid(
                    "This project is in Deleted projects. Restore it before importing into it.",
                ));
            }
            (workspace_id.clone(), None)
        }
        ExchangeTarget::NewWorkspace { name, root } => {
            refuse_used_folder(store, root.as_deref())?;
            let w = store.prepare_workspace(CreateWorkspaceRequest {
                name: name.clone(),
                root: root.clone(),
                operation_id: request.operation_id.clone(),
            })?;
            (w.id.clone(), Some(w))
        }
    };
    let created = new_workspace.is_some();
    let planned = plan(store, &x, Some(&workspace_id))?;
    if let Some(token) = expected {
        if planned.receipt(&x, &request.target)? != token {
            return Err(preview_again());
        }
    }
    let Plan {
        decisions,
        mut map,
        mut conflict_locals,
        update_revisions,
        conflict_observed,
        ..
    } = planned;
    let mut blob_paths: HashMap<String, (PathBuf, String, u64)> = HashMap::new();
    // Flushed staged blobs and the stored names they take just before commit.
    let mut arriving: Vec<(tempfile::TempPath, PathBuf)> = Vec::new();
    for b in &x.manifest.blobs {
        let name = stored_name(b);
        let destination = blob_dir.join(&name);
        let staged = x.staged.remove(&b.archive_path);
        if destination.exists() {
            let (hash, _) = hash_file(&destination)?;
            if hash != b.sha256 {
                return Err(WorkbenchError::invalid(format!(
                    "Existing private blob {name} differs from the package blob with the same name"
                )));
            }
        } else {
            let path = staged.ok_or_else(|| {
                WorkbenchError::invalid(format!("Package is missing blob {}", b.archive_path))
            })?;
            // Staged blobs are closed once written, so each is opened again,
            // one at a time, to flush it before the write lock is taken.
            let file = std::fs::OpenOptions::new()
                .write(true)
                .open(&path)
                .map_err(err)?;
            crate::safety::sync_file(&file).map_err(err)?;
            arriving.push((path, destination.clone()));
        }
        blob_paths.insert(
            b.archive_path.clone(),
            (destination, b.sha256.clone(), b.size_bytes),
        );
    }
    #[cfg(test)]
    if let Some(hook) = BEFORE_WRITE.with(|hook| hook.borrow_mut().take()) {
        hook();
    }
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(err)?;
    // Each question records the local copy as planned. With the write lock
    // held it can no longer change, so if anything was saved since planning,
    // a copy edited since stops the import here rather than being stored as
    // the question's local side.
    if data_version(&tx)? != planned_version
        && !conflicts_unchanged(store, &workspace_id, &conflict_observed)?
    {
        return Err(preview_again());
    }
    if let Some(workspace) = new_workspace.take() {
        // The folder is the only unique field a researcher chooses.
        workspace.insert(&tx).map_err(|error| {
            if error.code == "storage_conflict" {
                folder_in_use(None)
            } else {
                error
            }
        })?;
    }
    let import_id = random_id("exchange")?;
    let timestamp = now();
    tx.execute("INSERT INTO exchange_imports(id,workspace_id,package_hash,source_namespace,manifest_json,decisions_json,summary_json,imported_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)", params![import_id, workspace_id, x.package_hash, x.manifest.source_namespace, serde_json::to_string(&x.manifest).map_err(err)?, serde_json::to_string(&decisions).map_err(err)?, json!({"outcome":"in_progress"}).to_string(), timestamp]).map_err(err)?;
    let order = [
        "paper",
        "source",
        "execution",
        "claim",
        "evidence",
        "note",
        "anchor",
        "task",
        "checkpoint",
        "application",
        "build",
        "response",
        "experiment",
        "specification",
        "series",
        "binding",
        "bibliography",
        "literature",
        "theory",
        "check",
        "direction",
    ];
    let mut conflicts = 0usize;
    let mut imported_blob_names: BTreeMap<String, (String, u64, String)> = BTreeMap::new();
    // Every packaged artifact gets its row before any object points at it,
    // and the sender's ID maps to it, so evidence targets, series records
    // and execution outputs refer to this project's own rows.
    let registered = register_artifacts(
        &tx,
        &x.manifest.blobs,
        &blob_paths,
        &workspace_id,
        &timestamp,
        &mut map,
    )?;
    for (path, (hash, size, role)) in &registered {
        imported_blob_names.insert(path.clone(), (hash.clone(), *size, role.clone()));
    }
    let mut register_blob = |archive_path: &str, role: &str| -> Option<String> {
        blob_paths.get(archive_path).map(|(p, hash, size)| {
            imported_blob_names.insert(
                p.to_string_lossy().into_owned(),
                (hash.clone(), *size, role.to_string()),
            );
            p.to_string_lossy().into_owned()
        })
    };
    for kind in order {
        for d in decisions.iter().filter(|d| d.kind == kind) {
            let mut value = x.object(&d.kind, &d.id)?;
            rewrite_ids(&mut value, &map);
            // Older packages name no artifact IDs; match those by hash.
            remap_artifacts_by_hash(&tx, &workspace_id, &mut value)?;
            let id = d.new_id.clone().unwrap_or_else(|| d.id.clone());
            // An open question belongs to one exact pair of values. Retire
            // obsolete proposals, leaving completed decisions and import history.
            if matches!(d.outcome.as_str(), "updated" | "identical" | "conflict") {
                let current = conflict_locals
                    .get(&(d.kind.clone(), id.clone()))
                    .map(|local| question_key(&d.kind, local, &value));
                let asked = recorded_questions(
                    &tx,
                    &workspace_id,
                    &d.kind,
                    &id,
                    "open",
                    &x.manifest.source_namespace,
                )?;
                for (question, key) in asked {
                    if current.as_ref() != Some(&key) {
                        tx.execute(
                            "DELETE FROM exchange_conflicts WHERE id=?1 AND state='open'",
                            [question],
                        )
                        .map_err(err)?;
                    }
                }
            }
            match d.outcome.as_str() {
                "identical" => {
                    tx.execute("INSERT INTO exchange_bases(workspace_id,source_namespace,kind,source_id,local_id,value_json) VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT(workspace_id,source_namespace,kind,source_id) DO UPDATE SET value_json=excluded.value_json,local_id=excluded.local_id WHERE COALESCE(json_extract(excluded.value_json,'$.revision'),-1) >= COALESCE(json_extract(exchange_bases.value_json,'$.revision'),-1)",params![workspace_id,x.manifest.source_namespace,d.kind,d.id,id,value.to_string()]).map_err(err)?;
                    continue;
                }
                "updated" => {
                    // Only the sender changed it since the version both last
                    // shared. A local edit since planning stops the import
                    // rather than being overwritten.
                    let taken = taken(&d.kind, &value, &x.manifest.source_namespace)?;
                    let revision = update_revisions
                        .get(&(d.kind.clone(), id.clone()))
                        .copied()
                        .ok_or_else(|| WorkbenchError::conflict("Preview the import again."))?;
                    if !write_taken(&tx, &workspace_id, &id, &taken, revision)? {
                        return Err(WorkbenchError::conflict(
                            "This project changed during the import. Import the package again.",
                        ));
                    }
                    tx.execute("INSERT INTO exchange_bases(workspace_id,source_namespace,kind,source_id,local_id,value_json) VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT(workspace_id,source_namespace,kind,source_id) DO UPDATE SET value_json=excluded.value_json,local_id=excluded.local_id",params![workspace_id,x.manifest.source_namespace,d.kind,d.id,id,value.to_string()]).map_err(err)?;
                    continue;
                }
                "conflict" => {
                    let local = conflict_locals
                        .remove(&(d.kind.clone(), id.clone()))
                        .unwrap_or(Value::Null);
                    // Already decided: the researcher kept this local value
                    // against this imported one.
                    let key = question_key(&d.kind, &local, &value);
                    let decided = recorded_questions(
                        &tx,
                        &workspace_id,
                        &d.kind,
                        &id,
                        "kept_local",
                        &x.manifest.source_namespace,
                    )?
                    .into_iter()
                    .any(|(_, kept)| kept == key);
                    if decided {
                        continue;
                    }
                    let base:Option<String>=tx.query_row("SELECT value_json FROM exchange_bases WHERE workspace_id=?1 AND source_namespace=?2 AND kind=?3 AND source_id=?4 AND local_id=?5",params![workspace_id,x.manifest.source_namespace,d.kind,d.id,id],|r|r.get(0)).optional().map_err(err)?;
                    conflicts += 1;
                    // One open question per object and sender: a package
                    // imported again updates it rather than asking twice.
                    tx.execute("INSERT INTO exchange_conflicts(id,import_id,workspace_id,object_kind,object_id,local_json,imported_json,state,recorded_at,base_json) SELECT ?1,?2,?3,?4,?5,?6,?7,'open',?8,?9 WHERE NOT EXISTS (SELECT 1 FROM exchange_conflicts c JOIN exchange_imports i ON i.id=c.import_id WHERE c.workspace_id=?3 AND c.object_kind=?4 AND c.object_id=?5 AND c.state='open' AND i.source_namespace=?10)",
                        params![random_id("conflict")?, import_id, workspace_id, d.kind, id, local.to_string(), value.to_string(), timestamp, base,x.manifest.source_namespace]).map_err(err)?;
                    continue;
                }
                _ => {}
            }
            match kind {
                "paper" => {
                    tx.execute("INSERT INTO papers(id,workspace_id,title,role,current_revision_id,created_at,updated_at) VALUES(?1,?2,?3,?4,NULL,?5,?6)", params![id, workspace_id, text(&value,"title"), str_of(&value,"role").unwrap_or_else(|| "other".into()), text(&value,"createdAt"), text(&value,"updatedAt")]).map_err(err)?;
                    let kind = value["documentType"].as_str().unwrap_or_else(|| {
                        research::legacy_document_type(value["role"].as_str().unwrap_or("other"))
                    });
                    research::validate_document_type(kind)?;
                    tx.execute(
                        "UPDATE papers SET document_type=?2,pinned=?3,archived=?4 WHERE id=?1",
                        params![
                            id,
                            kind,
                            value["pinned"].as_bool().unwrap_or(false),
                            value["archived"].as_bool().unwrap_or(false)
                        ],
                    )
                    .map_err(err)?;
                    let mut current: Option<String> = None;
                    for r in value["revisions"].as_array().into_iter().flatten() {
                        let rid = text(r, "id");
                        let text_reference = str_of(r, "textReference")
                            .and_then(|p| register_blob(&p, "paper_text"));
                        let compiled_id = match str_of(r, "compiledSha256").and_then(|sha| {
                            x.manifest.blobs.iter().find(|b| b.sha256 == sha).cloned()
                        }) {
                            Some(b) => match register_blob(&b.archive_path, "compiled_pdf") {
                                Some(path) => {
                                    tx.execute("INSERT OR IGNORE INTO artifacts(id,workspace_id,content_hash,media_kind,size_bytes,origin,storage_reference,original_path,created_at) VALUES(?1,?2,?3,'pdf',?4,'exchange_import',?5,NULL,?6)", params![random_id("artifact")?, workspace_id, b.sha256, b.size_bytes as i64, path, timestamp]).map_err(err)?;
                                    tx.query_row("SELECT id FROM artifacts WHERE workspace_id=?1 AND content_hash=?2 AND media_kind='pdf'", params![workspace_id, b.sha256], |row| row.get::<_, String>(0)).optional().map_err(err)?
                                }
                                None => None,
                            },
                            None => None,
                        };
                        let input_kind = str_of(r, "inputKind").unwrap_or_else(|| "text".into());
                        // Reviews, page views, and captured-file reads find the
                        // paper's own file by its hash and input kind.
                        let content_hash = text(r, "contentHash");
                        let paper_file = x
                            .manifest
                            .blobs
                            .iter()
                            .filter(|b| b.sha256 == content_hash)
                            .max_by_key(|b| b.role != "paper_text");
                        if let Some(b) = paper_file {
                            if let Some(path) = register_blob(&b.archive_path, "paper_file") {
                                tx.execute("INSERT OR IGNORE INTO artifacts(id,workspace_id,content_hash,media_kind,size_bytes,origin,storage_reference,original_path,created_at) VALUES(?1,?2,?3,?4,?5,'exchange_import',?6,NULL,?7)", params![random_id("artifact")?, workspace_id, b.sha256, input_kind, b.size_bytes as i64, path, timestamp]).map_err(err)?;
                            }
                        }
                        tx.execute("INSERT INTO paper_revisions(id,paper_id,input_kind,entrypoint,dependency_manifest_json,content_hash,text_reference,compiled_artifact_id,extraction_json,capture_complete,captured_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)", params![rid, id, input_kind, text(r,"entrypoint"), json_text(r,"dependencyManifest").unwrap_or_else(|| "{}".into()), content_hash, text_reference, compiled_id, json_text(r,"extraction").unwrap_or_else(|| "{}".into()), r["captureComplete"].as_bool().unwrap_or(false), text(r,"capturedAt")]).map_err(err)?;
                        current = Some(rid);
                    }
                    if let Some(current) = value["currentRevisionId"]
                        .as_str()
                        .map(str::to_string)
                        .or(current)
                    {
                        tx.execute(
                            "UPDATE papers SET current_revision_id=?2 WHERE id=?1",
                            params![id, current],
                        )
                        .map_err(err)?;
                    }
                }
                "source" => {
                    tx.execute("INSERT INTO sources(id,workspace_id,title,citation_key,identifiers_json,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7)", params![id, workspace_id, text(&value,"title"), str_of(&value,"citationKey"), json_text(&value,"identifiers").unwrap_or_else(|| "{}".into()), text(&value,"createdAt"), text(&value,"updatedAt")]).map_err(err)?;
                    for v in value["versions"].as_array().into_iter().flatten() {
                        let text_reference = str_of(v, "textReference")
                            .and_then(|p| register_blob(&p, "source_text"));
                        tx.execute("INSERT INTO source_versions(id,source_id,version_label,locator,access_state,acquired_via,accessed_at,content_hash,text_reference,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)", params![text(v,"id"), id, str_of(v,"versionLabel"), str_of(v,"locator"), str_of(v,"accessState").unwrap_or_else(|| "metadata".into()), text(v,"acquiredVia"), str_of(v,"accessedAt"), str_of(v,"contentHash"), text_reference, text(v,"createdAt")]).map_err(err)?;
                    }
                }
                "execution" => {
                    let mut output_manifest = value["outputManifest"].clone();
                    if let Some(artifacts) = output_manifest["artifacts"].as_array_mut() {
                        for a in artifacts.iter_mut() {
                            let hash = text(a, "contentHash");
                            let Some(b) = x.manifest.blobs.iter().find(|b| b.sha256 == hash) else {
                                a["artifactId"] = Value::Null;
                                a["unavailable"] = Value::String("artifact not packaged".into());
                                continue;
                            };
                            let Some(path) = register_blob(&b.archive_path, "execution_output")
                            else {
                                continue;
                            };
                            // The sender's artifact, already registered and mapped.
                            if let Some(local) = a["artifactId"]
                                .as_str()
                                .and_then(|aid| local_artifact(&tx, &workspace_id, aid, &hash))
                            {
                                a["artifactId"] = Value::String(local);
                                a["sourceExecutionId"] = Value::String(id.clone());
                                continue;
                            }
                            let suffix = Path::new(&b.archive_path)
                                .extension()
                                .and_then(|e| e.to_str())
                                .unwrap_or("bin")
                                .to_string();
                            let aid = random_id("artifact")?;
                            tx.execute("INSERT OR IGNORE INTO artifacts(id,workspace_id,content_hash,media_kind,size_bytes,origin,storage_reference,original_path,created_at) VALUES(?1,?2,?3,?4,?5,'exchange_import',?6,NULL,?7)", params![aid, workspace_id, hash, suffix, b.size_bytes as i64, path, timestamp]).map_err(err)?;
                            let resolved: String = tx.query_row("SELECT id FROM artifacts WHERE workspace_id=?1 AND content_hash=?2 AND media_kind=?3", params![workspace_id, hash, suffix], |row| row.get(0)).map_err(err)?;
                            a["artifactId"] = Value::String(resolved);
                            a["sourceExecutionId"] = Value::String(id.clone());
                        }
                    }
                    tx.execute("INSERT INTO research_executions(id,workspace_id,session_id,binding_id,provider_turn_id,tool_call_id,profile_id,adapter,command_json,cwd,environment_identity,input_manifest_json,dependency_hash,outcome,started_at,ended_at,exit_status,stdout_text,stderr_text,output_manifest_json,validation_json,snapshot_consistency,created_at) VALUES(?1,?2,NULL,NULL,NULL,NULL,NULL,?3,?4,?5,NULL,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17)", params![id, workspace_id, text(&value,"adapter"), json_text(&value,"command").unwrap_or_else(|| "[]".into()), text(&value,"cwd"), json_text(&value,"inputManifest").unwrap_or_else(|| "{}".into()), text(&value,"dependencyHash"), str_of(&value,"outcome").unwrap_or_else(|| "outcome_unknown".into()), str_of(&value,"startedAt"), str_of(&value,"endedAt"), value["exitStatus"].as_i64(), str_of(&value,"stdout"), str_of(&value,"stderr"), output_manifest.to_string(), stamp(&value["validation"], &x.manifest.source_namespace).to_string(), str_of(&value,"snapshotConsistency").unwrap_or_else(|| "uncertain".into()), text(&value,"createdAt")]).map_err(err)?;
                    for r in value["structuredResults"].as_array().into_iter().flatten() {
                        let mut body = r["body"].clone();
                        body["sourceExecutionId"] = Value::String(id.clone());
                        tx.execute("INSERT OR IGNORE INTO structured_results(id,execution_id,result_id,body_json,created_at) VALUES(?1,?2,?3,?4,?5)", params![random_id("result")?, id, text(r,"resultId"), body.to_string(), timestamp]).map_err(err)?;
                    }
                }
                "claim" => {
                    let (state, sender_status) = claim_status(&value);
                    tx.execute("INSERT INTO claims(id,workspace_id,paper_id,current_version_id,workflow_state,created_at,updated_at) VALUES(?1,?2,?3,NULL,?4,?5,?6)", params![id, workspace_id, str_of(&value,"paperId").filter(|p| paper_exists(&tx, p)), state, text(&value,"createdAt"), text(&value,"updatedAt")]).map_err(err)?;
                    for v in value["versions"].as_array().into_iter().flatten() {
                        let origin = match &sender_status {
                            Some(status) => imported_mark(status, &text(v, "origin")),
                            None => text(v, "origin"),
                        };
                        tx.execute("INSERT INTO claim_versions(id,claim_id,version,claim_text,kind,origin,paper_locator_json,dependency_hash,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)", params![text(v,"id"), id, v["version"].as_i64().unwrap_or(1), text(v,"claim"), text(v,"kind"), origin, json_text(v,"paperLocator"), str_of(v,"dependencyHash"), text(v,"createdAt")]).map_err(err)?;
                    }
                    if let Some(current) = str_of(&value, "versionId") {
                        tx.execute(
                            "UPDATE claims SET current_version_id=?2 WHERE id=?1",
                            params![id, current],
                        )
                        .map_err(err)?;
                    }
                }
                "evidence" => {
                    let claim_version = text(&value, "claimVersionId");
                    let exists: bool = tx
                        .query_row(
                            "SELECT EXISTS(SELECT 1 FROM claim_versions WHERE id=?1)",
                            [&claim_version],
                            |r| r.get(0),
                        )
                        .map_err(err)?;
                    if !exists {
                        continue;
                    }
                    let target_type = text(&value, "targetType");
                    let mut target_id = text(&value, "targetId");
                    let registered_target = target_type == "artifact"
                        && str_of(&value, "targetSha256").is_some_and(|sha| {
                            local_artifact(&tx, &workspace_id, &target_id, &sha).is_some()
                        });
                    if let Some(sha) = str_of(&value, "targetSha256").filter(|_| !registered_target)
                    {
                        let local: Option<String> = tx.query_row("SELECT id FROM artifacts WHERE workspace_id=?1 AND content_hash=?2 ORDER BY created_at LIMIT 1", params![workspace_id, sha], |r| r.get(0)).optional().map_err(err)?;
                        if let Some(local) = local {
                            target_id = local;
                        }
                    }
                    let (assessment, assessor) = evidence_status(&value);
                    tx.execute("INSERT INTO evidence_links(id,workspace_id,claim_version_id,target_type,target_id,locator_json,relation,assessment,assessor,dependency_hash,freshness,stale_reason,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,'unknown',?11,?12,?13)", params![id, workspace_id, claim_version, target_type, target_id, json_text(&value,"locator"), text(&value,"relation"), assessment, assessor, str_of(&value,"dependencyHash"), Some("imported from an exchange package; dependency freshness is not tracked across stores"), text(&value,"createdAt"), text(&value,"updatedAt")]).map_err(err)?;
                    for v in value["verifications"].as_array().into_iter().flatten() {
                        tx.execute("INSERT INTO verification_records(id,evidence_link_id,method,checker_identity,input_hashes_json,observed_result_json,limitations,passed,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)", params![text(v,"id"), id, text(v,"method"), text(v,"checkerIdentity"), json_text(v,"inputHashes").unwrap_or_else(|| "[]".into()), stamp(&v["observedResult"], &x.manifest.source_namespace).to_string(), text(v,"limitations"), v["passed"].as_bool().unwrap_or(false), text(v,"createdAt")]).map_err(err)?;
                    }
                }
                "note" => {
                    let (state, origin) = note_status(&value);
                    tx.execute("INSERT INTO research_notes(id,workspace_id,paper_id,kind,body,state,origin,pinned,revision,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,1,?9,?10)", params![id, workspace_id, str_of(&value,"paperId").filter(|p| paper_exists(&tx, p)), text(&value,"kind"), text(&value,"body"), state, origin, value["pinned"].as_bool().unwrap_or(false), text(&value,"createdAt"), text(&value,"updatedAt")]).map_err(err)?;
                }
                record_kind => {
                    if value["body"].is_null() {
                        return Err(WorkbenchError::invalid(format!("Record {id} has no body")));
                    }
                    let body =
                        record_body(record_kind, &value["body"], &x.manifest.source_namespace);
                    tx.execute("INSERT INTO project_records(id,workspace_id,kind,revision,body_json,updated_at) VALUES(?1,?2,?3,1,?4,?5)", params![id, workspace_id, record_kind, body.to_string(), timestamp]).map_err(err)?;
                }
            }
            tx.execute("INSERT INTO exchange_bases(workspace_id,source_namespace,kind,source_id,local_id,value_json) VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT(workspace_id,source_namespace,kind,source_id) DO UPDATE SET value_json=excluded.value_json,local_id=excluded.local_id",params![workspace_id,x.manifest.source_namespace,d.kind,d.id,id,value.to_string()]).map_err(err)?;
        }
    }
    for (path, (hash, size, role)) in &imported_blob_names {
        let suffix = Path::new(path)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("bin");
        let media = if role == "compiled_pdf" {
            "pdf".to_string()
        } else {
            suffix.to_string()
        };
        // A paper's file already has its row, under the revision's input kind,
        // and a registered artifact under the sender's media kind.
        if role != "paper_file" && !registered.contains_key(path) {
            tx.execute("INSERT OR IGNORE INTO artifacts(id,workspace_id,content_hash,media_kind,size_bytes,origin,storage_reference,original_path,created_at) VALUES(?1,?2,?3,?4,?5,'exchange_import',?6,NULL,?7)", params![random_id("artifact")?, workspace_id, hash, media, *size as i64, path, timestamp]).map_err(err)?;
        }
        tx.execute("INSERT OR IGNORE INTO retained_blobs(storage_reference,reference_type,reference_id,reason,recorded_at) VALUES(?1,'exchange_import',?2,?3,?4)", params![path, import_id, format!("imported from exchange package {}", &x.package_hash[..12]), timestamp]).map_err(err)?;
    }
    let count = |o: &str| decisions.iter().filter(|d| d.outcome == o).count();
    let summary = json!({"new":count("new"),"identical":count("identical"),"updated":count("updated"),"remapped":count("remapped"),"conflicts":conflicts,"blobs":imported_blob_names.len(),"createdWorkspace":created});
    tx.execute(
        "UPDATE exchange_imports SET summary_json=?2 WHERE id=?1",
        params![import_id, summary.to_string()],
    )
    .map_err(err)?;
    // Its hash was checked as it was written, and the name is the hash, so a
    // file that took the name meanwhile already holds these bytes and is left
    // as it is, never removed with this import's own.
    let mut placed = PlacedBlobs::default();
    for (staged, destination) in arriving {
        if destination.exists() {
            continue;
        }
        let file = std::fs::OpenOptions::new()
            .write(true)
            .open(&staged)
            .map_err(err)?;
        let tmp = tempfile::NamedTempFile::from_parts(file, staged);
        crate::safety::persist_file(tmp, &destination).map_err(|e| err(e.error))?;
        placed.0.push(destination);
    }
    tx.commit().map_err(err)?;
    placed.0.clear();
    Ok(ImportReport {
        import_id,
        workspace_id,
        new: count("new"),
        identical: count("identical"),
        updated: count("updated"),
        remapped: count("remapped"),
        conflicts,
        blobs: imported_blob_names.len(),
        limitations: x.manifest.limitations,
    })
}
/// The verified hash names the stored file, and the package's own name is ignored:
/// private blobs are found by name, so a name a package chose could stand in for
/// content it does not hold. Only the suffix travels, as the file's type.
/// The refusal for a new project whose folder already belongs to a project.
pub(super) fn folder_in_use(owner: Option<&str>) -> WorkbenchError {
    let project = owner.map_or_else(
        || "a project".to_string(),
        |name| format!("the project “{name}”"),
    );
    WorkbenchError::invalid(format!(
        "That folder already belongs to {project}. Choose another folder, or open that project and import with Merge into this project."
    ))
}

/// Refuses a new-project import into a folder that already has a project.
pub(super) fn refuse_used_folder(store: &Store, root: Option<&str>) -> WorkbenchResult<()> {
    let Some(root) = root.filter(|root| !root.trim().is_empty()) else {
        return Ok(());
    };
    // A folder that cannot be resolved is refused by the project checks.
    match store.workspace_for_folder(root) {
        Ok(Some(owner)) => Err(folder_in_use(Some(&owner.name))),
        _ => Ok(()),
    }
}

/// What makes two questions about one object the same: both values as sent,
/// and the local revision a decision is written against. Bookkeeping that
/// fingerprints ignore, such as evidence freshness, never reopens a settled
/// question or replaces an open one.
type QuestionKey = (String, Option<i64>, String);

fn question_key(kind: &str, local: &Value, imported: &Value) -> QuestionKey {
    let revision = local["revision"].as_i64();
    let (mut local, mut imported) = (local.clone(), imported.clone());
    as_sent(kind, &mut local);
    as_sent(kind, &mut imported);
    (fingerprint(&local), revision, fingerprint(&imported))
}

/// This project's questions about one object from one sender, in `state`.
fn recorded_questions(
    tx: &rusqlite::Connection,
    ws: &str,
    kind: &str,
    id: &str,
    state: &str,
    namespace: &str,
) -> WorkbenchResult<Vec<(String, QuestionKey)>> {
    let mut statement = tx
        .prepare("SELECT id,local_json,imported_json FROM exchange_conflicts WHERE workspace_id=?1 AND object_kind=?2 AND object_id=?3 AND state=?4 AND import_id IN (SELECT id FROM exchange_imports WHERE workspace_id=?1 AND source_namespace=?5)")
        .map_err(err)?;
    let rows = statement
        .query_map(params![ws, kind, id, state, namespace], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;
    Ok(rows
        .into_iter()
        .map(|(question, local, imported)| {
            let parse = |json: &str| serde_json::from_str(json).unwrap_or(Value::Null);
            let key = question_key(kind, &parse(&local), &parse(&imported));
            (question, key)
        })
        .collect())
}

fn stored_name(blob: &BlobEntry) -> String {
    let suffix = Path::new(&blob.archive_path)
        .extension()
        .and_then(|suffix| suffix.to_str())
        .filter(|suffix| suffix.len() <= 16 && suffix.bytes().all(|b| b.is_ascii_alphanumeric()));
    match suffix {
        Some(suffix) => format!("{}.{suffix}", blob.sha256),
        None => blob.sha256.clone(),
    }
}
/// Register one artifact row per sender artifact a blob holds, and map each
/// sender ID to the local row: an existing one with the same bytes and media
/// kind in this project, or a new one. A blob from an older package that
/// names no IDs is registered under its suffix when an evidence link or a
/// record refers to it, so a lookup by hash finds it. Returns the registered
/// blobs by stored path, for their retention rows.
fn register_artifacts(
    tx: &rusqlite::Transaction<'_>,
    blobs: &[BlobEntry],
    paths: &HashMap<String, (PathBuf, String, u64)>,
    workspace_id: &str,
    timestamp: &str,
    map: &mut HashMap<String, String>,
) -> WorkbenchResult<BTreeMap<String, (String, u64, String)>> {
    let mut registered = BTreeMap::new();
    for blob in blobs {
        let Some((path, hash, size)) = paths.get(&blob.archive_path) else {
            continue;
        };
        let suffix = Path::new(&blob.archive_path)
            .extension()
            .and_then(|e| e.to_str())
            .and_then(media_kind)
            .unwrap_or("bin")
            .to_string();
        let mut wanted: Vec<(Option<&str>, String)> = blob
            .artifacts
            .iter()
            .filter(|a| !a.id.is_empty() && a.id.len() <= 128)
            .map(|a| {
                let media = media_kind(&a.media_kind).unwrap_or(&suffix).to_string();
                (Some(a.id.as_str()), media)
            })
            .collect();
        if wanted.is_empty()
            && matches!(
                blob.role.as_str(),
                "evidence_target" | "referenced_artifact"
            )
        {
            wanted.push((None, suffix));
        }
        if wanted.is_empty() {
            continue;
        }
        let path = path.to_string_lossy().into_owned();
        for (sender, media) in wanted {
            tx.execute("INSERT OR IGNORE INTO artifacts(id,workspace_id,content_hash,media_kind,size_bytes,origin,storage_reference,original_path,created_at) VALUES(?1,?2,?3,?4,?5,'exchange_import',?6,NULL,?7)", params![random_id("artifact")?, workspace_id, hash, media, *size as i64, path, timestamp]).map_err(err)?;
            let local: String = tx
                .query_row(
                    "SELECT id FROM artifacts WHERE workspace_id=?1 AND content_hash=?2 AND media_kind=?3",
                    params![workspace_id, hash, media],
                    |row| row.get(0),
                )
                .map_err(err)?;
            if let Some(sender) = sender {
                map.insert(sender.to_string(), local);
            }
        }
        registered.insert(path, (hash.clone(), *size, blob.role.clone()));
    }
    Ok(registered)
}

fn paper_exists(tx: &rusqlite::Transaction<'_>, id: &str) -> bool {
    tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM papers WHERE id=?1)",
        [id],
        |r| r.get::<_, bool>(0),
    )
    .unwrap_or(false)
}
