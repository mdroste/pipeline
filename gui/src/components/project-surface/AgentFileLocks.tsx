import { useState } from "react";
import useAgentFileLocks from "../../hooks/useAgentFileLocks";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { muted } from "./shared";
import { Button, EmptyState, Notice } from "../../ui";

export default function AgentFileLocks({
  workspaceId,
}: {
  workspaceId: string;
}) {
  const [open, setOpen] = useState(false),
    [error, setError] = useState("");
  const locks = useAgentFileLocks(open ? workspaceId : undefined);
  return (
    <details onToggle={(e) => setOpen(e.currentTarget.open)}>
      <summary className={"cursor-pointer " + muted}>
        Assistant file locks
      </summary>
      {open && (
        <div className="mt-2 space-y-2 text-sm">
          <p>
            Right-click a file or folder in Files and choose “Lock for
            assistants”. A folder lock covers everything inside it. You can
            still edit these files yourself.
          </p>
          <p className={muted}>
            While locks are active, assistant shell commands have read-only
            project access. Assistants can edit other files with their file
            tools. You can still run your saved run profiles yourself.
          </p>
          {locks.paths?.length === 0 && (
            <EmptyState compact title="No files or folders locked." />
          )}
          {locks.paths?.map((path) => (
            <div className="flex items-center gap-2" key={path}>
              <span className="min-w-0 flex-1 break-all">{path}</span>
              <Button
                size="sm"
                aria-label={"Unlock " + path}
                onClick={() => {
                  setError("");
                  void locks
                    .set(path, false)
                    .catch((e) => setError(workbenchErrorMessage(e)));
                }}
              >
                Unlock
              </Button>
            </div>
          ))}
          {(locks.error || error) && (
            <Notice
              tone="error"
              role="alert"
              title={
                error
                  ? "Couldn't unlock the file."
                  : "Couldn't load file locks."
              }
              action={
                <Button size="sm" onClick={locks.reload}>
                  Retry
                </Button>
              }
            >
              {error || locks.error}
            </Notice>
          )}
        </div>
      )}
    </details>
  );
}
