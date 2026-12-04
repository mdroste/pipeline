-- Search indexing reads a project's record history through the search view.
-- Without this index every pass scanned the history of every project.
CREATE INDEX project_record_history_workspace ON project_record_history(workspace_id);
