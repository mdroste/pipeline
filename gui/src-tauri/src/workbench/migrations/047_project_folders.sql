-- A project's further folders. Each is a workspace row of its own, named by
-- its project in `parent_id`, so working copies, edits, locks, command
-- settings and version control work in it as in the project's main folder,
-- which stays on the project's own row. Conversations, documents and notes
-- belong to the project, never to a further folder.
ALTER TABLE workspaces ADD COLUMN parent_id TEXT;
CREATE INDEX workspaces_parent ON workspaces(parent_id) WHERE parent_id IS NOT NULL;
