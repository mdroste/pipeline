-- Who made each edit. A save in Files or Editor and an assistant's direct edit
-- leave the same records, so one couldn't be told from the other. The journal
-- of project operations names the caller: an assistant's have IDs of their own.
-- A save it doesn't cover, as in a restored backup, has an unknown author.
DROP TRIGGER project_history;

UPDATE project_records SET body_json = json_set(body_json, '$.origin', saved.origin)
FROM (
    SELECT json_extract(response_json, '$.checkpointId') AS id,
           CASE WHEN operation_id GLOB 'conversation-*' THEN 'assistant' ELSE 'researcher' END AS origin
    FROM project_operations
    WHERE json_valid(response_json) AND json_type(response_json, '$.application') = 'object'
) AS saved
WHERE project_records.id = saved.id AND project_records.kind = 'checkpoint'
  AND json_valid(project_records.body_json);

-- A save's task has the checks Pipeline gave it, and a new file's copy starts
-- empty. An action item the researcher worded the same way has neither.
UPDATE project_records SET body_json = json_set(body_json, '$.origin', 'unknown')
WHERE kind = 'checkpoint' AND json_valid(body_json) AND json_type(body_json, '$.origin') IS NULL
  AND json_extract(body_json, '$.state') NOT IN ('isolated', 'review')
  AND EXISTS (
      SELECT 1 FROM project_records task
      WHERE task.id = json_extract(project_records.body_json, '$.taskId') AND task.kind = 'task'
        AND json_valid(task.body_json)
        AND json_type(task.body_json, '$.automatic') IS NULL
        AND json_extract(task.body_json, '$.anchorId') IS NULL
        AND json_array_length(task.body_json, '$.expectedOutputs') = 1
        AND (
            (json_extract(task.body_json, '$.objective') = 'Edit ' || json_extract(task.body_json, '$.expectedOutputs[0]')
             AND json_extract(task.body_json, '$.expectedChecks') = '["Rebuild the accepted file combination"]')
            OR (json_extract(task.body_json, '$.objective') = 'Create ' || json_extract(task.body_json, '$.expectedOutputs[0]')
                AND json_extract(task.body_json, '$.expectedChecks') = '[]'
                AND json_extract(project_records.body_json, '$.base') = '{}'))
  );

-- The action item behind the researcher's own save is no action item. An
-- assistant's keeps no author, so nothing about it changes for sync.
UPDATE project_records SET body_json = json_set(body_json, '$.origin', saved.origin)
FROM (
    SELECT json_extract(body_json, '$.taskId') AS id, json_extract(body_json, '$.origin') AS origin
    FROM project_records
    WHERE kind = 'checkpoint' AND json_valid(body_json)
      AND json_extract(body_json, '$.origin') IN ('researcher', 'unknown')
) AS saved
WHERE project_records.id = saved.id AND project_records.kind = 'task'
  AND json_valid(project_records.body_json);

CREATE TRIGGER project_history BEFORE UPDATE ON project_records WHEN OLD.kind <> 'inventory' BEGIN
 INSERT OR IGNORE INTO project_record_history VALUES(OLD.id,OLD.revision,OLD.workspace_id,OLD.kind,OLD.body_json,OLD.updated_at);
END;

-- Finds the edits waiting for the researcher however many came after them.
CREATE INDEX project_open_edits ON project_records(workspace_id, kind, updated_at DESC, id)
WHERE kind = 'checkpoint' AND json_valid(body_json)
  AND json_extract(body_json, '$.state') IN ('isolated', 'review');
