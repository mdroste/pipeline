-- Which computer wrote each revision, so a computer can count what it has from
-- another one and say whether everything that computer sent has arrived.
-- A revision forgotten before this migration was a superseded window layout,
-- which isn't counted, so its writer stays unknown.
ALTER TABLE sync_versions ADD COLUMN device_id TEXT;
UPDATE sync_versions SET device_id = json_extract(body_json, '$.deviceId');
CREATE INDEX sync_versions_author ON sync_versions(device_id, kind, published);
ALTER TABLE sync_pruned ADD COLUMN device_id TEXT;

-- The latest report from each computer, this one included.
CREATE TABLE sync_devices (
    device_id TEXT PRIMARY KEY,
    report_json TEXT NOT NULL
);
