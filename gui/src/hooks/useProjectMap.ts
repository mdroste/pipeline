import { useEffect, useRef, useState } from "react";
import { useProjectEnvironment } from "../lib/projectEnvironment";
import { projectMapClient } from "../lib/project-map/client";
import {
  forgetStoredReadings,
  storeReading,
  storedReading,
} from "../lib/project-map/lastReading";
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
/**
 * The last reading that arrived for each folder. A view that opens again shows
 * it at once and reads the folder behind it, instead of starting empty. After
 * the app starts, the reading kept on this computer stands in for it.
 */
const lastMaps = new Map<string, ProjectMap>();
const lastChecks = new Map<string, ProjectChecks>();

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
  lastMaps.clear();
  lastChecks.clear();
  forgetStoredReadings();
}

export interface ProjectMapState {
  map: ProjectMap | null;
  checks: ProjectChecks | null;
  /** A reading of the map, or of the checks asked for, is under way. */
  loading: boolean;
  /**
   * No map has arrived for this folder yet. A view that lays itself out by the
   * map waits on this rather than drawing the layout for a folder without one.
   */
  pending: boolean;
  error: string | null;
  /** Read the folder again now. */
  reload: () => void;
}

interface Reading {
  key: string;
  map: ProjectMap | null;
  checks: ProjectChecks | null;
  loading: boolean;
  /** A map reading arrived or failed for this key. */
  settled: boolean;
  error: string | null;
}

/** What a view opening on `key` starts from: the last reading, if any. */
function remembered(key: string, workspaceId: string, root: string): Reading {
  if (!lastMaps.has(key) && root) {
    const stored = storedReading(workspaceId, root);
    if (stored.map) lastMaps.set(key, stored.map);
    if (stored.checks && !lastChecks.has(key))
      lastChecks.set(key, stored.checks);
  }
  const map = lastMaps.get(key) ?? null;
  return {
    key,
    map,
    checks: lastChecks.get(key) ?? null,
    loading: false,
    settled: map !== null,
    error: null,
  };
}

/**
 * The project's map, read from its folder. `stamp` is a key that changes when
 * the project's files or records change; the map is read again when it does.
 * Checks are read only by the views that show them, and the map does not wait
 * for them.
 */
export default function useProjectMap({
  workspaceId,
  root,
  enabled,
  stamp,
  withChecks = false,
  output,
}: {
  workspaceId: string;
  root: string | null;
  enabled: boolean;
  stamp: unknown;
  withChecks?: boolean;
  output?: string;
}): ProjectMapState {
  // A sample project supplies its own status and has no folder to read.
  const { signals: sample } = useProjectEnvironment();
  const key = JSON.stringify([workspaceId, root, output ?? ""]);
  const [state, setState] = useState<Reading>(() =>
    remembered(key, workspaceId, output ? "" : (root ?? "")),
  );
  const [request, setRequest] = useState(0);
  const seen = useRef({ stamp, request, key: "" });
  const active = enabled && Boolean(root) && !sample;
  useEffect(() => {
    if (!active) return;
    const start = () =>
      remembered(key, workspaceId, output ? "" : (root ?? ""));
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
        : { ...start(), loading: true },
    );
    // A change to the project's records arrives in bursts; read once after it.
    const timer = setTimeout(
      () => {
        let waiting = withChecks ? 2 : 1;
        let failure: string | null = null;
        const settle = (patch: Partial<Reading>, cause?: unknown) => {
          if (!live) return;
          waiting -= 1;
          if (cause !== undefined) failure ??= workbenchErrorMessage(cause);
          const loading = waiting > 0;
          const error = failure;
          setState((old) => ({
            ...(old.key === key ? old : start()),
            ...patch,
            key,
            loading,
            error,
          }));
        };
        shared(maps, key, force, stamp, () =>
          output
            ? projectMapClient.read(workspaceId, output)
            : projectMapClient.read(workspaceId),
        ).then(
          (map) => {
            if (map) {
              lastMaps.set(key, map);
              if (root && !output) storeReading(workspaceId, root, { map });
            }
            settle({ map: map ?? null, settled: true });
          },
          (cause: unknown) => settle({ settled: true }, cause),
        );
        if (withChecks)
          shared(checks, workspaceId, force, stamp, () =>
            projectMapClient.checks(workspaceId),
          ).then(
            (found) => {
              if (found) {
                lastChecks.set(key, found);
                if (root) storeReading(workspaceId, root, { checks: found });
              }
              settle(found ? { checks: found } : {});
            },
            (cause: unknown) => settle({}, cause),
          );
      },
      force ? 250 : 0,
    );
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [active, key, workspaceId, root, stamp, request, withChecks, output]);
  const current = active && state.key === key;
  const error = current ? state.error : null;
  return {
    map: current ? state.map : null,
    checks: current ? state.checks : null,
    loading: current && state.loading,
    pending: active && !(current && state.settled),
    error,
    reload: () => setRequest((old) => old + 1),
  };
}
