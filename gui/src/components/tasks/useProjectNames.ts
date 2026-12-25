import { useEffect, useState } from "react";
import { appEvents } from "../../lib/appEvents";
import { workspaceClient } from "../../lib/workbench/workspaceClient";

/** The projects a list can be filtered by, in name order, kept up to date. */
export default function useProjectNames() {
  const [projects, setProjects] = useState<{ id: string; name: string }[]>([]);
  useEffect(() => {
    let live = true;
    const read = () =>
      void workspaceClient
        .listWorkspaces(false)
        .then(({ workspaces }) => {
          if (live)
            setProjects(
              [...workspaces].sort((a, b) => a.name.localeCompare(b.name)),
            );
        })
        // The list still works without a project to filter by.
        .catch(() => {});
    read();
    const stop = appEvents.on("projects-changed", read);
    return () => {
      live = false;
      stop();
    };
  }, []);
  return projects;
}
