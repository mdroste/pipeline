import { useEffect, useState } from "react";
import { useProjectEnvironment } from "../lib/projectEnvironment";
import { projectMapClient } from "../lib/project-map/client";
import type { HistorySince } from "../lib/project-map/types";

/**
 * What Git says changed in the project's folder since `since`. Read again
 * when `stamp`, a key of the project's files and records, changes. Null while
 * reading, without a folder or a moment, and in a sample project.
 */
export default function useProjectSince({
  workspaceId,
  root,
  since,
  enabled,
  stamp,
}: {
  workspaceId: string;
  root: string | null;
  since: string | null;
  enabled: boolean;
  stamp: unknown;
}): HistorySince | null {
  const { signals: sample } = useProjectEnvironment();
  const key = `${workspaceId}\n${root ?? ""}\n${since ?? ""}`;
  const [state, setState] = useState<{
    key: string;
    history: HistorySince | null;
  }>({ key: "", history: null });
  const active = enabled && Boolean(root && since) && !sample;
  useEffect(() => {
    if (!active || !since) return;
    let live = true;
    // A change to the project's records arrives in bursts; read once after it.
    const timer = setTimeout(() => {
      projectMapClient
        .since(workspaceId, since)
        .then((history) => {
          if (live) setState({ key, history: history ?? null });
        })
        // History is extra detail; without it the card shows the file list.
        .catch(() => {
          if (live)
            setState((old) => (old.key === key ? old : { key, history: null }));
        });
    }, 250);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [active, key, workspaceId, since, stamp]);
  return active && state.key === key ? state.history : null;
}
