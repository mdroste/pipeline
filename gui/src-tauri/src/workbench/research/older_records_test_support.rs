//! Claims, evidence and sources as earlier versions saved them. The app no
//! longer creates these; the tests use them to check that older projects still
//! open, sync, archive and travel between computers.
use super::ledger::{claim_from_row, evidence_from_row};
use super::sources::{source_from_row, SOURCE_SELECT};
use super::{
    append_change, copy_immutable, extension_kind, extract_import_text, hash_file, json_object,
    list_notes_with_selection_on, new_id, now, open_connection, provider_identifier,
    research_ledger_on, validate_id, validate_text, ClaimRecord, EvidenceRecord, ResearchLedger,
    ResearchNote, SourceRecord, Store, WorkbenchError, WorkbenchResult,
};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde_json::{json, Value};
use std::fs;

pub struct ProposeClaimRequest {
    pub workspace_id: String,
    pub paper_id: Option<String>,
    pub claim: String,
    pub kind: String,
    pub origin: String,
    pub operation_id: String,
}

pub struct SetClaimStateRequest {
    pub claim_id: String,
    pub state: String,
    pub operation_id: String,
}

pub struct ProposeEvidenceRequest {
    pub workspace_id: String,
    pub claim_version_id: String,
    pub target_type: String,
    pub target_id: String,
    pub locator: Option<Value>,
    pub relation: String,
    pub assessor: String,
    pub operation_id: String,
}

pub struct ConfirmEvidenceRequest {
    pub evidence_id: String,
    pub operation_id: String,
}

pub fn propose_claim(
    store: &Store,
    request: ProposeClaimRequest,
    model_origin: bool,
) -> WorkbenchResult<ClaimRecord> {
    validate_id("workspace id", &request.workspace_id)?;
    let claim_text = validate_text("Claim", &request.claim, 128 * 1024)?;
    let kind = validate_text("Claim kind", &request.kind, 100)?;
    let origin = validate_text("Claim origin", &request.origin, 500)?;
    let claim_id = new_id("claim")?;
    let version_id = new_id("claimv")?;
    let timestamp = now();
    let mut connection = open_connection(store)?;
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| WorkbenchError::storage("Failed to start claim proposal", error))?;
    transaction.execute("INSERT INTO claims (id, workspace_id, paper_id, current_version_id, workflow_state, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, 'proposed', ?5, ?5)", params![claim_id, request.workspace_id, request.paper_id, version_id, timestamp]).map_err(|error| WorkbenchError::storage("Failed to create claim", error))?;
    transaction.execute("INSERT INTO claim_versions (id, claim_id, version, claim_text, kind, origin, created_at) VALUES (?1, ?2, 1, ?3, ?4, ?5, ?6)", params![version_id, claim_id, claim_text, kind, origin, timestamp]).map_err(|error| WorkbenchError::storage("Failed to create claim version", error))?;
    append_change(
        &transaction,
        &request.operation_id,
        "claim",
        &claim_id,
        (Some(&request.workspace_id), None),
        "proposed",
        &json!({"versionId":version_id,"modelOrigin":model_origin}),
    )?;
    transaction
        .commit()
        .map_err(|error| WorkbenchError::storage("Failed to commit claim proposal", error))?;
    get_claim(store, &request.workspace_id, &claim_id)
}

fn get_claim(store: &Store, workspace_id: &str, claim_id: &str) -> WorkbenchResult<ClaimRecord> {
    open_connection(store)?.query_row("SELECT c.id, c.workspace_id, c.paper_id, c.workflow_state, v.id, v.version, v.claim_text, v.kind, v.origin, v.paper_locator_json, v.dependency_hash, c.created_at, c.updated_at FROM claims c JOIN claim_versions v ON v.id = c.current_version_id WHERE c.id = ?1 AND c.workspace_id = ?2", params![claim_id, workspace_id], claim_from_row).optional().map_err(|error| WorkbenchError::storage("Failed to read claim", error))?.ok_or_else(|| WorkbenchError::invalid("Claim was not found in this workspace"))
}

