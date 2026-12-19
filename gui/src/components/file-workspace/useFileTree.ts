// The folder tree's listings for FileBrowser. Folders load one at a time and
// the open ones are remembered per adapter. While the tree is on screen, the
// folders it shows are polled for a changed stamp and read again when an
// entry is added, removed or renamed. The tree holds no file contents.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { RefObject } from "react";
import type { FileAdapter, FileListing } from "../../lib/fileWorkspaceClient";
import { listingFromPaths, visibleRows } from "../../lib/fileTree";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { pollFiles } from "./filePolling";

const MAX_POLLED = 64;

function restoredExpanded(id: string): Set<string> {
  try {
    const saved = JSON.parse(
      localStorage.getItem(`pipeline.files.tree.${id}`) ?? "[]",
    );
    return new Set(
      Array.isArray(saved)
        ? saved.filter((p): p is string => typeof p === "string").slice(0, 200)
        : [],
    );
  } catch {
    return new Set();
  }
}

export default function useFileTree(
  adapter: FileAdapter,
  paths: string[],
  root: RefObject<HTMLDivElement | null>,
  setError: (error: string) => void,
) {
  const [listings, setListings] = useState<Record<string, FileListing>>({});
  const latest = useRef(listings);
  latest.current = listings;
  const [expanded, setExpanded] = useState(() => restoredExpanded(adapter.id));
  const expandedRef = useRef(expanded);
  expandedRef.current = expanded;
  const stamps = useRef<Record<string, string | null>>({});
  const fixedPaths = useRef(paths);
  fixedPaths.current = paths;
  const read = useCallback(
    async (directory: string) => {
      const listing = adapter.list
        ? await adapter.list(directory)
        : listingFromPaths(fixedPaths.current, directory);
      if (listing.stamp !== undefined)
        stamps.current[directory] = listing.stamp;
      setListings((old) =>
        JSON.stringify(old[directory]) === JSON.stringify(listing)
          ? old
          : { ...old, [directory]: listing },
      );
      return listing;
    },
    [adapter],
  );
  // Callers build `paths` inline, so only a real change may list folders again,
  // and only a tree built from it depends on it.
  const treeKey = adapter.list ? "" : JSON.stringify(paths);
  const refresh = useCallback(
    async (directories?: string[]) => {
      const wanted = directories ?? Object.keys(latest.current);
      await Promise.all(
        wanted.map((directory) =>
          read(directory).catch(() => {
            // A folder that left the project collapses out of the tree.
            setListings((old) => {
              const next = { ...old };
              delete next[directory];
              return next;
            });
          }),
        ),
      );
    },
    [read],
  );
  useEffect(() => {
    setError("");
    void read("").catch((e) =>
      setError(`Couldn't list this folder. ${workbenchErrorMessage(e)}`),
    );
    for (const directory of expandedRef.current)
      void read(directory).catch(() => undefined);
  }, [read, treeKey]);
  useEffect(() => {
    try {
      localStorage.setItem(
        `pipeline.files.tree.${adapter.id}`,
        JSON.stringify([...expanded]),
      );
    } catch {
      /* The tree layout is optional. */
    }
  }, [expanded, adapter.id]);
  // Folders change their stamp when an entry is added, removed or renamed.
  useEffect(() => {
    const stat = adapter.stat;
    if (!stat || !adapter.list) return;
    let running = false;
    let live = true;
    const check = async (readStamps: NonNullable<FileAdapter["stat"]>) => {
      const element = root.current;
      if (
        running ||
        document.visibilityState === "hidden" ||
        !element ||
        element.closest("[hidden]")
      )
        return;
      // The folders on screen, not every folder listed this session: a
      // collapsed folder is read again when it opens.
      const folders = shownFolders.current
        .filter((folder) => latest.current[folder])
        .slice(0, MAX_POLLED);
      if (!folders.length) return;
      running = true;
      try {
        const result = await readStamps(folders);
        if (!live) return;
        // Older adapters without a verified listing stamp still need the
        // initial reread to close the race with a simultaneous rename.
        const changed = result.filter(
          ({ path, stamp }) => stamps.current[path] !== stamp,
        );
        for (const { path, stamp } of result) stamps.current[path] = stamp;
        if (changed.length) await refresh(changed.map((c) => c.path));
      } catch {
        /* The next check retries. */
      } finally {
        running = false;
      }
    };
    const stop = pollFiles(adapter, check);
    return () => {
      live = false;
      stop();
    };
  }, [adapter, read, refresh]);
  const rows = useMemo(
    () => visibleRows(listings, expanded),
    [listings, expanded],
  );
  const shownFolders = useRef<string[]>([]);
  shownFolders.current = [
    "",
    ...rows
      .filter(
        ({ entry }) => entry.kind === "folder" && expanded.has(entry.path),
      )
      .map(({ entry }) => entry.path),
  ];

  return { listings, latest, expanded, setExpanded, rows, read, refresh };
}
