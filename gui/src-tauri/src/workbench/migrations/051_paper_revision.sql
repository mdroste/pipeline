-- Local concurrency token. Activity timestamps can stay unchanged after a
-- merge, and the selected paper_revision identifies the file, not its metadata.
ALTER TABLE papers ADD COLUMN revision INTEGER NOT NULL DEFAULT 1;
