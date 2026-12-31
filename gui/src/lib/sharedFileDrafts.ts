/** One draft per adapter scope and path, shared by Files and Write. Saved captures
 * and isolated edit copies have different adapter IDs and never share a draft. */
import { movedPath } from "./fileTree";
export interface SharedFileDraft {
  file: { path: string; hash: string; text: string };
  draft: string;
}
type Listener = (value: SharedFileDraft, origin?: object) => void;
type MoveListener = (from: string, to: string) => void;
const listeners = new Map<string, Set<Listener>>();
const moveListeners = new Map<string, Set<MoveListener>>();
const published = new Map<string, SharedFileDraft>();
const unpersisted = new Map<string, SharedFileDraft>();
export const fileDraftKey = (adapterId: string, path: string) =>
  `pipeline.files.draft.${adapterId}.${path}`;
export const projectFileScope = (
  workspaceId: string,
  checkpoint?: string | null,
) => `workspace:${workspaceId}:${checkpoint || "working"}`;

/** Include drafts retained only in memory after storage filled up. */
export function listFileDraftPaths(adapterId: string): string[] {
  const prefix = fileDraftKey(adapterId, "");
  const keys = new Set(unpersisted.keys());
  for (let i = 0; i < localStorage.length; i++) {
    const key = localStorage.key(i);
    if (key) keys.add(key);
  }
  return [...keys].flatMap((key) => {
    if (!key.startsWith(prefix)) return [];
    const path = key.slice(prefix.length);
    // Scope metadata disambiguates prefixes when present. Older/corrupt draft
    // envelopes still count for destructive-operation warnings; opening validates them.
    try {
      const value =
        unpersisted.get(key) ?? JSON.parse(localStorage.getItem(key) ?? "null");
      return (typeof value?.file?.path === "string" &&
        value.file.path !== path) ||
        (typeof value?.draft === "string" && value.draft === value?.file?.text)
        ? []
        : [path];
    } catch {
      return [path];
    }
  });
}

export function removeFileDraft(adapterId: string, path: string) {
  const key = fileDraftKey(adapterId, path);
  localStorage.removeItem(key);
  unpersisted.delete(key);
  published.delete(key);
}

/** A vanished file can still have an unsaved draft. Check descendants too,
 * before changing the disk and again before committing the move. */
export function checkDraftDestination(adapterId: string, to: string) {
  const conflict = listFileDraftPaths(adapterId).find(
    (path) => movedPath(path, to, "") !== null,
  );
  if (conflict)
    throw new Error(
      `${conflict} has its own unsaved draft. Save it or choose another name.`,
    );
}

/** Keep every original until all replacements are safely written. Other editors
 * then hear of the move, or they would write the draft back under its old name. */
export function moveFileDrafts(adapterId: string, from: string, to: string) {
  if (from === to) return;
  checkDraftDestination(adapterId, to);
  const copies: Array<{ path: string; target: string }> = [];
  try {
    for (const path of listFileDraftPaths(adapterId)) {
      const target = movedPath(path, from, to);
      if (!target) continue;
      const key = fileDraftKey(adapterId, path);
      let retained;
      try {
        retained =
          unpersisted.get(key) ??
          JSON.parse(localStorage.getItem(key) ?? "null");
      } catch {
        continue;
      }
      if (retained?.file?.path !== path) continue;
      localStorage.setItem(
        fileDraftKey(adapterId, target),
        JSON.stringify({
          ...retained,
          file: { ...retained.file, path: target },
        }),
      );
      copies.push({ path, target });
    }
  } catch (e) {
    for (const { target } of copies)
      localStorage.removeItem(fileDraftKey(adapterId, target));
    throw e;
  }
  for (const { path, target } of copies) {
    const key = fileDraftKey(adapterId, target);
    unpersisted.delete(key);
    published.delete(key);
    removeFileDraft(adapterId, path);
  }
  for (const listener of moveListeners.get(adapterId) ?? []) listener(from, to);
}
/** A corrupt or incomplete envelope reads as no draft. Opening the file
 * replaces it, and a build reports it as unreadable. */
export function readFileDraft(
  adapterId: string,
  path: string,
): SharedFileDraft | null {
  const key = fileDraftKey(adapterId, path);
  let value;
  try {
    value =
      unpersisted.get(key) ?? JSON.parse(localStorage.getItem(key) ?? "null");
  } catch {
    return null;
  }
  return value &&
    value.draft !== value.file?.text &&
    value.file?.path === path &&
    typeof value.file.hash === "string" &&
    typeof value.file.text === "string" &&
    typeof value.draft === "string"
    ? value
    : null;
}
/** Share immediately without serializing or touching browser storage. The
 * pending value is also available to an editor opened before the debounce. */
export function publishFileDraft(
  adapterId: string,
  value: SharedFileDraft,
  origin?: object,
) {
  const key = fileDraftKey(adapterId, value.file.path);
  unpersisted.set(key, value);
  const previous = published.get(key);
  if (
    previous?.draft === value.draft &&
    previous.file.hash === value.file.hash &&
    previous.file.text === value.file.text
  )
    return;
  published.set(key, value);
  if (published.size > 64) published.delete(published.keys().next().value!);
  for (const listener of listeners.get(adapterId) ?? [])
    listener(value, origin);
}

/** Called by the debounce, save/discard, and close/quit flush paths. */
export function writeFileDraft(
  adapterId: string,
  value: SharedFileDraft,
  origin?: object,
) {
  const key = fileDraftKey(adapterId, value.file.path);
  publishFileDraft(adapterId, value, origin);
  persist(key, value);
}

function persist(key: string, value: SharedFileDraft) {
  // A subscriber or a later edit can supersede the value being flushed.
  if (unpersisted.get(key) !== value) return;
  try {
    if (value.draft === value.file.text) localStorage.removeItem(key);
    else localStorage.setItem(key, JSON.stringify(value));
    if (unpersisted.get(key) === value) unpersisted.delete(key);
  } catch (error) {
    if (value.draft !== value.file.text) throw error;
  }
}

/** Retry even after the last editor for a path has unmounted. */
export function retainFileDrafts(): string[] {
  for (const [key, value] of [...unpersisted]) {
    try {
      persist(key, value);
    } catch {
      // Keep trying the other paths when one draft is too large.
    }
  }
  return [...unpersisted.values()].flatMap(({ file, draft }) =>
    draft === file.text ? [] : [file.path],
  );
}
function subscribe<T>(to: Map<string, Set<T>>, adapterId: string, listener: T) {
  const set = to.get(adapterId) ?? new Set<T>();
  to.set(adapterId, set);
  set.add(listener);
  return () => {
    set.delete(listener);
    if (!set.size) to.delete(adapterId);
  };
}
export const subscribeFileDrafts = (adapterId: string, listener: Listener) =>
  subscribe(listeners, adapterId, listener);
/** Hears of a renamed or moved file or folder, once its drafts have moved. */
export const subscribeFileMoves = (adapterId: string, listener: MoveListener) =>
  subscribe(moveListeners, adapterId, listener);
