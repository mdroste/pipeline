import { useCallback, useEffect, useState } from "react";
import {
  fallen,
  loadWatched,
  markWatchSeen,
  observe,
  saveWatched,
  toggleWatch,
  type Watched,
} from "../lib/project-map/watch";
import type { MapCheck, ProjectChecks } from "../lib/project-map/types";

// Views open at once (the Overview and Checks) share one copy per project.
const listeners = new Set<(workspaceId: string) => void>();
const store = (workspaceId: string, watched: Watched) => {
  saveWatched(workspaceId, watched);
  for (const listener of listeners) listener(workspaceId);
};

/**
 * The checks the researcher watches in a project, compared with each new
 * reading of `checks`, and the ones that stopped holding since last looked at.
 */
export default function useWatchedChecks(
  workspaceId: string,
  checks: ProjectChecks | null,
) {
  const [watched, setWatched] = useState<Watched>(() =>
    loadWatched(workspaceId),
  );
  useEffect(() => {
    setWatched(loadWatched(workspaceId));
    const listener = (changed: string) => {
      if (changed === workspaceId) setWatched(loadWatched(workspaceId));
    };
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
    };
  }, [workspaceId]);
  useEffect(() => {
    if (!checks) return;
    const current = loadWatched(workspaceId);
    const next = observe(current, checks);
    if (next !== current) store(workspaceId, next);
  }, [workspaceId, checks]);
  const toggle = useCallback(
    (check: MapCheck) =>
      store(
        workspaceId,
        toggleWatch(loadWatched(workspaceId), check, new Date().toISOString()),
      ),
    [workspaceId],
  );
  const acknowledge = useCallback(
    () =>
      store(
        workspaceId,
        markWatchSeen(loadWatched(workspaceId), new Date().toISOString()),
      ),
    [workspaceId],
  );
  return {
    watched,
    toggle,
    acknowledge,
    fallen: fallen(watched, checks),
  };
}
