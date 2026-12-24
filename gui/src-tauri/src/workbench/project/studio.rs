//! Typed, optional manuscript, review, result and source work surfaces.
use super::*;
mod build_messages;
mod context;
mod literature;
mod manuscript;
mod results;
mod review;
mod synctex_paths;
mod tex_inputs;
pub(crate) use tex_inputs::refresh_manuscript_inputs;
mod theory;
mod zotero_import;
pub use build_messages::*;
pub use context::*;
pub use literature::*;
pub use manuscript::*;
pub use results::*;
pub use review::*;
pub use theory::*;
pub use zotero_import::*;
#[cfg(test)]
mod tests;

/// Deterministic id for an imported object, scoped to the workspace so the
/// same object imported into two projects yields two independent records.
/// Builds up to 1.0.2 hashed the fingerprint alone; that legacy id is looked
/// up in the same workspace so existing projects keep deduplicating against
/// it instead of growing a second record.
fn scoped_record(
    store: &Store,
    ws: &str,
    prefix: &str,
    kind: &str,
    fingerprint: &str,
) -> (String, Option<ProjectRecord>) {
    let scoped = format!(
        "{prefix}_{}",
        hash(format!("{ws}\0{fingerprint}").as_bytes())
    );
    let legacy = format!("{prefix}_{}", hash(fingerprint.as_bytes()));
    match record(store, ws, &scoped, kind)
        .ok()
        .or_else(|| record(store, ws, &legacy, kind).ok())
    {
        Some(old) => (old.id.clone(), Some(old)),
        None => (scoped, None),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "action",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum StudioAction {
    SaveConnection {
        expected_revision: i64,
        settings: super::connections::ConnectionSettings,
    },
    CaptureContext {
        source: SourceContextRequest,
    },
    ResponseContext {
        id: String,
        expected_revision: i64,
    },
    CreateFolder {
        path: String,
    },
    MoveEntry {
        from: String,
        to: String,
    },
    TrashEntry {
        path: String,
    },
    ImportFile {
        directory: String,
        source: String,
    },
    CreateFile {
        checkpoint_id: Option<String>,
        path: String,
        base64: String,
    },
    SaveText {
        checkpoint_id: Option<String>,
        path: String,
        expected_hash: String,
        content: String,
    },
    SaveBuild {
        id: Option<String>,
        expected_revision: i64,
        config: BuildConfig,
    },
    InspectBuild {
        execution_id: String,
    },
    InspectPages {
        execution_id: String,
        pages: Vec<u32>,
        note: String,
    },
    ImportFindings {
        package: FindingPackage,
        selected: Vec<String>,
    },
    ImportReport {
        revision_id: String,
        comments: Vec<ReportComment>,
    },
    SaveResponse {
        id: String,
        expected_revision: i64,
        response: ResponseDecision,
    },
    SaveExperiment {
        id: Option<String>,
        expected_revision: i64,
        experiment: Experiment,
    },
    SaveSpecification {
        id: Option<String>,
        expected_revision: i64,
        specification: Specification,
    },
    ImportResults {
        execution_id: String,
        artifact_id: String,
    },
    BindNumber {
        id: Option<String>,
        expected_revision: i64,
        binding: NumericBinding,
    },
    GenerateValues {
        checkpoint_id: String,
        path: String,
        values: Vec<ValueMacro>,
    },
    ImportBibliography {
        revision_id: String,
        selected: Vec<String>,
    },
    SaveLiterature {
        id: Option<String>,
        expected_revision: i64,
        note: LiteratureNote,
    },
    SaveTheory {
        id: Option<String>,
        expected_revision: i64,
        note: TheoryNote,
    },
    SaveCheck {
        id: Option<String>,
        expected_revision: i64,
        check: TheoryCheck,
    },
    SaveDirection {
        id: Option<String>,
        expected_revision: i64,
        direction: ResearchDirection,
    },
    ConvertDirection {
        id: String,
        expected_revision: i64,
    },
    PromoteTheory {
        checkpoint_id: String,
        path: String,
        theory_id: String,
        after_line: Option<usize>,
    },
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StudioMutation {
    pub workspace_id: String,
    pub operation_id: String,
    #[serde(flatten)]
    pub action: StudioAction,
}

pub fn studio_mutate(store: &Store, request: StudioMutation) -> WorkbenchResult<Value> {
    studio_mutate_as(store, tasks::Author::Researcher, request)
}
/// `studio_mutate` for `author`, whom a file it saves directly is recorded for.
pub(super) fn studio_mutate_as(
    store: &Store,
    author: tasks::Author,
    request: StudioMutation,
) -> WorkbenchResult<Value> {
    scope(store, &request.workspace_id)?;
    valid_id(&request.operation_id)?;
    let _guard = lock_waiting(store, &request.workspace_id)?;
    let receipt = match super::operations::begin(
        store,
        &request.operation_id,
        &serde_json::to_vec(&request).map_err(err)?,
        "Operation ID reused with different arguments",
        "Refresh and inspect records; no automatic retry",
    )? {
        super::operations::Begin::Replay(value) => return Ok(value),
        super::operations::Begin::Started(receipt) => receipt,
    };
    let ws = &request.workspace_id;
    // These read an edit's copy before writing to it, so a save the app
    // stopped during is put right first.
    if let StudioAction::CreateFile {
        checkpoint_id: Some(cp),
        ..
    }
    | StudioAction::SaveText {
        checkpoint_id: Some(cp),
        ..
    }
    | StudioAction::GenerateValues {
        checkpoint_id: cp, ..
    }
    | StudioAction::PromoteTheory {
        checkpoint_id: cp, ..
    } = &request.action
    {
        tasks::recover_saves(store, ws, cp)?;
    }
    let value = match request.action {
        StudioAction::SaveConnection {
            expected_revision,
            settings,
        } => serde_json::to_value(super::connections::save_connection(
            store,
            ws,
            expected_revision,
            settings,
        )?)
        .map_err(err)?,
        StudioAction::CaptureContext { source } => {
            serde_json::to_value(capture_context(store, ws, source, &request.operation_id)?)
                .map_err(err)?
        }
        StudioAction::ResponseContext {
            id,
            expected_revision,
        } => serde_json::to_value(response_context(
            store,
            ws,
            &id,
            expected_revision,
            &request.operation_id,
        )?)
        .map_err(err)?,
        StudioAction::CreateFolder { path } => {
            super::file_browser::create_folder(store, ws, &path)?
        }
        StudioAction::MoveEntry { from, to } => {
            super::file_browser::move_entry(store, ws, &from, &to)?
        }
        StudioAction::TrashEntry { path } => super::file_browser::trash_entry(store, ws, &path)?,
        StudioAction::ImportFile { directory, source } => {
            super::file_browser::import_file(store, ws, &directory, &source)?
        }
        StudioAction::CreateFile {
            checkpoint_id,
            path,
            base64,
        } => {
            use base64::Engine as _;
            if base64.len() > (MAX_FILE as usize).div_ceil(3) * 4 {
                return Err(WorkbenchError::invalid("New files are limited to 32 MiB"));
            }
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(base64)
                .map_err(err)?;
            super::assistant_files::create_file(
                store,
                ws,
                checkpoint_id.as_deref(),
                &path,
                &bytes,
                author,
            )?
        }
        StudioAction::SaveText {
            checkpoint_id,
            path,
            expected_hash,
            content,
        } => save_text(
            store,
            ws,
            checkpoint_id.as_deref(),
            &path,
            &expected_hash,
            &content,
            author,
        )?,
        StudioAction::SaveBuild {
            id,
            expected_revision,
            config,
        } => serde_json::to_value(save_build(
            store,
            ws,
            id.as_deref(),
            expected_revision,
            config,
        )?)
        .map_err(err)?,
        StudioAction::InspectBuild { execution_id } => inspect_build(store, ws, &execution_id)?,
        StudioAction::InspectPages {
            execution_id,
            pages,
            note,
        } => inspect_pages(store, ws, &execution_id, pages, &note)?,
        StudioAction::ImportFindings { package, selected } => {
            import_findings(store, ws, package, &selected)?
        }
        StudioAction::ImportReport {
            revision_id,
            comments,
        } => import_report(store, ws, &revision_id, comments)?,
        StudioAction::SaveResponse {
            id,
            expected_revision,
            response,
        } => serde_json::to_value(save_response(store, ws, &id, expected_revision, response)?)
            .map_err(err)?,
        StudioAction::SaveExperiment {
            id,
            expected_revision,
            experiment,
        } => serde_json::to_value(save_experiment(
            store,
            ws,
            id.as_deref(),
            expected_revision,
            experiment,
        )?)
        .map_err(err)?,
        StudioAction::SaveSpecification {
            id,
            expected_revision,
            specification,
        } => serde_json::to_value(save_specification(
            store,
            ws,
            id.as_deref(),
            expected_revision,
            specification,
        )?)
        .map_err(err)?,
        StudioAction::ImportResults {
            execution_id,
            artifact_id,
        } => import_results(store, ws, &execution_id, &artifact_id)?,
        StudioAction::BindNumber {
            id,
            expected_revision,
            binding,
        } => serde_json::to_value(bind_number(
            store,
            ws,
            id.as_deref(),
            expected_revision,
            binding,
        )?)
        .map_err(err)?,
        StudioAction::GenerateValues {
            checkpoint_id,
            path,
            values,
        } => generate_values(store, ws, &checkpoint_id, &path, values)?,
        StudioAction::ImportBibliography {
            revision_id,
            selected,
        } => import_bibliography(store, ws, &revision_id, &selected)?,
        StudioAction::SaveLiterature {
            id,
            expected_revision,
            note,
        } => serde_json::to_value(save_literature(
            store,
            ws,
            id.as_deref(),
            expected_revision,
            note,
        )?)
        .map_err(err)?,
        StudioAction::SaveTheory {
            id,
            expected_revision,
            note,
        } => serde_json::to_value(save_theory(
            store,
            ws,
            id.as_deref(),
            expected_revision,
            note,
        )?)
        .map_err(err)?,
        StudioAction::SaveCheck {
            id,
            expected_revision,
            check,
        } => serde_json::to_value(save_check(
            store,
            ws,
            id.as_deref(),
            expected_revision,
            check,
        )?)
        .map_err(err)?,
        StudioAction::SaveDirection {
            id,
            expected_revision,
            direction,
        } => serde_json::to_value(save_direction(
            store,
            ws,
            id.as_deref(),
            expected_revision,
            direction,
        )?)
        .map_err(err)?,
        StudioAction::ConvertDirection {
            id,
            expected_revision,
        } => convert_direction(store, ws, &id, expected_revision)?,
        StudioAction::PromoteTheory {
            checkpoint_id,
            path,
            theory_id,
            after_line,
        } => promote_theory(store, ws, &checkpoint_id, &path, &theory_id, after_line)?,
    };
    receipt.complete(store, &value)?;
    Ok(value)
}

pub fn studio_records(store: &Store, ws: &str, kind: &str) -> WorkbenchResult<Vec<ProjectRecord>> {
    if !matches!(
        kind,
        "build"
            | "connection"
            | "check_policy"
            | "check_state"
            | "response"
            | "experiment"
            | "specification"
            | "series"
            | "binding"
            | "bibliography"
            | "literature"
            | "theory"
            | "check"
            | "direction"
    ) {
        return Err(WorkbenchError::invalid("Unknown research surface"));
    }
    if kind == "build" {
        return build_records(store, ws);
    }
    records(store, ws, kind)
}
/// Newest receipts the build list carries next to the saved configurations.
const BUILD_RECEIPT_LIMIT: i64 = 500;
/// Every saved build configuration plus the newest receipts, newest first. One
/// receipt is written per finished build, so a page of the newest "build"
/// records would eventually push the configurations out.
fn build_records(store: &Store, ws: &str) -> WorkbenchResult<Vec<ProjectRecord>> {
    let mut result = records_with_values(store, ws, "build", "$.recordType", &["configuration"])?;
    let conn = store.connection()?;
    let mut statement = conn.prepare("SELECT id,workspace_id,kind,revision,body_json,updated_at FROM project_records WHERE workspace_id=?1 AND kind='build' AND json_extract(body_json,'$.recordType') IS NOT 'configuration' ORDER BY updated_at DESC,id LIMIT ?2").map_err(err)?;
    let receipts = statement
        .query_map(params![ws, BUILD_RECEIPT_LIMIT], read_record)
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;
    result.extend(receipts);
    result.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then_with(|| a.id.cmp(&b.id))
    });
    Ok(result)
}
pub fn studio_history(store: &Store, ws: &str, object_id: &str) -> WorkbenchResult<Vec<Value>> {
    scope(store, ws)?;
    valid_id(object_id)?;
    let conn = store.connection()?;
    let mut stmt=conn.prepare("SELECT revision,body_json,updated_at FROM project_record_history WHERE object_id=?1 AND workspace_id=?2 ORDER BY revision DESC LIMIT 100").map_err(err)?;
    let rows = stmt
        .query_map(params![object_id, ws], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;
    rows.into_iter().map(|(revision,body,at)|Ok(json!({"revision":revision,"body":serde_json::from_str::<Value>(&body).map_err(err)?,"updatedAt":at}))).collect()
}
/// A run in this project, without its output: logs can reach megabytes, and
/// most callers check only its outcome and manifests.
fn execution(store: &Store, ws: &str, id: &str) -> WorkbenchResult<research::ResearchExecution> {
    let e = research::get_execution_summary(store, id)?;
    if e.workspace_id != ws {
        return Err(WorkbenchError::invalid(
            "Execution belongs to another project",
        ));
    }
    Ok(e)
}
/// A run in this project with its stdout and stderr.
fn execution_with_logs(
    store: &Store,
    ws: &str,
    id: &str,
) -> WorkbenchResult<research::ResearchExecution> {
    let e = research::get_execution(store, id)?;
    if e.workspace_id != ws {
        return Err(WorkbenchError::invalid(
            "Execution belongs to another project",
        ));
    }
    Ok(e)
}
pub(crate) fn execution_preview(
    store: &Store,
    ws: &str,
    id: &str,
    artifact_id: &str,
) -> WorkbenchResult<String> {
    use base64::Engine as _;
    scope(store, ws)?;
    let run = execution(store, ws, id)?;
    let (bytes, _) = artifact_bytes(store, ws, &run, artifact_id)?;
    Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
}

fn artifact_bytes(
    store: &Store,
    ws: &str,
    e: &research::ResearchExecution,
    artifact_id: &str,
) -> WorkbenchResult<(Vec<u8>, Value)> {
    let artifact = e.output_manifest["artifacts"]
        .as_array()
        .and_then(|a| {
            a.iter()
                .find(|a| a["artifactId"].as_str() == Some(artifact_id))
        })
        .ok_or_else(|| {
            WorkbenchError::invalid("Artifact is not an adopted output of this execution")
        })?
        .clone();
    let (path, digest): (String, String) = store
        .connection()?
        .query_row(
            "SELECT storage_reference,content_hash FROM artifacts WHERE id=?1 AND workspace_id=?2",
            params![artifact_id, ws],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(err)?;
    crate::workbench::store::require_available("This saved file", &path)?;
    let path = fs::canonicalize(path).map_err(err)?;
    if !path.starts_with(fs::canonicalize(store.root_path().join("blobs")).map_err(err)?) {
        return Err(WorkbenchError::invalid("Artifact escaped private storage"));
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(err)?
        .take(MAX_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(err)?;
    if bytes.len() as u64 > MAX_FILE || hash(&bytes) != digest || artifact["contentHash"] != digest
    {
        return Err(WorkbenchError::invalid(
            "Artifact identity failed validation",
        ));
    }
    Ok((bytes, artifact))
}
fn new_or_id(object_id: Option<&str>) -> WorkbenchResult<String> {
    match object_id {
        Some(s) => {
            valid_id(s)?;
            Ok(s.into())
        }
        None => id("research"),
    }
}
fn exact_text(store: &Store, ws: &str, revision: &str) -> WorkbenchResult<String> {
    documents::require_text(store, ws, revision)?;
    let view = read_document(store, ws, revision, 0, None)?;
    if view.total_bytes > 2 * 1024 * 1024 {
        return Err(WorkbenchError::invalid(
            "This operation supports documents through 2 MiB",
        ));
    }
    let mut text = view.text;
    let mut offset = view.end;
    while offset < view.total_bytes {
        let part = read_document(store, ws, revision, offset, None)?;
        if part.end <= offset {
            break;
        }
        offset = part.end;
        text.push_str(&part.text);
    }
    // A scanned PDF extracts successfully, as nothing but page breaks.
    if text.trim().is_empty() {
        return Err(WorkbenchError::invalid(
            "This document has no readable text. A scanned PDF needs a version with a text layer.",
        ));
    }
    Ok(text)
}

pub fn stage_publication(
    store: &Store,
    ws: &str,
    checkpoint: &str,
    path: &str,
    expected: Option<&str>,
    bytes: &[u8],
) -> WorkbenchResult<Value> {
    stage_publication_files(
        store,
        ws,
        checkpoint,
        vec![(path.into(), expected.map(str::to_owned), bytes.to_vec())],
    )
}
pub fn stage_publication_files(
    store: &Store,
    ws: &str,
    checkpoint: &str,
    files_to_write: Vec<(String, Option<String>, Vec<u8>)>,
) -> WorkbenchResult<Value> {
    scope(store, ws)?;
    let _guard = lock_waiting(store, ws)?;
    if files_to_write.len() > 100
        || files_to_write.iter().map(|f| f.2.len()).sum::<usize>() > 64 * 1024 * 1024
    {
        return Err(WorkbenchError::invalid(
            "Staged publication exceeds its file or byte limit",
        ));
    }
    let task_root = session_task_root(store, ws, checkpoint)?;
    // Capture below refuses a copy with a job in it, so refuse before writing.
    research::jobs::ensure_copy_free(ws, &task_root)?;
    tasks::recover_saves(store, ws, checkpoint)?;
    let root = files::SafeRoot::open(&task_root)?;
    for (path, expected, bytes) in &files_to_write {
        files::relative(path)?;
        if bytes.len() > 8 * 1024 * 1024 {
            return Err(WorkbenchError::invalid(
                "Publication artifact exceeds 8 MiB",
            ));
        }
        let current = root.optional_read(path)?;
        if current.as_deref() != Some(bytes.as_slice()) && current.as_deref().map(hash) != *expected
        {
            return Err(WorkbenchError::conflict(format!(
                "Destination {path} changed; refresh the task copy before staging"
            )));
        }
        if root.marked_as_program(path)? {
            return Err(WorkbenchError::invalid(
                "Publication files cannot overwrite an executable file",
            ));
        }
    }
    let mut staged = Vec::new();
    for (path, expected, bytes) in files_to_write {
        if root.optional_read(&path)?.as_deref() != Some(bytes.as_slice()) {
            // Not a program by the check above, though a volume with invented
            // permissions shows the bit on every file, which the file keeps.
            tasks::save_to_copy(
                store,
                ws,
                checkpoint,
                &root,
                &path,
                expected.as_deref(),
                &bytes,
            )?;
        }
        staged.push(json!({"path":path,"hash":hash(&bytes)}));
    }
    let checkpoint = tasks::capture_changes(store, ws, checkpoint)?;
    Ok(
        json!({"checkpointId":checkpoint.id,"checkpointRevision":checkpoint.revision,"files":staged,"accepted":false,"checksValid":false}),
    )
}
