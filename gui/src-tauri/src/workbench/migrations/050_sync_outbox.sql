-- Local only. Keep publication and its progress report proportional to one
-- batch, even with a long history of previously delivered revisions.
CREATE INDEX sync_outbox ON sync_versions(id) WHERE published=0;
ALTER TABLE sync_config ADD COLUMN outbox_count INTEGER NOT NULL DEFAULT 0;
UPDATE sync_config SET outbox_count=(SELECT COUNT(*) FROM sync_versions WHERE published=0);
CREATE TRIGGER sync_outbox_configured AFTER INSERT ON sync_config BEGIN
    UPDATE sync_config SET outbox_count=(SELECT COUNT(*) FROM sync_versions WHERE published=0);
END;
CREATE TRIGGER sync_outbox_add AFTER INSERT ON sync_versions WHEN NEW.published=0 BEGIN
    UPDATE sync_config SET outbox_count=outbox_count+1;
END;
CREATE TRIGGER sync_outbox_remove AFTER DELETE ON sync_versions WHEN OLD.published=0 BEGIN
    UPDATE sync_config SET outbox_count=outbox_count-1;
END;
CREATE TRIGGER sync_outbox_changed AFTER UPDATE OF published ON sync_versions
WHEN (NEW.published=0)<>(OLD.published=0) BEGIN
    UPDATE sync_config SET outbox_count=outbox_count+(NEW.published=0)-(OLD.published=0);
END;
