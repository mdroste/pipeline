//! Datasets and access settings as earlier versions saved them. The app no
//! longer writes these; the tests use them to check that older projects still
//! show, search and protect their data.
use super::{csv, dta, xlsx, DataAcquisition, DataPolicy, DatasetVersion, VariableDefinition};
use crate::workbench::desk::{self, err, DeskRecord};
use crate::workbench::store::{Store, WorkbenchResult};
use rusqlite::params;

pub(crate) fn save_policy(
    store: &Store,
    ws: &str,
    value: DataPolicy,
) -> WorkbenchResult<DataPolicy> {
    let body = serde_json::to_string(&value).map_err(err)?;
    store.connection()?.execute("INSERT INTO data_policies VALUES(?1,1,?2) ON CONFLICT(workspace_id) DO UPDATE SET revision=revision+1,body_json=?2", params![ws, body]).map_err(err)?;
    Ok(value)
}

fn csv_columns(bytes: &[u8], ext: &str) -> WorkbenchResult<(usize, Vec<VariableDefinition>)> {
    let separator = if ext == "tsv" { b'\t' } else { b',' };
    let rows = csv::parse(std::str::from_utf8(bytes).map_err(err)?, separator)?;
    let columns = rows[0]
        .iter()
        .enumerate()
        .map(|(at, name)| VariableDefinition {
            name: name.clone(),
            inferred_type: "text".into(),
            missing: rows[1..]
                .iter()
                .filter(|row| csv::missing(&row[at]))
                .count(),
            units: None,
            description: None,
            origin: "inferred from all captured rows".into(),
            label: None,
            storage_type: None,
            display_format: None,
            value_labels: None,
            missing_codes: Default::default(),
        });
    Ok((rows.len() - 1, columns.collect()))
}

/// One captured file: its bytes in the blob folder and its dictionary record.
#[allow(clippy::too_many_arguments)]
pub(crate) fn import_bytes(
    store: &Store,
    ws: &str,
    title: &str,
    bytes: &[u8],
    ext: &str,
    acquisition: DataAcquisition,
    supersedes: Option<&str>,
    operation: &str,
) -> WorkbenchResult<DeskRecord> {
    let mut version = DatasetVersion {
        schema_version: 1,
        artifact_id: None,
        content_hash: crate::sha256::hex(bytes),
        external_reference: None,
        rows: 0,
        columns: Vec::new(),
        acquisition,
        diagnostics_coverage: "exhaustive captured rows".into(),
        delimiter: ext.into(),
        limitations: Vec::new(),
        value_labels: Vec::new(),
        source_format: None,
        connector: None,
    };
    if matches!(ext, "dta" | "xlsx") {
        let profile = if ext == "dta" {
            dta::scan_contents(bytes, bytes.len() as u64, None)?.profile
        } else {
            xlsx::read(bytes, None, None)?.0
        };
        version.rows = profile.rows;
        version.columns = profile.columns;
        version.value_labels = profile.value_labels;
        version.source_format = profile.source_format;
    } else {
        (version.rows, version.columns) = csv_columns(bytes, ext)?;
    }
    version.artifact_id = Some(store_blob(store, ws, bytes, ext, &version.content_hash)?);
    desk::insert(
        store,
        ws,
        "dataset",
        title,
        serde_json::to_value(version).map_err(err)?,
        supersedes,
        operation,
    )
}

fn store_blob(
    store: &Store,
    ws: &str,
    bytes: &[u8],
    ext: &str,
    content_hash: &str,
) -> WorkbenchResult<String> {
    // The media kind is part of the id, as it is of the unique key: the same
    // bytes imported as .csv and as .tsv are two artifacts.
    let artifact = format!(
        "data_{content_hash}_{ext}_{}",
        crate::sha256::hex(ws.as_bytes())
    );
    let destination = store
        .root_path()
        .join("blobs")
        .join(format!("{content_hash}.{ext}"));
    desk::write_blob_atomic(&destination, bytes, content_hash).map_err(err)?;
    store.connection()?.execute("INSERT OR IGNORE INTO artifacts(id,workspace_id,content_hash,media_kind,size_bytes,origin,storage_reference,created_at) VALUES(?1,?2,?3,?4,?5,'dataset',?6,?7)",params![artifact,ws,content_hash,ext,bytes.len() as i64,destination.to_string_lossy(),desk::now()]).map_err(err)?;
    store
        .connection()?
        .query_row(
            "SELECT id FROM artifacts WHERE workspace_id=?1 AND content_hash=?2 AND media_kind=?3",
            params![ws, content_hash, ext],
            |r| r.get(0),
        )
        .map_err(err)
}
