CREATE TABLE passage_comments (
 workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
 document_key TEXT NOT NULL,
 id TEXT PRIMARY KEY,
 anchor_json TEXT NOT NULL,
 body TEXT NOT NULL,
 replacement TEXT,
 created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
CREATE INDEX passage_comments_document ON passage_comments(workspace_id, document_key, created_at, id);
