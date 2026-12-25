//! Bounded previews of datasets that earlier versions captured.
use super::{csv, dta, profile::RowPreview, xlsx, DatasetVersion};
use crate::workbench::{
    desk::{self, err},
    store::{Store, WorkbenchError, WorkbenchResult},
};
use rusqlite::params;
use std::{fs, io::Read, path::Path};

/// Captured bytes are retained in the store and parsed in memory.
pub(super) const MAX_BYTES: u64 = 32 * 1024 * 1024;

pub fn preview_rows(
    store: &Store,
    ws: &str,
    id: &str,
    start: usize,
    assistant: bool,
) -> WorkbenchResult<RowPreview> {
    if assistant && !super::policy(store, ws)?.assistant_rows {
        return Err(WorkbenchError::invalid(
            "Project policy does not permit assistant access to dataset rows",
        ));
    }
    let record = desk::record(store, ws, id)?;
    if record.kind != "dataset" {
        return Err(WorkbenchError::invalid("Choose a dataset version"));
    }
    let v: DatasetVersion = serde_json::from_value(record.body).map_err(err)?;
    let artifact = v
        .artifact_id
        .ok_or_else(|| WorkbenchError::invalid("External metadata has no captured local rows"))?;
    let path:String=store.connection()?.query_row("SELECT storage_reference FROM artifacts WHERE id=?1 AND workspace_id=?2 AND content_hash=?3",params![artifact,ws,v.content_hash],|r|r.get(0)).map_err(err)?;
    crate::workbench::store::require_available("This dataset", &path)?;
    let canonical = Path::new(&path).canonicalize().map_err(err)?;
    if !canonical.starts_with(
        store
            .root_path()
            .join("blobs")
            .canonicalize()
            .map_err(err)?,
    ) {
        return Err(WorkbenchError::invalid("Dataset escaped blob storage"));
    }
    let mut bytes = Vec::new();
    fs::File::open(canonical)
        .map_err(err)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(err)?;
    if bytes.len() as u64 > MAX_BYTES || crate::sha256::hex(&bytes) != v.content_hash {
        return Err(WorkbenchError::invalid(
            "Dataset capture failed integrity verification",
        ));
    }
    let unavailable = || WorkbenchError::invalid("Dataset preview is unavailable");
    let window = match v.delimiter.as_str() {
        "dta" => dta::verified_window(&bytes, start)?.ok_or_else(unavailable)?,
        "xlsx" => {
            let sheet = v.source_format.as_ref().and_then(|f| f.sheet.as_deref());
            xlsx::read(&bytes, sheet, Some(start))?
                .1
                .ok_or_else(unavailable)?
        }
        ext => csv::window(&bytes, ext, start)?,
    };
    Ok(RowPreview {
        columns: window.columns,
        rows: window.rows,
        start,
        total_rows: v.rows,
        coverage: "Preview only: at most 25 rows, 100 columns, 500 bytes per cell; dictionary diagnostics cover all captured rows.".into(),
        missing_codes: window.missing_codes,
    })
}