pub fn set_claim_state(
    store: &Store,
    request: SetClaimStateRequest,
) -> WorkbenchResult<ClaimRecord> {
    validate_id("claim id", &request.claim_id)?;
    if !matches!(
        request.state.as_str(),
        "proposed" | "under_review" | "accepted" | "retired"
    ) {
        return Err(WorkbenchError::invalid("Unknown claim workflow state"));
    }
    let mut connection = open_connection(store)?;
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| WorkbenchError::storage("Failed to start claim state update", error))?;
    let workspace_id: String = transaction
        .query_row(
            "SELECT workspace_id FROM claims WHERE id = ?1",
            [&request.claim_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| WorkbenchError::storage("Failed to inspect claim", error))?
        .ok_or_else(|| WorkbenchError::invalid("Claim was not found"))?;
    transaction
        .execute(
            "UPDATE claims SET workflow_state = ?2, updated_at = ?3 WHERE id = ?1",
            params![request.claim_id, request.state, now()],
        )
        .map_err(|error| WorkbenchError::storage("Failed to update claim state", error))?;
    append_change(
        &transaction,
        &request.operation_id,
        "claim",
        &request.claim_id,
        (Some(&workspace_id), None),
        "state_changed",
        &json!({"state":request.state,"actor":"user"}),
    )?;
    transaction
        .commit()
        .map_err(|error| WorkbenchError::storage("Failed to commit claim state", error))?;
    get_claim(store, &workspace_id, &request.claim_id)
}

fn target_hash(
    connection: &Connection,
    workspace_id: &str,
    target_type: &str,
    target_id: &str,
) -> WorkbenchResult<Option<String>> {
    let query = match target_type {
        "paper_revision" => "SELECT pr.content_hash FROM paper_revisions pr JOIN papers p ON p.id = pr.paper_id WHERE pr.id = ?1 AND p.workspace_id = ?2",
        "source_version" => "SELECT sv.content_hash FROM source_versions sv JOIN sources s ON s.id = sv.source_id WHERE sv.id = ?1 AND s.workspace_id = ?2",
        "execution" => "SELECT dependency_hash FROM research_executions WHERE id = ?1 AND workspace_id = ?2",
        "artifact" => "SELECT content_hash FROM artifacts WHERE id = ?1 AND workspace_id = ?2",
        "derivation" => return Ok(None),
        _ => return Err(WorkbenchError::invalid("Unknown evidence target type")),
    };
    let found = connection
        .query_row(query, params![target_id, workspace_id], |row| {
            row.get::<_, Option<String>>(0)
        })
        .optional()
        .map_err(|error| WorkbenchError::storage("Failed to validate evidence target", error))?;
    found.ok_or_else(|| WorkbenchError::invalid("Evidence target was not found in this workspace"))
}

pub fn propose_evidence(
    store: &Store,
    request: ProposeEvidenceRequest,
    model_origin: bool,
) -> WorkbenchResult<EvidenceRecord> {
    validate_id("workspace id", &request.workspace_id)?;
    validate_id("claim version id", &request.claim_version_id)?;
    provider_identifier("evidence target id", &request.target_id)?;
    if !matches!(
        request.relation.as_str(),
        "supports" | "contradicts" | "qualifies"
    ) {
        return Err(WorkbenchError::invalid("Unknown evidence relation"));
    }
    let assessor = validate_text("Evidence assessor", &request.assessor, 500)?;
    let locator = request
        .locator
        .map(|value| json_object("Evidence locator", value, 64 * 1024))
        .transpose()?
        .map(|(_, encoded)| encoded);
    let mut connection = open_connection(store)?;
    // The target is read in the same transaction as the insert, so a paper
    // revision selected in between cannot leave the link's freshness wrong.
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| WorkbenchError::storage("Failed to start evidence proposal", error))?;
    let dependency_hash = target_hash(
        &transaction,
        &request.workspace_id,
        &request.target_type,
        &request.target_id,
    )?;
    let superseded = request.target_type == "paper_revision"
        && transaction
            .query_row(
                "SELECT p.current_revision_id IS NOT NULL AND p.current_revision_id <> pr.id FROM paper_revisions pr JOIN papers p ON p.id = pr.paper_id WHERE pr.id = ?1 AND p.workspace_id = ?2",
                params![request.target_id, request.workspace_id],
                |row| row.get::<_, bool>(0),
            )
            .map_err(|error| WorkbenchError::storage("Failed to read the selected paper revision", error))?;
    let claim_exists: bool = transaction.query_row("SELECT EXISTS(SELECT 1 FROM claim_versions v JOIN claims c ON c.id = v.claim_id WHERE v.id = ?1 AND c.workspace_id = ?2)", params![request.claim_version_id, request.workspace_id], |row| row.get(0)).map_err(|error| WorkbenchError::storage("Failed to validate evidence claim", error))?;
    if !claim_exists {
        return Err(WorkbenchError::invalid(
            "Claim version was not found in this workspace",
        ));
    }
    let id = new_id("evidence")?;
    let timestamp = now();
    let assessment = if model_origin {
        "model_assessed"
    } else {
        "not_checked"
    };
    // Links to a revision other than the selected one were marked stale when
    // that one was selected, so a new link to it starts stale too.
    let (freshness, stale_reason) = match (&dependency_hash, superseded) {
        (None, _) => ("unknown", None),
        (Some(_), true) => ("stale", Some("Another paper revision was selected")),
        (Some(_), false) => ("current", None),
    };
    transaction.execute("INSERT INTO evidence_links (id, workspace_id, claim_version_id, target_type, target_id, locator_json, relation, assessment, assessor, dependency_hash, freshness, stale_reason, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?13)", params![id, request.workspace_id, request.claim_version_id, request.target_type, request.target_id, locator, request.relation, assessment, assessor, dependency_hash, freshness, stale_reason, timestamp]).map_err(|error| WorkbenchError::storage("Failed to create evidence proposal", error))?;
    append_change(
        &transaction,
        &request.operation_id,
        "evidence_link",
        &id,
        (Some(&request.workspace_id), None),
        "proposed",
        &json!({"assessment":assessment,"modelOrigin":model_origin}),
    )?;
    transaction
        .commit()
        .map_err(|error| WorkbenchError::storage("Failed to commit evidence proposal", error))?;
    get_evidence(store, &request.workspace_id, &id)
}

