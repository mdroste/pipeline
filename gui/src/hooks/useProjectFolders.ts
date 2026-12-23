import { useCallback, useEffect, useRef, useState } from "react";
import { appEvents } from "../lib/appEvents";
import type { ProjectFolder } from "../lib/projectFolders";
import { useProjectEnvironment } from "../lib/projectEnvironment";
import { workbenchErrorMessage } from "../lib/workbenchError";

const NONE: ProjectFolder[] = [];

/** The project's folders, the main one first; empty until they are read. */
export default function useProjectFolders(workspaceId: string | null) {
  const { folderClient } = useProjectEnvironment();
  const [read, setRead] = useState<{
    workspaceId: string;
    folders: ProjectFolder[];
  } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const latest = useRef(0);
  const refresh = useCallback(async () => {
    const request = ++latest.current;
    if (!workspaceId) return;
    try {
      const folders = await folderClient.list(workspaceId);
      if (request !== latest.current) return;
      setRead({ workspaceId, folders });
      setError(null);
    } catch (cause) {
      if (request === latest.current) setError(workbenchErrorMessage(cause));
    }
  }, [workspaceId, folderClient]);
  useEffect(() => {
    void refresh();
    const off = appEvents.on("project-folders-changed", (event) => {
      if (event.workspaceId === workspaceId) void refresh();
    });
    return () => {
      latest.current++;
      off();
    };
  }, [refresh, workspaceId]);
  return {
    folders: read?.workspaceId === workspaceId ? read.folders : NONE,
    error,
    refresh,
  };
}
