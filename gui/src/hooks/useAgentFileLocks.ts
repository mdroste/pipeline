import { useEffect, useMemo, useState } from "react";
import { indexFileProtection } from "../lib/outputLockFiles";
import { projectClient } from "../lib/projectClient";
import { appEvents } from "../lib/appEvents";
import { workbenchErrorMessage } from "../lib/workbenchError";

export default function useAgentFileLocks(workspaceId: string | undefined) {
  const [state, setState] = useState<{
    workspaceId: string;
    paths: string[];
  } | null>(null);
  const [error, setError] = useState("");
  const [attempt, retry] = useState(0);
  useEffect(() => {
    setError("");
    setState(null);
    if (!workspaceId) return;
    let current = true,
      updated = false;
    const off = appEvents.on("agent-locks-changed", (event) => {
      if (event.workspaceId === workspaceId) {
        updated = true;
        setState(event);
        setError("");
      }
    });
    void projectClient
      .agentLocks(workspaceId)
      .then((paths) => {
        if (current && !updated) setState({ workspaceId, paths });
      })
      .catch((e) => {
        if (current && !updated) setError(workbenchErrorMessage(e));
      });
    return () => {
      current = false;
      off();
    };
  }, [workspaceId, attempt]);
  const paths = state?.workspaceId === workspaceId ? state?.paths : undefined;
  const protection = useMemo(() => indexFileProtection(paths ?? []), [paths]);
  const set = async (path: string, locked: boolean) => {
    if (!workspaceId) return;
    const next = await projectClient.setAgentLock(workspaceId, path, locked);
    appEvents.emit("agent-locks-changed", { workspaceId, paths: next });
  };
  const setBatch =
    (write: typeof projectClient.setOutputLocks) =>
    async (root: string, paths: string[], locked: boolean) => {
      if (!workspaceId)
        throw new Error("Choose a project to change assistant locks.");
      const next = await write(workspaceId, root, paths, locked);
      appEvents.emit("agent-locks-changed", { workspaceId, paths: next });
    };
  return {
    paths,
    protection,
    set,
    setOutputFiles: setBatch(projectClient.setOutputLocks),
    setSelectedFiles: setBatch(projectClient.setSelectedLocks),
    error,
    reload: () => retry((n) => n + 1),
  };
}