pub fn get_evidence(
    store: &Store,
    workspace_id: &str,
    evidence_id: &str,
) -> WorkbenchResult<EvidenceRecord> {
    open_connection(store)?.query_row("SELECT id, workspace_id, claim_version_id, target_type, target_id, locator_json, relation, assessment, assessor, dependency_hash, freshness, stale_reason, created_at, updated_at FROM evidence_links WHERE id = ?1 AND workspace_id = ?2", params![evidence_id, workspace_id], evidence_from_row).optional().map_err(|error| WorkbenchError::storage("Failed to read evidence", error))?.ok_or_else(|| WorkbenchError::invalid("Evidence link was not found in this workspace"))
}

pub fn confirm_evidence(
    store: &Store,
    request: ConfirmEvidenceRequest,
) -> WorkbenchResult<EvidenceRecord> {
    validate_id("evidence id", &request.evidence_id)?;
    let mut connection = open_connection(store)?;
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| WorkbenchError::storage("Failed to start evidence confirmation", error))?;
    let workspace_id: String = transaction
        .query_row(
            "SELECT workspace_id FROM evidence_links WHERE id = ?1",
            [&request.evidence_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| WorkbenchError::storage("Failed to inspect evidence", error))?
        .ok_or_else(|| WorkbenchError::invalid("Evidence link was not found"))?;
    transaction.execute("UPDATE evidence_links SET assessment = 'human_confirmed', assessor = 'user', updated_at = ?2 WHERE id = ?1", params![request.evidence_id, now()]).map_err(|error| WorkbenchError::storage("Failed to confirm evidence", error))?;
    append_change(
        &transaction,
        &request.operation_id,
        "evidence_link",
        &request.evidence_id,
        (Some(&workspace_id), None),
        "human_confirmed",
        &json!({"actor":"user"}),
    )?;
    transaction.commit().map_err(|error| {
        WorkbenchError::storage("Failed to commit evidence confirmation", error)
    })?;
    get_evidence(store, &workspace_id, &request.evidence_id)
}

pub fn research_ledger(store: &Store, workspace_id: &str) -> WorkbenchResult<ResearchLedger> {
    validate_id("workspace id", workspace_id)?;
    research_ledger_on(&*open_connection(store)?, workspace_id)
}

pub struct ImportSourceRequest {
    pub workspace_id: String,
    pub title: String,
    pub citation_key: Option<String>,
    pub identifiers: Value,
    pub version_label: Option<String>,
    pub path: Option<String>,
    pub locator: Option<String>,
    pub access_state: String,
    pub acquired_via: String,
    pub operation_id: String,
}

