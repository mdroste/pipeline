-- Device-local starting position for the next bounded file upload.
ALTER TABLE sync_config ADD COLUMN export_cursor INTEGER NOT NULL DEFAULT 0;
