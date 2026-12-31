import { useState } from "react";
import type { Workspace } from "../../lib/workbench/sessionTypes";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { restoreProject } from "../projectActions";
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";

/**
 * A deleted project can still open through Back, a saved link or a relaunch.
 * Say so, and offer Restore; sending stays off until the project is restored.
 */
export default function DeletedProjectNotice({
  project,
}: {
  project: Workspace;
}) {
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const restore = async () => {
    setPending(true);
    setError(null);
    try {
      await restoreProject(project);
    } catch (cause) {
      setError(workbenchErrorMessage(cause));
    } finally {
      setPending(false);
    }
  };
  return (
    <Notice
      role="status"
      tone="warning"
      className="mx-3 mt-2"
      action={
        <Button size="sm" disabled={pending} onClick={() => void restore()}>
          {pending ? "Restoring…" : "Restore"}
        </Button>
      }
    >
      This project is in Trash. Restore it to continue its conversations.
      {error && (
        <Notice role="alert" tone="error" variant="inline" className="mt-1">
          Couldn’t restore the project. {error}
        </Notice>
      )}
    </Notice>
  );
}
