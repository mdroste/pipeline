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

// Only pending work owns a promise. Completed readings have one bounded
// cache per part. Visible views retain their own state across evictions.
class Readings<T> {
  pending = new Map<string, { stamp: unknown; value: Promise<T> }>();
  recent = new Map<
    string,
    { at: number; stamp: unknown; value: T; cost: number }
  >();
  clear() {
    this.pending.clear();
    this.recent.clear();
  }
  get(key: string) {
    const item = this.recent.get(key);
    if (item) {
      this.recent.delete(key);
      this.recent.set(key, item);
    }
    return item;
  }
  keep(key: string, value: T, stamp?: unknown, size?: number) {
    const cost =
      (size ?? JSON.stringify(value).length) +
      key.length +
      (typeof stamp === "string" ? stamp.length : 0);
    this.recent.delete(key);
    // Four million serialized UTF-16 code units per part. This measures
    // encoded size, not the JS engine's internal object overhead.
    if (cost > 4_000_000) return;
    let total = cost;
    for (const item of this.recent.values()) total += item.cost;
    for (const [name, item] of this.recent) {
      if (total <= 4_000_000 && this.recent.size < 16) break;
      this.recent.delete(name);
      total -= item.cost;
    }
    this.recent.set(key, {
      at: size === undefined ? -Infinity : Date.now(),
      stamp,
      value,
      cost,
    });
  }

  read(
    key: string,
    force: boolean,
    stamp: unknown,
    live: () => boolean,
    read: () => Promise<T>,
    save: (value: T) => number,
  ) {
    const current = this.pending.get(key);
    const recent = this.get(key);
    if (
      !force &&
      !current &&
      recent &&
      Object.is(recent.stamp, stamp) &&
      Date.now() - recent.at < FRESH_MS
    )
      return Promise.resolve(recent.value);
    let request = current;
    if (force || !request || !Object.is(request.stamp, stamp)) {
      if (recent) recent.at = -Infinity;
      request = { stamp, value: read() };
      this.pending.set(key, request);
    }
    const flight = request;
    return flight.value
      .then((value) => {
        if (live() && value && this.pending.get(key) === flight) {
          this.pending.delete(key);
          this.keep(key, value, stamp, save(value));
        }
        return value;
      })
      .finally(() => {
        // All subscribers have had a chance to publish, even if the first left.
        if (this.pending.get(key) === flight) this.pending.delete(key);
      });
  }
}
const maps = new Readings<ProjectMap>();
const checks = new Readings<ProjectChecks>();

/** Forget every held reading. Tests start from nothing. */
export function resetProjectMaps() {
  maps.clear();
  checks.clear();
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
  if (!maps.get(key) && root) {
    const stored = storedReading(workspaceId, root);
    if (stored.map) maps.keep(key, stored.map);
    if (stored.checks && !checks.get(key)) checks.keep(key, stored.checks);
  }
  const map = maps.get(key)?.value ?? null;
  return {
    key,
    map,
    checks: checks.get(key)?.value ?? null,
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
        maps
          .read(
            key,
            force === "asked",
            stamp,
            () => live,
            () =>
              output
                ? projectMapClient.read(workspaceId, output)
                : projectMapClient.read(workspaceId),
            (map) =>
              root && !output
                ? storeReading(workspaceId, root, { map })
                : JSON.stringify(map).length,
          )
          .then(
            (map) => settle({ map: map ?? null, settled: true }),
            (cause: unknown) => settle({ settled: true }, cause),
          );
        if (withChecks)
          checks
            .read(
              key,
              force === "asked",
              stamp,
              () => live,
              () => projectMapClient.checks(workspaceId),
              (checks) =>
                root && !output
                  ? storeReading(workspaceId, root, { checks })
                  : JSON.stringify(checks).length,
            )
            .then(
              (found) => settle(found ? { checks: found } : {}),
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
