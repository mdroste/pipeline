-- An old turn only needs a point lookup in each newer connection to its thread.
-- Provider identities can be absent or repeated. Keep submission IDs independent.
CREATE INDEX turns_binding_provider ON turns(binding_id, provider_turn_id)
    WHERE provider_turn_id IS NOT NULL;
