-- Preserve references from handoffs and the research inventory view while
-- widening the revision format constraint. The migrator disables foreign keys
-- during this transaction and checks all references before commit.
PRAGMA legacy_alter_table = ON;
ALTER TABLE paper_revisions RENAME TO previous_paper_revisions;
CREATE TABLE paper_revisions (
    id TEXT PRIMARY KEY,
    paper_id TEXT NOT NULL REFERENCES papers(id) ON DELETE CASCADE,
    input_kind TEXT NOT NULL CHECK (input_kind IN ('pdf', 'tex', 'docx', 'pptx', 'source_tree', 'text')),
    entrypoint TEXT NOT NULL,
    dependency_manifest_json TEXT NOT NULL,
    content_hash TEXT NOT NULL,
    text_reference TEXT,
    compiled_artifact_id TEXT REFERENCES artifacts(id) ON DELETE SET NULL,
    extraction_json TEXT NOT NULL,
    capture_complete INTEGER NOT NULL CHECK (capture_complete IN (0, 1)),
    captured_at TEXT NOT NULL,
    UNIQUE(paper_id, content_hash)
);
INSERT INTO paper_revisions SELECT * FROM previous_paper_revisions;
DROP TABLE previous_paper_revisions;
PRAGMA legacy_alter_table = OFF;
CREATE INDEX paper_revisions_paper_captured ON paper_revisions(paper_id, captured_at DESC);
CREATE TRIGGER research_dirty_paper_revisions_insert AFTER INSERT ON paper_revisions BEGIN
 INSERT INTO research_index_state(workspace_id) SELECT (SELECT workspace_id FROM papers WHERE id=NEW.paper_id) WHERE (SELECT workspace_id FROM papers WHERE id=NEW.paper_id) IS NOT NULL
 ON CONFLICT(workspace_id) DO UPDATE SET generation=generation+1,cursor='',byte_offset=0,complete=0;
 END;
CREATE TRIGGER research_dirty_paper_revisions_update AFTER UPDATE ON paper_revisions BEGIN
 INSERT INTO research_index_state(workspace_id) SELECT (SELECT workspace_id FROM papers WHERE id=NEW.paper_id) WHERE (SELECT workspace_id FROM papers WHERE id=NEW.paper_id) IS NOT NULL
 ON CONFLICT(workspace_id) DO UPDATE SET generation=generation+1,cursor='',byte_offset=0,complete=0;
 END;
CREATE TRIGGER research_dirty_paper_revisions_delete AFTER DELETE ON paper_revisions BEGIN
 INSERT INTO research_index_state(workspace_id) SELECT (SELECT workspace_id FROM papers WHERE id=OLD.paper_id) WHERE (SELECT workspace_id FROM papers WHERE id=OLD.paper_id) IS NOT NULL
 ON CONFLICT(workspace_id) DO UPDATE SET generation=generation+1,cursor='',byte_offset=0,complete=0;
 END;
