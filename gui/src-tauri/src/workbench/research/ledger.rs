//! Ledger owned by the Workspace research service.

use super::{open_connection, validate_id, Store, WorkbenchError, WorkbenchResult};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const IMPORTED_MARK: &str = "imported:";
const MAX_LEDGER_FLAGS: usize = 10_000;

/// The origin or assessor of a record whose status stayed with its sender. A
/// value an earlier import marked keeps one mark, the latest sender's, so a
/// record passed back and forth between coauthors never stacks them.
pub(crate) fn imported_mark(status: &str, original: &str) -> String {
    let mut original = original;
    while let Some((_, inner)) = split_imported_mark(original) {
        original = inner;
    }
    format!("{IMPORTED_MARK}{status}:{original}")
}

/// The sender's status and the original value, from an imported mark.
pub(crate) fn split_imported_mark(marked: &str) -> Option<(&str, &str)> {
    marked.strip_prefix(IMPORTED_MARK)?.split_once(':')
}

pub(super) fn imported_status(marked: &str) -> Option<String> {
    split_imported_mark(marked).map(|(status, _)| status.to_string())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ClaimRecord {
    pub id: String,
    pub workspace_id: String,
    pub paper_id: Option<String>,
    pub workflow_state: String,
    pub version_id: String,
    pub version: i64,
    pub claim: String,
    pub kind: String,
    pub origin: String,
    pub paper_locator: Option<Value>,
    pub dependency_hash: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    /// What a package's sender recorded; not a decision made in this store.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported_status: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EvidenceRecord {
    pub id: String,
    pub workspace_id: String,
    pub claim_version_id: String,
    pub target_type: String,
    pub target_id: String,
    pub locator: Option<Value>,
    pub relation: String,
    pub assessment: String,
    pub assessor: String,
    pub dependency_hash: Option<String>,
    pub freshness: String,
    pub stale_reason: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    /// What a package's sender recorded; not a decision made in this store.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported_status: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResearchLedger {
    pub claims: Vec<ClaimRecord>,
    pub evidence: Vec<EvidenceRecord>,
    pub unsupported_accepted_claims: Vec<String>,
    pub stale_claims: Vec<String>,
}

pub(super) fn claim_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ClaimRecord> {
    let locator: Option<String> = row.get(9)?;
    let origin: String = row.get(8)?;
    Ok(ClaimRecord {
        imported_status: imported_status(&origin),
        id: row.get(0)?,
        workspace_id: row.get(1)?,
        paper_id: row.get(2)?,
        workflow_state: row.get(3)?,
        version_id: row.get(4)?,
        version: row.get(5)?,
        claim: row.get(6)?,
        kind: row.get(7)?,
        origin,
        paper_locator: locator.and_then(|value| serde_json::from_str(&value).ok()),
        dependency_hash: row.get(10)?,
        created_at: row.get(11)?,
        updated_at: row.get(12)?,
    })
}

pub(super) fn evidence_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<EvidenceRecord> {
    let locator: Option<String> = row.get(5)?;
    let assessor: String = row.get(8)?;
    Ok(EvidenceRecord {
        imported_status: imported_status(&assessor),
        id: row.get(0)?,
        workspace_id: row.get(1)?,
        claim_version_id: row.get(2)?,
        target_type: row.get(3)?,
        target_id: row.get(4)?,
        locator: locator.and_then(|value| serde_json::from_str(&value).ok()),
        relation: row.get(6)?,
        assessment: row.get(7)?,
        assessor,
        dependency_hash: row.get(9)?,
        freshness: row.get(10)?,
        stale_reason: row.get(11)?,
        created_at: row.get(12)?,
        updated_at: row.get(13)?,
    })
}

/// One claim by id, including retired ones (exchange export and planning).
pub(crate) fn claim(
    store: &Store,
    workspace_id: &str,
    id: &str,
) -> WorkbenchResult<Option<ClaimRecord>> {
    validate_id("workspace id", workspace_id)?;
    open_connection(store)?
        .query_row(
            "SELECT c.id, c.workspace_id, c.paper_id, c.workflow_state, v.id, v.version, v.claim_text, v.kind, v.origin, v.paper_locator_json, v.dependency_hash, c.created_at, c.updated_at FROM claims c JOIN claim_versions v ON v.id = c.current_version_id WHERE c.id = ?1 AND c.workspace_id = ?2",
            params![id, workspace_id],
            claim_from_row,
        )
        .optional()
        .map_err(|error| WorkbenchError::storage("Failed to read claim", error))
}

/// One evidence link by id, regardless of list limits (exchange export).
pub(crate) fn evidence(
    store: &Store,
    workspace_id: &str,
    id: &str,
) -> WorkbenchResult<Option<EvidenceRecord>> {
    validate_id("workspace id", workspace_id)?;
    open_connection(store)?
        .query_row(
            "SELECT id, workspace_id, claim_version_id, target_type, target_id, locator_json, relation, assessment, assessor, dependency_hash, freshness, stale_reason, created_at, updated_at FROM evidence_links WHERE id = ?1 AND workspace_id = ?2",
            params![id, workspace_id],
            evidence_from_row,
        )
        .optional()
        .map_err(|error| WorkbenchError::storage("Failed to read evidence link", error))
}

/// Ids of this project's claims that meet `condition`, newest first. The condition
/// is one of the fixed strings in `research_ledger`, never caller text.
fn claim_ids(
    connection: &Connection,
    workspace_id: &str,
    condition: &str,
) -> WorkbenchResult<Vec<String>> {
    let mut statement = connection
        .prepare(&format!(
            "SELECT c.id FROM claims c WHERE c.workspace_id = ?1 AND c.current_version_id IS NOT NULL AND {condition} ORDER BY c.updated_at DESC LIMIT {MAX_LEDGER_FLAGS}"
        ))
        .map_err(|error| WorkbenchError::storage("Failed to prepare claim checks", error))?;
    let ids = statement
        .query_map([workspace_id], |row| row.get(0))
        .map_err(|error| WorkbenchError::storage("Failed to check claims", error))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| WorkbenchError::storage("Failed to decode claim checks", error))?;
    Ok(ids)
}

