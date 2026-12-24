import type { FileEntry } from "../projectClient";

// ---- Visits ---------------------------------------------------------------

export type FileSnapshot = Record<string, string>;
export interface Visit {
  /** When the previous visit ended; null on the first visit to a project. */
  since: string | null;
  /** The folder as it was when the previous visit ended. */
  baseline: FileSnapshot | null;
}
const SNAPSHOT_LIMIT = 3000;
const visitKey = (workspaceId: string) =>
  `pipeline.project.visit.${workspaceId}`;

export function snapshotFiles(
  files: FileEntry[] | null | undefined,
): FileSnapshot | null {
  if (!files || files.length > SNAPSHOT_LIMIT) return null;
  return Object.fromEntries(
    files
      .filter((file) => file.hash)
      .map((file) => [file.path, file.hash!.slice(0, 12)]),
  );
}
export function diffFiles(baseline: FileSnapshot, current: FileSnapshot) {
  const changed: string[] = [];
  const added: string[] = [];
  for (const [path, hash] of Object.entries(current)) {
    if (!(path in baseline)) added.push(path);
    else if (baseline[path] !== hash) changed.push(path);
  }
  const removed = Object.keys(baseline).filter((path) => !(path in current));
  return { changed, added, removed };
}

const seenKey = (workspaceId: string) => `pipeline.project.seen.${workspaceId}`;
/** Explicit acknowledgment owns this baseline; returning never marks work read. */
export function readActivitySince(
  workspaceId: string,
  now: Date,
  files: FileEntry[] | null | undefined,
): Visit {
  try {
    const value = JSON.parse(
      localStorage.getItem(seenKey(workspaceId)) ?? "null",
    );
    if (
      value &&
      typeof value.since === "string" &&
      Number.isFinite(Date.parse(value.since))
    ) {
      const baseline =
        value.baseline && typeof value.baseline === "object"
          ? value.baseline
          : snapshotFiles(files);
      if (!value.baseline && baseline)
        localStorage.setItem(
          seenKey(workspaceId),
          JSON.stringify({ since: value.since, baseline }),
        );
      return {
        since: value.since,
        baseline,
      };
    }
    // Carry forward the old visit baseline once, without starting another visit.
    const old = JSON.parse(
      localStorage.getItem(visitKey(workspaceId)) ?? "null",
    );
    const initial =
      old?.version === 1 && old.lastActive
        ? {
            since: old.since ?? old.lastActive,
            baseline: old.baseline ?? old.latest ?? snapshotFiles(files),
          }
        : { since: now.toISOString(), baseline: snapshotFiles(files) };
    localStorage.setItem(seenKey(workspaceId), JSON.stringify(initial));
    return initial;
  } catch {
    return { since: null, baseline: null };
  }
}
export function markActivitySeen(
  workspaceId: string,
  now: Date,
  files: FileEntry[] | null | undefined,
): Visit {
  const visit = { since: now.toISOString(), baseline: snapshotFiles(files) };
  localStorage.setItem(seenKey(workspaceId), JSON.stringify(visit));
  return visit;
}
