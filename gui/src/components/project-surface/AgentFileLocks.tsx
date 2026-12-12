import { useState } from "react";
import useAgentFileLocks from "../../hooks/useAgentFileLocks";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { button, muted } from "./shared";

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
            tools. You can run host execution profiles yourself.
          </p>
          {locks.paths?.length === 0 && (
            <p className={muted}>No files or folders locked.</p>
          )}
          {locks.paths?.map((path) => (
            <div className="flex items-center gap-2" key={path}>
              <span className="min-w-0 flex-1 break-all">{path}</span>
              <button
                className={button}
                aria-label={"Unlock " + path}
                onClick={() => {
                  setError("");
                  void locks
                    .set(path, false)
                    .catch((e) => setError(workbenchErrorMessage(e)));
                }}
              >
                Unlock
              </button>
            </div>
          ))}
          {(locks.error || error) && (
            <p role="alert">
              {locks.error || error}{" "}
              <button className={button} onClick={locks.reload}>
                Refresh
              </button>
            </p>
          )}
        </div>
      )}
    </details>
  );
}
