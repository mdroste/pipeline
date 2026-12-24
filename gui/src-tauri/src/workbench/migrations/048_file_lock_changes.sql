-- A file lock and its removal both travel to the researcher's other computers,
-- so an unlocked path keeps its row, with the locks that were taken off it. A
-- lock from before this migration has no date.
ALTER TABLE agent_file_locks ADD COLUMN locked INTEGER NOT NULL DEFAULT 1;
ALTER TABLE agent_file_locks ADD COLUMN changed_at TEXT NOT NULL DEFAULT '';
ALTER TABLE agent_file_locks ADD COLUMN removed_json TEXT NOT NULL DEFAULT '[]';
ALTER TABLE agent_file_locks ADD COLUMN moved INTEGER NOT NULL DEFAULT 0;
