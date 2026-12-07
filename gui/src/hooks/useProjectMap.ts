import { useEffect, useRef, useState } from "react";
import { useProjectEnvironment } from "../lib/projectEnvironment";
import { projectMapClient } from "../lib/project-map/client";
import type { ProjectChecks, ProjectMap } from "../lib/project-map/types";
import { workbenchErrorMessage } from "../lib/workbenchError";

/** A reading this recent is shared by the views that open one after another. */
const FRESH_MS = 15_000;

interface Held<T> {
  at: number;
  /** The state of the project this reading was made for. */
  stamp: unknown;
  value: Promise<T>;
}
const maps = new Map<string, Held<ProjectMap>>();
const checks = new Map<string, Held<ProjectChecks>>();

function shared<T>(
  held: Map<string, Held<T>>,
  key: string,
  force: "asked" | "changed" | null,
  stamp: unknown,
  read: () => Promise<T>,
): Promise<T> {
  const current = held.get(key);
  // Two views that saw the same change share the one reading made for it.
  const reuse =
    force === null || (force === "changed" && Object.is(current?.stamp, stamp));
  if (current && reuse && Date.now() - current.at < FRESH_MS)
    return current.value;
  const value = read();
  held.set(key, { at: Date.now(), stamp, value });
  // A failed reading is not kept, so the next view asks again.
  value.catch(() => {
    if (held.get(key)?.value === value) held.delete(key);
  });
  return value;
}

/** Forget every held reading. Tests start from nothing. */
export function resetProjectMaps() {
  maps.clear();
  checks.clear();
}

export interface ProjectMapState {
  map: ProjectMap | null;
  checks: ProjectChecks | null;
  loading: boolean;
  error: string | null;
  /** Read the folder again now. */
  reload: () => void;
}

/**
 * The project's map, read from its folder. `stamp` is a key that changes when
 * the project's files or records change; the map is read again when it does.
 * Checks are read only by the views that show them.
 */
export default function useProjectMap({
  workspaceId,
  root,
  enabled,
  stamp,
  withChecks = false,
}: {
  workspaceId: string;
  root: string | null;
  enabled: boolean;
  stamp: unknown;
  withChecks?: boolean;
}): ProjectMapState {
  // A sample project supplies its own status and has no folder to read.
  const { signals: sample } = useProjectEnvironment();
  const [state, setState] = useState<{
    key: string;
    map: ProjectMap | null;
    checks: ProjectChecks | null;
    loading: boolean;
    error: string | null;
  }>({ key: "", map: null, checks: null, loading: false, error: null });
  const [request, setRequest] = useState(0);
  const key = `${workspaceId}\n${root ?? ""}`;
  const seen = useRef({ stamp, request, key: "" });
  const active = enabled && Boolean(root) && !sample;
  useEffect(() => {
    if (!active) return;
    const same = seen.current.key === key;
    const force =
      same && seen.current.request !== request
        ? "asked"
        : same && !Object.is(seen.current.stamp, stamp)
          ? "changed"
          : null;
    seen.current = { stamp, request, key };
    let live = true;
    setState((old) =>
      old.key === key
        ? { ...old, loading: true }
        : { key, map: null, checks: null, loading: true, error: null },
    );
    // A change to the project's records arrives in bursts; read once after it.
    const timer = setTimeout(
      () => {
        const reading = Promise.all([
          shared(maps, workspaceId, force, stamp, () =>
            projectMapClient.read(workspaceId),
          ),
          withChecks
            ? shared(checks, workspaceId, force, stamp, () =>
                projectMapClient.checks(workspaceId),
              )
            : null,
        ]);
        reading
          .then(([map, found]) => {
            if (live)
              setState((old) => ({
                key,
                map: map ?? null,
                checks: found ?? (old.key === key ? old.checks : null),
                loading: false,
                error: null,
              }));
          })
          .catch((cause: unknown) => {
            if (live)
              setState((old) => ({
                ...old,
                key,
                loading: false,
                error: workbenchErrorMessage(cause),
              }));
          });
      },
      force ? 250 : 0,
    );
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [active, key, workspaceId, stamp, request, withChecks]);
  const current = active && state.key === key;
  return {
    map: current ? state.map : null,
    checks: current ? state.checks : null,
    loading: current && state.loading,
    error: current ? state.error : null,
    reload: () => setRequest((old) => old + 1),
  };
}
