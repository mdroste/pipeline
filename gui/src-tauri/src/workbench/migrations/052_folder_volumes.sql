-- The volume each saved folder identity was on. An identity holds the device
-- number of one mount, and the system can hand a volume another number the next
-- time; this shows whether a folder with another number is still the same one.
-- Local to this computer.
CREATE TABLE folder_volumes (
    workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    identity TEXT NOT NULL,
    volume TEXT NOT NULL,
    PRIMARY KEY (workspace_id, identity)
);
