CREATE INDEX turns_active_by_created ON turns(created_at DESC) WHERE terminal_at IS NULL;
CREATE INDEX research_executions_active_by_created ON research_executions(created_at DESC) WHERE outcome IN ('queued','running','outcome_unknown');
