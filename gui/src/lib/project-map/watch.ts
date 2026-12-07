// Standing checks: checks the researcher asked to watch. Each reading of the
// checks is compared with the last one seen, and a check that stops holding
// is kept as a dated change until it is acknowledged. Stored on this computer
// only, as a preference.

import type { MapCheck, ProjectChecks } from "./types";

export interface WatchChange {
  at: string;
  from: MapCheck["status"];
  to: MapCheck["status"];
  detail: string;
}
export interface WatchedCheck {
  since: string;
  last: MapCheck["status"] | null;
  /** Newest first, at most `MAX_CHANGES`. */
  changes: WatchChange[];
  /** When the researcher last looked at its changes. */
  seen: string | null;
}
export type Watched = Record<string, WatchedCheck>;

const MAX_CHANGES = 20;
const key = (workspaceId: string) =>
  `pipeline.project.watched-checks.${workspaceId}`;

export function loadWatched(workspaceId: string): Watched {
  try {
    const value: unknown = JSON.parse(
      localStorage.getItem(key(workspaceId)) ?? "{}",
    );
    if (!value || typeof value !== "object" || Array.isArray(value)) return {};
    const watched: Watched = {};
    for (const [id, item] of Object.entries(value as Record<string, unknown>)) {
      const entry = item as Partial<WatchedCheck>;
      if (typeof entry?.since === "string" && Array.isArray(entry.changes))
        watched[id] = {
          since: entry.since,
          last: entry.last ?? null,
          changes: entry.changes.slice(0, MAX_CHANGES),
          seen: typeof entry.seen === "string" ? entry.seen : null,
        };
    }
    return watched;
  } catch {
    return {};
  }
}

export function saveWatched(workspaceId: string, watched: Watched) {
  try {
    localStorage.setItem(key(workspaceId), JSON.stringify(watched));
  } catch {
    /* Watching is a convenience; a full or blocked store drops it. */
  }
}

export function toggleWatch(
  watched: Watched,
  check: MapCheck,
  now: string,
): Watched {
  const next = { ...watched };
  if (next[check.id]) delete next[check.id];
  else
    next[check.id] = { since: now, last: check.status, changes: [], seen: now };
  return next;
}

const holds = (status: MapCheck["status"] | null) => status === "pass";

/** The watched checks after a new reading; the same object when nothing changed. */
export function observe(watched: Watched, checks: ProjectChecks): Watched {
  let changed = false;
  const next = { ...watched };
  for (const [id, entry] of Object.entries(watched)) {
    const check = checks.checks.find((item) => item.id === id);
    if (!check || check.status === entry.last) continue;
    changed = true;
    const moved =
      entry.last !== null && holds(entry.last) !== holds(check.status);
    next[id] = {
      ...entry,
      last: check.status,
      changes: moved
        ? [
            {
              at: checks.checkedAt,
              from: entry.last!,
              to: check.status,
              detail: check.detail,
            },
            ...entry.changes,
          ].slice(0, MAX_CHANGES)
        : entry.changes,
    };
  }
  return changed ? next : watched;
}

/** Watched checks that stopped holding since they were last looked at. */
export function fallen(watched: Watched, checks: ProjectChecks | null) {
  return Object.entries(watched)
    .map(([id, entry]) => ({
      id,
      entry,
      check: checks?.checks.find((item) => item.id === id),
      change: entry.changes.find(
        (change) =>
          !holds(change.to) &&
          // Readings carry RFC 3339 times and visits ISO times: compare instants.
          (!entry.seen || Date.parse(change.at) > Date.parse(entry.seen)),
      ),
    }))
    .filter((item) => item.change && item.check && !holds(item.check.status));
}

export function markWatchSeen(watched: Watched, now: string): Watched {
  return Object.fromEntries(
    Object.entries(watched).map(([id, entry]) => [id, { ...entry, seen: now }]),
  );
}
