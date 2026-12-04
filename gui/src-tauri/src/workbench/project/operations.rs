//! Filesystem-operation journal. Callers hold the project lock and serialize
//! the original request before dispatch. Unknown is durable before side effects;
//! replay returns the stored JSON, and failed operations are never auto-retried.
//! Large stored records are compacted once they are old; see `compact`.
use super::{err, hash, now, record};
use crate::workbench::store::{Store, WorkbenchError, WorkbenchResult};
use rusqlite::{params, OptionalExtension as _};
use serde_json::{json, Value};
pub(super) enum Begin {
    Replay(Value),
    Started(Receipt),
}
pub(super) struct Receipt {
    operation_id: String,
}
pub(super) fn begin(
    store: &Store,
    operation_id: &str,
    request: &[u8],
    conflict: &str,
    recovery: &str,
) -> WorkbenchResult<Begin> {
    let fingerprint = hash(request);
    let previous: Option<(String, String)> = store
        .connection()?
        .query_row(
            "SELECT request_hash,response_json FROM project_operations WHERE operation_id=?1",
            [operation_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(err)?;
    if let Some((old, response)) = previous {
        if old != fingerprint {
            return Err(WorkbenchError::conflict(conflict));
        }
        let stored: Value = serde_json::from_str(&response).map_err(err)?;
        return Ok(Begin::Replay(expanded(store, stored)));
    }
    store
        .connection()?
        .execute(
            "INSERT INTO project_operations VALUES(?1,?2,?3,?4)",
            params![
                operation_id,
                fingerprint,
                json!({"outcome":"unknown","recovery":recovery}).to_string(),
                now()
            ],
        )
        .map_err(err)?;
    Ok(Begin::Started(Receipt {
        operation_id: operation_id.into(),
    }))
}
impl Receipt {
    pub(super) fn complete(self, store: &Store, value: &Value) -> WorkbenchResult<()> {
        store
            .connection()?
            .execute(
                "UPDATE project_operations SET response_json=?2 WHERE operation_id=?1",
                params![self.operation_id, value.to_string()],
            )
            .map_err(err)?;
        Ok(())
    }
}

/// Rows older than this keep a receipt instead of a large record.
const KEEP_FULL_DAYS: i64 = 1;
/// Responses at least this long are compacted once old.
const LARGE_RESPONSE: i64 = 64 * 1024;

/// Every journalled change keeps its row, as the record of what was done, but a
/// row's response can be a whole edit with thousands of files in it. The app
/// sends a fresh operation ID per request, so once a day has passed a project
/// record in a response is replaced by its identity: a later replay reads the
/// record as it is now. Rows whose outcome is still unknown are kept whole for
/// recovery. Returns how many rows were compacted.
pub(crate) fn compact(store: &Store) -> WorkbenchResult<usize> {
    let cutoff = (chrono::Utc::now() - chrono::Duration::days(KEEP_FULL_DAYS)).to_rfc3339();
    store
        .connection()?
        .execute(
            "UPDATE project_operations SET response_json=json_object('compacted',json('true'),'workspaceId',json_extract(response_json,'$.workspaceId'),'id',json_extract(response_json,'$.id'),'kind',json_extract(response_json,'$.kind'),'revision',json_extract(response_json,'$.revision')) WHERE created_at < ?1 AND length(CAST(response_json AS BLOB)) >= ?2 AND json_valid(response_json) AND json_type(response_json,'$.workspaceId')='text' AND json_type(response_json,'$.id')='text' AND json_type(response_json,'$.kind')='text' AND json_type(response_json,'$.revision')='integer' AND json_extract(response_json,'$.outcome') IS NOT 'unknown'",
            params![cutoff, LARGE_RESPONSE],
        )
        .map_err(err)
}

/// A compacted response replays as the record it names, read now.
fn expanded(store: &Store, stored: Value) -> Value {
    if stored["compacted"] != true {
        return stored;
    }
    let (Some(ws), Some(id), Some(kind)) = (
        stored["workspaceId"].as_str(),
        stored["id"].as_str(),
        stored["kind"].as_str(),
    ) else {
        return stored;
    };
    record(store, ws, id, kind)
        .ok()
        .and_then(|current| serde_json::to_value(current).ok())
        .unwrap_or(stored)
}

#[cfg(test)]
mod tests {
    use super::{begin, compact, Begin};
    use crate::workbench::project::test_support::fixture;
    use serde_json::json;
    #[test]
    fn unknown_is_durable_and_replay_is_exact() {
        let f = fixture();
        let receipt =
            match begin(&f.store, "journal-test", b"original", "conflict", "recover").unwrap() {
                Begin::Started(receipt) => receipt,
                _ => panic!("new operation"),
            };
        let Begin::Replay(unknown) =
            begin(&f.store, "journal-test", b"original", "conflict", "recover").unwrap()
        else {
            panic!("must not execute twice")
        };
        assert_eq!(unknown, json!({"outcome":"unknown", "recovery":"recover"}));
        assert!(begin(
            &f.store,
            "journal-test",
            b"different",
            "conflict",
            "recover"
        )
        .is_err());
        let value = json!({"opaqueExtension":[null, 3],"saved":true});
        receipt.complete(&f.store, &value).unwrap();
        let Begin::Replay(saved) =
            begin(&f.store, "journal-test", b"original", "conflict", "recover").unwrap()
        else {
            panic!("must replay")
        };
        assert_eq!(saved, value);
    }
    #[test]
    fn old_large_records_are_compacted_and_replay_the_current_record() {
        use crate::workbench::project::test_support::task;
        let f = fixture();
        let current = task(&f);
        let mut large = serde_json::to_value(&current).unwrap();
        large["body"]["padding"] = json!("x".repeat(70 * 1024));
        let connection = f.store.connection().unwrap();
        for (operation, response, created) in [
            ("old-large", large.to_string(), "2000-01-01T00:00:00+00:00"),
            (
                "old-small",
                json!({"saved":true}).to_string(),
                "2000-01-01T00:00:00+00:00",
            ),
            ("new-large", large.to_string(), "2999-01-01T00:00:00+00:00"),
        ] {
            connection
                .execute(
                    "INSERT INTO project_operations VALUES(?1,'digest',?2,?3)",
                    rusqlite::params![operation, response, created],
                )
                .unwrap();
        }
        assert_eq!(compact(&f.store).unwrap(), 1);
        let stored = |operation: &str| -> String {
            connection
                .query_row(
                    "SELECT response_json FROM project_operations WHERE operation_id=?1",
                    [operation],
                    |row| row.get(0),
                )
                .unwrap()
        };
        assert!(stored("old-large").len() < 1024);
        assert!(stored("new-large").len() > 64 * 1024);
        assert_eq!(stored("old-small"), json!({"saved":true}).to_string());
        // The replay hashes `digest` as its request, so fake the matching hash.
        connection
            .execute(
                "UPDATE project_operations SET request_hash=?1 WHERE operation_id='old-large'",
                [crate::workbench::project::hash(b"request")],
            )
            .unwrap();
        let Begin::Replay(replayed) =
            begin(&f.store, "old-large", b"request", "conflict", "recover").unwrap()
        else {
            panic!("must replay")
        };
        assert_eq!(replayed, serde_json::to_value(&current).unwrap());
    }
}
