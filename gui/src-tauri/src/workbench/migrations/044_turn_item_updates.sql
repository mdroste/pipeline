-- Automation activity reads the newest change among a turn's items every few
-- seconds. updated_at sits after each item's payload, so without this index
-- SQLite reads every payload of the turn to find it.
CREATE INDEX transcript_items_turn_updated ON transcript_items(turn_id, updated_at);
