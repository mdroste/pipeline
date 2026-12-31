//! Writing one new object of a package into the project: a function for each
//! kind. `selection.rs::load_object` reads the same kinds for a package, so a
//! field added there needs its place here.
use super::authority::{claim_status, evidence_status, note_status, record_body, stamp};
use super::import_plan::local_artifact;
use super::types::ExchangeManifest;
use super::{err, json_text, random_id, str_of, text};
use crate::workbench::research::{self, imported_mark};
use crate::workbench::store::{WorkbenchError, WorkbenchResult};
use rusqlite::{params, OptionalExtension as _, Transaction};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// Every kind an import writes, each after the kinds it refers to. An object of
/// any other kind is left out.
pub(super) const KINDS: [&str; 21] = [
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

/// The import every writer adds to.
pub(super) struct Import<'a> {
    pub(super) tx: &'a Transaction<'a>,
    pub(super) workspace_id: &'a str,
    pub(super) manifest: &'a ExchangeManifest,
    pub(super) timestamp: &'a str,
}

/// The package's files: where each is stored, and which the import used.
pub(super) struct Blobs {
    /// By the package's own name: the stored path, hash and size.
    pub(super) paths: HashMap<String, (PathBuf, String, u64)>,
    /// By stored path: the hash, the size, and what it is used as.
    pub(super) used: BTreeMap<String, (String, u64, String)>,
}

impl Blobs {
    /// Marks a file as used and returns its stored path, or `None` when the
    /// package has no such file.
    fn register(&mut self, archive_path: &str, role: &str) -> Option<String> {
        let (path, hash, size) = self.paths.get(archive_path)?;
        let stored = path.to_string_lossy().into_owned();
        self.used
            .insert(stored.clone(), (hash.clone(), *size, role.to_string()));
        Some(stored)
    }
}

/// Writes one new object. False when it was left out.
pub(super) fn insert(
    import: &Import<'_>,
    blobs: &mut Blobs,
    kind: &str,
    id: &str,
    value: &Value,
) -> WorkbenchResult<bool> {
    match kind {
        "paper" => insert_paper(import, blobs, id, value)?,
        "source" => insert_source(import, blobs, id, value)?,
        "execution" => insert_execution(import, blobs, id, value)?,
        "claim" => insert_claim(import, id, value)?,
        "evidence" => return insert_evidence(import, id, value),
        "note" => insert_note(import, id, value)?,
        record_kind => insert_record(import, record_kind, id, value)?,
    }
    Ok(true)
}

