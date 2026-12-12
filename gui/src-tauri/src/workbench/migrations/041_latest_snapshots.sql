-- The session prefix still serves deletes. A reverse scan supplies both
-- descending creation time and the implicit rowid tie breaker.
DROP INDEX config_snapshots_session;
CREATE INDEX config_snapshots_session ON config_snapshots(session_id,schema_version,created_at);
DROP INDEX context_snapshots_session;
CREATE INDEX context_snapshots_session ON context_snapshots(session_id,schema_version,created_at);