pub(crate) fn research_ledger_on(
    connection: &Connection,
    workspace_id: &str,
) -> WorkbenchResult<ResearchLedger> {
    let mut claims_statement = connection.prepare("SELECT c.id, c.workspace_id, c.paper_id, c.workflow_state, v.id, v.version, v.claim_text, v.kind, v.origin, v.paper_locator_json, v.dependency_hash, c.created_at, c.updated_at FROM claims c JOIN claim_versions v ON v.id = c.current_version_id WHERE c.workspace_id = ?1 AND c.workflow_state <> 'retired' ORDER BY c.updated_at DESC LIMIT 500").map_err(|error| WorkbenchError::storage("Failed to prepare claim ledger", error))?;
    let claims = claims_statement
        .query_map([workspace_id], claim_from_row)
        .map_err(|error| WorkbenchError::storage("Failed to list claims", error))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| WorkbenchError::storage("Failed to decode claims", error))?;
    let mut evidence_statement = connection.prepare("SELECT id, workspace_id, claim_version_id, target_type, target_id, locator_json, relation, assessment, assessor, dependency_hash, freshness, stale_reason, created_at, updated_at FROM evidence_links WHERE workspace_id = ?1 ORDER BY updated_at DESC LIMIT 1000").map_err(|error| WorkbenchError::storage("Failed to prepare evidence ledger", error))?;
    let evidence = evidence_statement
        .query_map([workspace_id], evidence_from_row)
        .map_err(|error| WorkbenchError::storage("Failed to list evidence", error))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| WorkbenchError::storage("Failed to decode evidence", error))?;
    // Over every claim and link: the lists above stop at their limits, and a
    // claim's only support can be older than the newest links.
    let unsupported_accepted_claims = claim_ids(connection, workspace_id, "c.workflow_state = 'accepted' AND NOT EXISTS (SELECT 1 FROM evidence_links e WHERE e.workspace_id = c.workspace_id AND e.claim_version_id = c.current_version_id AND e.relation = 'supports' AND e.freshness = 'current' AND e.assessment IN ('human_confirmed', 'check_passed'))")?;
    let stale_claims = claim_ids(connection, workspace_id, "c.workflow_state <> 'retired' AND EXISTS (SELECT 1 FROM evidence_links e WHERE e.workspace_id = c.workspace_id AND e.claim_version_id = c.current_version_id AND e.freshness = 'stale')")?;
    Ok(ResearchLedger {
        claims,
        evidence,
        unsupported_accepted_claims,
        stale_claims,
    })
}
