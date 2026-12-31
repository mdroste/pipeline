// Files the researcher unchecked, by project. This outlives the page and the app
// on purpose: Changes unmounts for History, the whole page unmounts when the
// project changes tabs, as Open in Files does, and a commit can wait for days.
// Losing the list would put a file the researcher left out back into the next
// commit.
//
// Paths stay here after they leave the list of changes. A file that disappears
// for a moment, as it can across a branch switch, must come back still unchecked.
// A path goes only once a commit here takes it or it is added to .gitignore.
import { useCallback, useSyncExternalStore } from "react";
import type { ChangedFile } from "../../lib/versionControlClient";

type Unchecked = ReadonlySet<string>;
/** Unchecked rows as the list last showed them: bytes, or null for a folder. */
type LastSeen = Record<string, number | null>;
/** The longest list kept across a restart, in characters. Drafts share the same
 * storage, so one project must not fill it. */
const MAX_STORED = 256 * 1024;
const storageKey = (workspaceId: string) =>
  `pipeline.versionControl.unchecked.${workspaceId}`;
const sizesKey = (workspaceId: string) =>
  `pipeline.versionControl.uncheckedSizes.${workspaceId}`;
const unchecked = new Map<string, Unchecked>();
/** Every row the list last showed, so one that wasn't there is new. */
const listed = new Map<string, ReadonlySet<string>>();
const listeners = new Set<() => void>();

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** The folders above a path. `.` is the whole project folder. */
function foldersAbove(path: string) {
  const folders = ["."];
  for (
    let end = path.indexOf("/");
    end !== -1;
    end = path.indexOf("/", end + 1)
  )
    folders.push(path.slice(0, end));
  return folders;
}

const inside = (path: string, folder: string) =>
  path !== folder && (folder === "." || path.startsWith(`${folder}/`));

/** The unchecked files inside a new folder. Git lists a new folder as one row,
 * so a row that was a file can fold into a folder, and committing the folder
 * would take the file with it. */
export const uncheckedInside = (
  folder: ChangedFile,
  excluded: ReadonlySet<string>,
) =>
  folder.isDirectory
    ? Array.from(excluded).filter((path) => inside(path, folder.path))
    : [];

/** Tests rows against the unchecked paths. A row stays out if it was unchecked,
 * if a folder above it was, or if it's a folder that holds an unchecked file. */
export function leftOutBy(excluded: ReadonlySet<string>) {
  const holding = new Set(Array.from(excluded).flatMap(foldersAbove));
  return (file: ChangedFile) =>
    excluded.has(file.path) ||
    foldersAbove(file.path).some((folder) => excluded.has(folder)) ||
    (file.isDirectory && holding.has(file.path));
}

/** A row's path, and the one it had before a rename Git reports. */
const namesOf = (file: ChangedFile) =>
  file.status === "renamed" && file.oldPath
    ? [file.path, file.oldPath]
    : [file.path];

/** The unchecked paths with an unchecked file's new name beside its old one. The
 * old name stays, in case the rename is taken back. The same set when nothing
 * was renamed. */
export function withRenames(files: ChangedFile[], excluded: Unchecked) {
  const renamed = files.filter((file) => {
    const [path, old] = namesOf(file);
    return old !== undefined && excluded.has(old) && !excluded.has(path);
  });
  return renamed.length
    ? new Set([...excluded, ...renamed.map((file) => file.path)])
    : excluded;
}

const nameOf = (path: string) => path.slice(path.lastIndexOf("/") + 1);
const endingOf = (path: string) => /\.[^./]*$/.exec(path)?.[0] ?? "";

/** The new rows that may be an unchecked file under another name. Git reports a
 * rename made in Finder as one file gone and another added, and comparing their
 * contents would read every new file. So a new file with the old one's name, or its
 * size and ending, counts, and so does any new folder, which may hold it. */
function mayBeRenamed(
  files: ChangedFile[],
  before: ReadonlySet<string> | undefined,
  excluded: Unchecked,
  seen: LastSeen,
) {
  const here = new Set(
    files.filter((file) => file.status !== "deleted").map((file) => file.path),
  );
  // A file that folded into its folder's row is still there.
  const gone = Object.entries(seen).filter(
    ([path]) =>
      excluded.has(path) &&
      ![path, ...foldersAbove(path)].some((row) => here.has(row)),
  );
  const added = files.filter(
    (file) =>
      (file.status === "untracked" || file.status === "added") &&
      !excluded.has(file.path) &&
      !before?.has(file.path),
  );
  const is = (file: ChangedFile, [path, size]: [string, number | null]) =>
    file.isDirectory ||
    nameOf(file.path) === nameOf(path) ||
    (size !== null &&
      file.size === size &&
      endingOf(file.path) === endingOf(path));
  return {
    found: added.filter((file) => gone.some((old) => is(file, old))),
    from: gone
      .filter((old) => added.some((file) => is(file, old)))
      .map(([path]) => path),
  };
}

/** The unchecked paths once a row is checked again. Its unchecked folder gives
 * way to the other rows in that folder, so those stay out. */