/// A document, its versions, and the files they name.
fn insert_paper(
    import: &Import<'_>,
    blobs: &mut Blobs,
    id: &str,
    value: &Value,
) -> WorkbenchResult<()> {
    let Import {
        tx,
        workspace_id,
        manifest,
        timestamp,
    } = *import;
    tx.execute("INSERT INTO papers(id,workspace_id,title,role,current_revision_id,created_at,updated_at) VALUES(?1,?2,?3,?4,NULL,?5,?6)", params![id, workspace_id, text(value,"title"), str_of(value,"role").unwrap_or_else(|| "other".into()), text(value,"createdAt"), text(value,"updatedAt")]).map_err(err)?;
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
        let text_reference =
            str_of(r, "textReference").and_then(|p| blobs.register(&p, "paper_text"));
        let compiled_id = match str_of(r, "compiledSha256")
            .and_then(|sha| manifest.blobs.iter().find(|b| b.sha256 == sha))
        {
            Some(b) => match blobs.register(&b.archive_path, "compiled_pdf") {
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
        let paper_file = manifest
            .blobs
            .iter()
            .filter(|b| b.sha256 == content_hash)
            .max_by_key(|b| b.role != "paper_text");
        if let Some(b) = paper_file {
            if let Some(path) = blobs.register(&b.archive_path, "paper_file") {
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
    Ok(())
}

/// A literature source and its captured versions.
fn insert_source(
    import: &Import<'_>,
    blobs: &mut Blobs,
    id: &str,
    value: &Value,
) -> WorkbenchResult<()> {
    let Import {
        tx, workspace_id, ..
    } = *import;
    tx.execute("INSERT INTO sources(id,workspace_id,title,citation_key,identifiers_json,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7)", params![id, workspace_id, text(value,"title"), str_of(value,"citationKey"), json_text(value,"identifiers").unwrap_or_else(|| "{}".into()), text(value,"createdAt"), text(value,"updatedAt")]).map_err(err)?;
    for v in value["versions"].as_array().into_iter().flatten() {
        let text_reference =
            str_of(v, "textReference").and_then(|p| blobs.register(&p, "source_text"));
        tx.execute("INSERT INTO source_versions(id,source_id,version_label,locator,access_state,acquired_via,accessed_at,content_hash,text_reference,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)", params![text(v,"id"), id, str_of(v,"versionLabel"), str_of(v,"locator"), str_of(v,"accessState").unwrap_or_else(|| "metadata".into()), text(v,"acquiredVia"), str_of(v,"accessedAt"), str_of(v,"contentHash"), text_reference, text(v,"createdAt")]).map_err(err)?;
    }
    Ok(())
}

/// A finished run and its results. Outputs point at this project's own files.
fn insert_execution(
    import: &Import<'_>,
    blobs: &mut Blobs,
    id: &str,
    value: &Value,
) -> WorkbenchResult<()> {
    let Import {
        tx,
        workspace_id,
        manifest,
        timestamp,
    } = *import;
    let mut output_manifest = value["outputManifest"].clone();
    if let Some(artifacts) = output_manifest["artifacts"].as_array_mut() {
        for a in artifacts.iter_mut() {
            let hash = text(a, "contentHash");
            let Some(b) = manifest.blobs.iter().find(|b| b.sha256 == hash) else {
                a["artifactId"] = Value::Null;
                a["unavailable"] = Value::String("artifact not packaged".into());
                continue;
            };
            let Some(path) = blobs.register(&b.archive_path, "execution_output") else {
                continue;
            };
            // The sender's artifact, already registered and mapped.
            if let Some(local) = a["artifactId"]
                .as_str()
                .and_then(|aid| local_artifact(tx, workspace_id, aid, &hash))
            {
                a["artifactId"] = Value::String(local);
                a["sourceExecutionId"] = Value::String(id.to_string());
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
            a["sourceExecutionId"] = Value::String(id.to_string());
        }
    }
    tx.execute("INSERT INTO research_executions(id,workspace_id,session_id,binding_id,provider_turn_id,tool_call_id,profile_id,adapter,command_json,cwd,environment_identity,input_manifest_json,dependency_hash,outcome,started_at,ended_at,exit_status,stdout_text,stderr_text,output_manifest_json,validation_json,snapshot_consistency,created_at) VALUES(?1,?2,NULL,NULL,NULL,NULL,NULL,?3,?4,?5,NULL,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17)", params![id, workspace_id, text(value,"adapter"), json_text(value,"command").unwrap_or_else(|| "[]".into()), text(value,"cwd"), json_text(value,"inputManifest").unwrap_or_else(|| "{}".into()), text(value,"dependencyHash"), str_of(value,"outcome").unwrap_or_else(|| "outcome_unknown".into()), str_of(value,"startedAt"), str_of(value,"endedAt"), value["exitStatus"].as_i64(), str_of(value,"stdout"), str_of(value,"stderr"), output_manifest.to_string(), stamp(&value["validation"], &manifest.source_namespace).to_string(), str_of(value,"snapshotConsistency").unwrap_or_else(|| "uncertain".into()), text(value,"createdAt")]).map_err(err)?;
    for r in value["structuredResults"].as_array().into_iter().flatten() {
        let mut body = r["body"].clone();
        body["sourceExecutionId"] = Value::String(id.to_string());
        tx.execute("INSERT OR IGNORE INTO structured_results(id,execution_id,result_id,body_json,created_at) VALUES(?1,?2,?3,?4,?5)", params![random_id("result")?, id, text(r,"resultId"), body.to_string(), timestamp]).map_err(err)?;
    }
    Ok(())
}

/// A claim, with what the sender said about it kept as theirs.
fn insert_claim(import: &Import<'_>, id: &str, value: &Value) -> WorkbenchResult<()> {
    let Import {
        tx, workspace_id, ..
    } = *import;
    let (state, sender_status) = claim_status(value);
    tx.execute("INSERT INTO claims(id,workspace_id,paper_id,current_version_id,workflow_state,created_at,updated_at) VALUES(?1,?2,?3,NULL,?4,?5,?6)", params![id, workspace_id, str_of(value,"paperId").filter(|p| paper_exists(tx, p)), state, text(value,"createdAt"), text(value,"updatedAt")]).map_err(err)?;
    for v in value["versions"].as_array().into_iter().flatten() {
        let origin = match &sender_status {
            Some(status) => imported_mark(status, &text(v, "origin")),
            None => text(v, "origin"),
        };
        tx.execute("INSERT INTO claim_versions(id,claim_id,version,claim_text,kind,origin,paper_locator_json,dependency_hash,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)", params![text(v,"id"), id, v["version"].as_i64().unwrap_or(1), text(v,"claim"), text(v,"kind"), origin, json_text(v,"paperLocator"), str_of(v,"dependencyHash"), text(v,"createdAt")]).map_err(err)?;
    }
    if let Some(current) = str_of(value, "versionId") {
        tx.execute(
            "UPDATE claims SET current_version_id=?2 WHERE id=?1",
            params![id, current],
        )
        .map_err(err)?;
    }
    Ok(())
}

/// A link from a claim to its evidence. False when the claim did not come.
fn insert_evidence(import: &Import<'_>, id: &str, value: &Value) -> WorkbenchResult<bool> {
    let Import {
        tx,
        workspace_id,
        manifest,
        ..
    } = *import;
    let claim_version = text(value, "claimVersionId");
    let exists: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM claim_versions WHERE id=?1)",
            [&claim_version],
            |r| r.get(0),
        )
        .map_err(err)?;
    if !exists {
        return Ok(false);
    }
    let target_type = text(value, "targetType");
    let mut target_id = text(value, "targetId");
    let registered_target = target_type == "artifact"
        && str_of(value, "targetSha256")
            .is_some_and(|sha| local_artifact(tx, workspace_id, &target_id, &sha).is_some());
    if let Some(sha) = str_of(value, "targetSha256").filter(|_| !registered_target) {
        let local: Option<String> = tx.query_row("SELECT id FROM artifacts WHERE workspace_id=?1 AND content_hash=?2 ORDER BY created_at LIMIT 1", params![workspace_id, sha], |r| r.get(0)).optional().map_err(err)?;
        if let Some(local) = local {
            target_id = local;
        }
    }
    let (assessment, assessor) = evidence_status(value);
    tx.execute("INSERT INTO evidence_links(id,workspace_id,claim_version_id,target_type,target_id,locator_json,relation,assessment,assessor,dependency_hash,freshness,stale_reason,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,'unknown',?11,?12,?13)", params![id, workspace_id, claim_version, target_type, target_id, json_text(value,"locator"), text(value,"relation"), assessment, assessor, str_of(value,"dependencyHash"), Some("imported from an exchange package; dependency freshness is not tracked across stores"), text(value,"createdAt"), text(value,"updatedAt")]).map_err(err)?;
    for v in value["verifications"].as_array().into_iter().flatten() {
        tx.execute("INSERT INTO verification_records(id,evidence_link_id,method,checker_identity,input_hashes_json,observed_result_json,limitations,passed,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)", params![text(v,"id"), id, text(v,"method"), text(v,"checkerIdentity"), json_text(v,"inputHashes").unwrap_or_else(|| "[]".into()), stamp(&v["observedResult"], &manifest.source_namespace).to_string(), text(v,"limitations"), v["passed"].as_bool().unwrap_or(false), text(v,"createdAt")]).map_err(err)?;
    }
    Ok(true)
}

/// A note, marked as imported.
fn insert_note(import: &Import<'_>, id: &str, value: &Value) -> WorkbenchResult<()> {
    let Import {
        tx, workspace_id, ..
    } = *import;
    let (state, origin) = note_status(value);
    tx.execute("INSERT INTO research_notes(id,workspace_id,paper_id,kind,body,state,origin,pinned,revision,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,1,?9,?10)", params![id, workspace_id, str_of(value,"paperId").filter(|p| paper_exists(tx, p)), text(value,"kind"), text(value,"body"), state, origin, value["pinned"].as_bool().unwrap_or(false), text(value,"createdAt"), text(value,"updatedAt")]).map_err(err)?;
    Ok(())
}

/// Any other project record.
fn insert_record(
    import: &Import<'_>,
    record_kind: &str,
    id: &str,
    value: &Value,
) -> WorkbenchResult<()> {
    let Import {
        tx,
        workspace_id,
        manifest,
        timestamp,
    } = *import;
    if value["body"].is_null() {
        return Err(WorkbenchError::invalid(format!("Record {id} has no body")));
    }
    let body = record_body(record_kind, &value["body"], &manifest.source_namespace);
    tx.execute("INSERT INTO project_records(id,workspace_id,kind,revision,body_json,updated_at) VALUES(?1,?2,?3,1,?4,?5)", params![id, workspace_id, record_kind, body.to_string(), timestamp]).map_err(err)?;
    Ok(())
}

fn paper_exists(tx: &rusqlite::Transaction<'_>, id: &str) -> bool {
    tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM papers WHERE id=?1)",
        [id],
        |r| r.get::<_, bool>(0),
    )
    .unwrap_or(false)
}
