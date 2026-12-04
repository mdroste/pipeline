-- Dropbox sync bookkeeping that keeps each cycle proportional to what changed,
-- and a repair for papers that Pipeline 1.7.0 sync inserted without a type.

-- Revision parents and value fingerprints, so a cycle finds current records
-- without parsing every stored revision. Filled in when first needed.
ALTER TABLE sync_versions ADD COLUMN parents_json TEXT;
ALTER TABLE sync_versions ADD COLUMN value_hash TEXT;
ALTER TABLE sync_applied ADD COLUMN value_hash TEXT;
UPDATE sync_versions SET parents_json = json_extract(body_json, '$.parents');

-- Superseded workspace layouts. Remembered so a file Dropbox still holds is
-- never read again; remove_remote marks this device's own files to delete.
CREATE TABLE sync_pruned (
    id TEXT PRIMARY KEY,
    remove_remote INTEGER NOT NULL DEFAULT 0
);

-- Fingerprints of stored files already copied to Dropbox, keyed by local path,
-- so an unchanged file is not read and hashed again on every cycle.
CREATE TABLE sync_blob_exports (
    local_path TEXT PRIMARY KEY,
    size_bytes INTEGER NOT NULL,
    modified_ns INTEGER NOT NULL,
    sha256 TEXT NOT NULL
);

-- App writes always keep role and document type in step, so a manuscript or
-- appendix typed 'other' can only come from a sync that dropped the type.
UPDATE papers SET document_type = CASE role WHEN 'manuscript' THEN 'paper' ELSE 'appendix' END
WHERE document_type = 'other' AND role IN ('manuscript', 'appendix');