export function checkedAgain(
  file: ChangedFile,
  excluded: ReadonlySet<string>,
  files: ChangedFile[],
) {
  const next = new Set(excluded);
  for (const name of namesOf(file)) next.delete(name);
  for (const path of uncheckedInside(file, excluded)) next.delete(path);
  for (const folder of foldersAbove(file.path))
    if (next.delete(folder))
      for (const row of files)
        if (row !== file && inside(row.path, folder)) next.add(row.path);
  return next;
}

/** The unchecked paths once every listed row is unchecked. Paths off the list
 * stay as they were. */
export const uncheckedAll = (
  files: ChangedFile[],
  excluded: ReadonlySet<string>,
): ReadonlySet<string> =>
  new Set([...excluded, ...files.map((file) => file.path)]);

/** The unchecked paths once every listed row is checked: those a listed row
 * covers go, and a file left out while it is off the list stays left out. */
export const checkedAll = (
  files: ChangedFile[],
  excluded: ReadonlySet<string>,
): ReadonlySet<string> =>
  new Set(
    Array.from(excluded).filter(
      (path) =>
        !files.some(
          (file) =>
            namesOf(file).includes(path) ||
            inside(path, file.path) ||
            inside(file.path, path),
        ),
    ),
  );

/** The unchecked paths once a commit has taken `files`. A folder's row takes what
 * the folder holds. */
export const withoutCommitted = (files: ChangedFile[], excluded: Unchecked) =>
  withoutPaths(files.flatMap(namesOf), excluded);

/** The unchecked paths without these, or anything inside them. */
export function withoutPaths(paths: string[], excluded: Unchecked) {
  const gone = new Set(paths);
  return new Set(
    Array.from(excluded).filter(
      (path) =>
        !gone.has(path) &&
        !foldersAbove(path).some((folder) => gone.has(folder)),
    ),
  );
}

/** What to store for these paths. A list over the limit is stored as the folders
 * holding them, which can only leave more files out, never put one back in. */
function stored(paths: Unchecked): string {
  const list = JSON.stringify(Array.from(paths));
  if (list.length <= MAX_STORED) return list;
  const folders = JSON.stringify(
    Array.from(new Set(Array.from(paths, (path) => path.split("/")[0]))),
  );
  return folders.length <= MAX_STORED ? folders : JSON.stringify(["."]);
}

function read(workspaceId: string): Unchecked {
  const known = unchecked.get(workspaceId);
  if (known) return known;
  let saved: unknown = null;
  try {
    saved = JSON.parse(localStorage.getItem(storageKey(workspaceId)) ?? "null");
  } catch {
    /* An unreadable list starts over. */
  }
  const paths = new Set(
    Array.isArray(saved)
      ? saved.filter((path): path is string => typeof path === "string")
      : [],
  );
  unchecked.set(workspaceId, paths);
  return paths;
}

function write(workspaceId: string, paths: Unchecked) {
  unchecked.set(workspaceId, paths);
  try {
    if (paths.size)
      localStorage.setItem(storageKey(workspaceId), stored(paths));
    else localStorage.removeItem(storageKey(workspaceId));
  } catch {
    /* Storage is full. The list still holds until Pipeline closes. */
  }
}

function lastSeen(workspaceId: string): LastSeen {
  try {
    const saved: unknown = JSON.parse(
      localStorage.getItem(sizesKey(workspaceId)) ?? "null",
    );
    return saved && typeof saved === "object" && !Array.isArray(saved)
      ? (saved as LastSeen)
      : {};
  } catch {
    return {};
  }
}

/** Keeps unchecked files out under a new name, from one list to the next. Each file
 * that went is matched once, so a row checked again stays checked. */
export function followRenames(workspaceId: string, files: ChangedFile[]) {
  const seen = lastSeen(workspaceId);
  const before = read(workspaceId);
  const { found, from } = mayBeRenamed(
    files,
    listed.get(workspaceId),
    before,
    seen,
  );
  listed.set(workspaceId, new Set(files.map((file) => file.path)));
  const after = found.length
    ? new Set([...before, ...found.map((file) => file.path)])
    : before;
  // A map, because a file can have any name, `__proto__` included.
  const next = new Map(
    Object.entries(seen).filter(
      ([path]) => after.has(path) && !from.includes(path),
    ),
  );
  for (const file of files)
    if (after.has(file.path) && file.status !== "deleted")
      next.set(file.path, file.isDirectory ? null : (file.size ?? null));
  const saved = JSON.stringify(Object.fromEntries(next));
  try {
    if (saved === "{}" || saved.length > MAX_STORED)
      localStorage.removeItem(sizesKey(workspaceId));
    else localStorage.setItem(sizesKey(workspaceId), saved);
  } catch {
    /* Storage is full. A rename may then come back checked. */
  }
  if (after !== before) {
    write(workspaceId, after);
    listeners.forEach((listener) => listener());
  }
}

/** The unchecked paths, and a way to change them that also works once the page
 * is gone, as when a commit finishes after the researcher left it. */
export function useExcludedFiles(workspaceId: string) {
  const excluded = useSyncExternalStore(subscribe, () => read(workspaceId));
  const setExcluded = useCallback(
    (next: Unchecked | ((current: Unchecked) => Unchecked)) => {
      write(
        workspaceId,
        typeof next === "function" ? next(read(workspaceId)) : next,
      );
      listeners.forEach((listener) => listener());
    },
    [workspaceId],
  );
  return [excluded, setExcluded] as const;
}
