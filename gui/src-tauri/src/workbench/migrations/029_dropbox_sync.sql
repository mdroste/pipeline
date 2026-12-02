-- Local synchronization bookkeeping. These tables never travel as a database.
CREATE TABLE sync_config (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    folder TEXT NOT NULL,
    device_id TEXT NOT NULL,
    device_name TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 0,
    last_sync_at TEXT
);
CREATE TABLE sync_versions (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    entity_id TEXT NOT NULL,
    body_json TEXT NOT NULL,
    published INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX sync_versions_entity ON sync_versions(kind,entity_id);
CREATE TABLE sync_applied (
    kind TEXT NOT NULL,
    entity_id TEXT NOT NULL,
    value_json TEXT NOT NULL,
    heads_json TEXT NOT NULL,
    PRIMARY KEY(kind,entity_id)
);
