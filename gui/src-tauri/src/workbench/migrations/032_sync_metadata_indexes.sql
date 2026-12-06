-- Covering indexes for the sync metadata scans. `parents_json` and
-- `value_hash` (migration 030) sit after the large `body_json` and
-- `value_json` columns, so reading them from the table walks every large
-- row's overflow pages. These indexes answer the scans without the bodies.
CREATE INDEX sync_versions_meta ON sync_versions(id,kind,entity_id,parents_json,value_hash);
CREATE INDEX sync_applied_meta ON sync_applied(kind,entity_id,heads_json,value_hash);
