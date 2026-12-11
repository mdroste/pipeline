CREATE TABLE project_copy_updates (
    checkpoint_id TEXT PRIMARY KEY REFERENCES project_records(id) ON DELETE CASCADE,
    workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL,
    files_json TEXT NOT NULL
);