pub fn import_source(store: &Store, request: ImportSourceRequest) -> WorkbenchResult<SourceRecord> {
    validate_id("workspace id", &request.workspace_id)?;
    let title = validate_text("Source title", &request.title, 1_000)?;
    if !matches!(
        request.access_state.as_str(),
        "metadata" | "abstract" | "partial" | "full" | "unavailable"
    ) {
        return Err(WorkbenchError::invalid("Unknown source access state"));
    }
    if !matches!(
        request.acquired_via.as_str(),
        "local_pdf" | "local_bibtex" | "local_file" | "web" | "manual"
    ) {
        return Err(WorkbenchError::invalid(
            "Unknown source acquisition provenance",
        ));
    }
    let (_, identifiers_json) = json_object("Source identifiers", request.identifiers, 32 * 1024)?;
    let citation_key = request
        .citation_key
        .as_deref()
        .map(|value| validate_text("Citation key", value, 300))
        .transpose()?;
    let locator = request
        .locator
        .as_deref()
        .map(|value| validate_text("Source locator", value, 4_096))
        .transpose()?;
    let mut access_state = request.access_state.clone();
    if request.path.is_none() && access_state != "unavailable" {
        access_state = "metadata".into();
    }
    let mut content_hash = None;
    let mut text_reference = None;
    let mut effective_locator = locator;
    if let Some(path) = request.path.as_deref() {
        let source = fs::canonicalize(path)
            .map_err(|error| WorkbenchError::storage("Failed to resolve source input", error))?;
        let kind = extension_kind(&source)?;
        let (hash, size) = hash_file(&source)?;
        let suffix = source
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or("bin");
        let captured = store
            .root_path()
            .join("blobs")
            .join(format!("{hash}.{suffix}"));
        copy_immutable(&source, &captured, &hash)?;
        open_connection(store)?.execute("INSERT OR IGNORE INTO artifacts(id,workspace_id,content_hash,media_kind,size_bytes,origin,storage_reference,created_at) VALUES(?1,?2,?3,?4,?5,'source_acquisition',?6,?7)",params![new_id("sourceartifact")?,request.workspace_id,hash,suffix,size as i64,captured.to_string_lossy(),now()]).map_err(|e|WorkbenchError::storage("Retain captured source bytes",e))?;
        let (text, _) = extract_import_text(&captured, kind)?;
        if text.is_none() {
            access_state = "unavailable".into();
        }
        if let Some(text) = text {
            let text_hash = crate::sha256::hex(text.as_bytes());
            let path = store
                .root_path()
                .join("blobs")
                .join(format!("{text_hash}.txt"));
            crate::workbench::desk::write_blob_atomic(&path, text.as_bytes(), &text_hash)
                .map_err(|error| WorkbenchError::storage("Failed to store source text", error))?;
            text_reference = Some(path.to_string_lossy().into_owned());
        }
        content_hash = Some(hash);
        effective_locator = Some(source.to_string_lossy().into_owned());
    }
    let source_id = new_id("source")?;
    let version_id = new_id("sourcever")?;
    let timestamp = now();
    let mut connection = open_connection(store)?;
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| WorkbenchError::storage("Failed to start source import", error))?;
    transaction.execute("INSERT INTO sources (id, workspace_id, title, citation_key, identifiers_json, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)", params![source_id, request.workspace_id, title, citation_key, identifiers_json, timestamp]).map_err(|error| WorkbenchError::storage("Failed to create source", error))?;
    transaction.execute("INSERT INTO source_versions (id, source_id, version_label, locator, access_state, acquired_via, accessed_at, content_hash, text_reference, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?7)", params![version_id, source_id, request.version_label, effective_locator, access_state, request.acquired_via, timestamp, content_hash, text_reference]).map_err(|error| WorkbenchError::storage("Failed to create source version", error))?;
    append_change(
        &transaction,
        &request.operation_id,
        "source",
        &source_id,
        (Some(&request.workspace_id), None),
        "created",
        &json!({"versionId":version_id,"accessState":access_state,"acquiredVia":request.acquired_via}),
    )?;
    transaction
        .commit()
        .map_err(|error| WorkbenchError::storage("Failed to commit source import", error))?;
    open_connection(store)?
        .query_row(
            &format!("{SOURCE_SELECT} WHERE s.id=?1"),
            [&source_id],
            source_from_row,
        )
        .map_err(|error| WorkbenchError::storage("Failed to read imported source", error))
}

pub fn list_notes(
    store: &Store,
    workspace_id: &str,
    include_rejected: bool,
) -> WorkbenchResult<Vec<ResearchNote>> {
    list_notes_with_selection_on(
        &*open_connection(store)?,
        workspace_id,
        include_rejected,
        &[],
    )
}
