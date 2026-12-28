//! Reconnecting a native provider can replay the same history into another
//! binding incarnation. Keep one portable identity and its original timestamps.
use super::{err, WorkbenchResult};
use rusqlite::{Connection, OptionalExtension};

/// The sync kinds whose records belong to one conversation.
pub const KINDS: [&str; 2] = ["turns", "transcript_items"];

/// The conversation a local turn or message belongs to.
pub fn session_of(
    connection: &Connection,
    kind: &str,
    id: &str,
) -> WorkbenchResult<Option<String>> {
    connection
        .query_row(
            &format!("SELECT b.session_id FROM {kind} r JOIN session_bindings b ON b.id=r.binding_id WHERE r.id=?1"),
            [id],
            |r| r.get(0),
        )
        .optional()
        .map_err(err)
}

/// The local turns or messages of one conversation.
pub fn of_session(
    connection: &Connection,
    kind: &str,
    session: &str,
) -> WorkbenchResult<Vec<String>> {
    let mut statement = connection
        .prepare(&format!("SELECT r.id FROM {kind} r JOIN session_bindings b ON b.id=r.binding_id WHERE b.session_id=?1"))
        .map_err(err)?;
    let ids = statement
        .query_map([session], |r| r.get(0))
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err);
    ids
}

/// The window partitions have one row each when a provider thread
/// occurs once per session and its turn identities are unique. The unique
/// (binding_id, provider_item_id) constraint covers message identities.
/// Decide inside the capture snapshot, including NULL turn ID fallbacks.
pub(super) fn queries(c: &Connection) -> WorkbenchResult<(String, String)> {
    if !c.is_autocommit() && !c.query_row(
        "SELECT EXISTS(SELECT 1 FROM session_bindings GROUP BY session_id,provider_thread_id HAVING count(*)>1)
          OR EXISTS(SELECT 1 FROM turns GROUP BY binding_id,COALESCE(provider_turn_id,id) HAVING count(*)>1)",
        [],|r|r.get::<_,bool>(0)).map_err(err)? {
        return Ok((
            "SELECT t.id,b.session_id,t.state,t.error_json,t.created_at,t.terminal_at,t.client_submission_id FROM turns t JOIN session_bindings b ON b.id=t.binding_id WHERE t.terminal_at IS NOT NULL ORDER BY t.id".into(),
            "SELECT i.id,b.session_id,i.turn_id,i.item_kind,i.payload_json,i.created_at FROM transcript_items i JOIN session_bindings b ON b.id=i.binding_id LEFT JOIN turns t ON t.id=i.turn_id WHERE i.is_final=1 AND (i.turn_id IS NULL OR t.terminal_at IS NOT NULL) ORDER BY i.id".into()
        ));
    }
    Ok((turns(), messages()))
}

// The window functions sort every row, so the CTEs carry only the columns
// read after them; a message's payload is fetched for the rows returned.
const TURNS: &str = r#"
WITH portable_turns AS (
 SELECT t.id, t.state, t.error_json, t.terminal_at, b.session_id,
 FIRST_VALUE(t.id) OVER history AS portable_id,
 FIRST_VALUE(t.created_at) OVER history AS first_created_at,
 MIN(t.terminal_at) OVER (PARTITION BY b.session_id,b.provider_thread_id,COALESCE(t.provider_turn_id,t.id)) AS first_terminal_at,
 ROW_NUMBER() OVER (PARTITION BY b.session_id,b.provider_thread_id,COALESCE(t.provider_turn_id,t.id) ORDER BY b.incarnation DESC,t.id DESC) AS latest
 FROM turns t JOIN session_bindings b ON b.id=t.binding_id
 WINDOW history AS (PARTITION BY b.session_id,b.provider_thread_id,COALESCE(t.provider_turn_id,t.id) ORDER BY b.incarnation,t.id)
)
"#;

pub fn turns() -> String {
    format!("{TURNS} SELECT portable_id,session_id,state,error_json,first_created_at,first_terminal_at,(SELECT client_submission_id FROM turns WHERE id=portable_id) FROM portable_turns WHERE latest=1 AND terminal_at IS NOT NULL ORDER BY portable_id")
}
pub fn messages() -> String {
    format!(
        r#"{TURNS}, portable_messages AS (
 SELECT i.id AS row_id,i.item_kind,i.is_final,i.turn_id,b.session_id,t.portable_id AS portable_turn_id,t.terminal_at,
 FIRST_VALUE(i.id) OVER history AS portable_id,
 FIRST_VALUE(i.created_at) OVER history AS first_created_at,
 ROW_NUMBER() OVER (PARTITION BY b.session_id,b.provider_thread_id,i.provider_item_id ORDER BY b.incarnation DESC,i.id DESC) AS latest
 FROM transcript_items i JOIN session_bindings b ON b.id=i.binding_id
 LEFT JOIN portable_turns t ON t.id=i.turn_id
 WINDOW history AS (PARTITION BY b.session_id,b.provider_thread_id,i.provider_item_id ORDER BY b.incarnation,i.id)
)
SELECT portable_id,session_id,portable_turn_id,item_kind,
 (SELECT payload_json FROM transcript_items WHERE id=row_id) AS payload_json,first_created_at
FROM portable_messages WHERE latest=1 AND is_final=1 AND (turn_id IS NULL OR terminal_at IS NOT NULL) ORDER BY portable_id"#
    )
}

/// Incoming corrections also update the newest replay visible to this device.
/// Provider identities and binding associations remain local.
pub fn mirror(connection: &Connection, kind: &str, id: &str) -> WorkbenchResult<()> {
    let (provider, columns) = if kind == "turns" {
        (
            "provider_turn_id",
            "state,error_json,updated_at,terminal_at",
        )
    } else {
        (
            "provider_item_id",
            "item_kind,payload_json,is_final,updated_at",
        )
    };
    connection.execute(&format!(r#"
UPDATE {kind} SET ({columns})=(SELECT {columns} FROM {kind} WHERE id=?1)
WHERE id<>?1 AND id IN (
 SELECT copy.id FROM {kind} original
 JOIN session_bindings ob ON ob.id=original.binding_id
 JOIN session_bindings cb ON cb.session_id=ob.session_id AND cb.provider_thread_id=ob.provider_thread_id
 JOIN {kind} copy ON copy.binding_id=cb.id AND copy.{provider}=original.{provider}
 WHERE original.id=?1
)"#), [id]).map_err(err)?;
    Ok(())
}
