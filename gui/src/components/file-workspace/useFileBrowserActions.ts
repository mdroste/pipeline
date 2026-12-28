import { checkDraftDestination } from "../../lib/sharedFileDrafts";
import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type Dispatch,
  type RefObject,
  type SetStateAction,
} from "react";
import type { FileAdapter, FileListEntry } from "../../lib/fileWorkspaceClient";
import { onFileDrop } from "../../lib/fileDrop";
import {
  baseName,
  invalidEntryName,
  joinPath,
  movedPath,
  parentFolder,
} from "../../lib/fileTree";
import { unsavedDraftPaths } from "./useFileBuffers";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { SYSTEM_TRASH } from "../../lib/platform";
import { confirmDialog, notify, promptDialog } from "../DialogService";
import type { FileLocation } from "../../lib/fileLinks";

/** Names the unsaved drafts a trash would leave without their files. */
function unsavedNote(drafts: string[]) {
  if (!drafts.length) return "";
  const named = drafts.slice(0, 3).join(", ");
  const more = drafts.length > 3 ? ` and ${drafts.length - 3} more` : "";
  return drafts.length === 1
    ? ` ${named} has unsaved changes. Its draft stays open, but the file goes to the ${SYSTEM_TRASH}.`
    : ` ${named}${more} have unsaved changes. Their drafts stay open, but the files go to the ${SYSTEM_TRASH}.`;
}

/** What the file list can do to a project's files: make, rename, move and trash
 *  them, and add files chosen or dropped from the computer. */
export function useFileBrowserActions({
  adapter,
  root,
  selected,
  setSelected,
  setExpanded,
  targetFolder,
  entryFor,
  refresh,
  setError,
  onOpen,
  onChanged,
  onMoved,
  onTrashed,
}: {
  adapter: FileAdapter;
  /** The list on screen, which takes files dropped on it. */
  root: RefObject<HTMLDivElement | null>;
  selected: string;
  setSelected: (path: string) => void;
  setExpanded: Dispatch<SetStateAction<Set<string>>>;
  /** The folder new items go in. */
  targetFolder: () => string;
  entryFor: (path: string) => FileListEntry | undefined;
  /** Reads these folders again. */
  refresh: (folders: string[]) => Promise<void>;
  setError: (error: string) => void;
  onOpen: (location: FileLocation) => void;
  onChanged?: () => void;
  onMoved?: (from: string, to: string) => void;
  onTrashed?: (path: string) => void;
}) {
  const [dropping, setDropping] = useState(false);
  /** Runs one change; a failure reads "Couldn't <what>. <reason>". */
  const run = async (
    action: () => Promise<void>,
    folders: string[],
    what: string,
  ) => {
    setError("");
    try {
      await action();
      await refresh([...new Set(folders)]);
      onChanged?.();
      return true;
    } catch (e) {
      setError(`Couldn't ${what}. ${workbenchErrorMessage(e)}`);
      return false;
    }
  };
  const named = async (message: string, initial = "") => {
    const value = await promptDialog(message, {
      defaultValue: initial,
    });
    if (value === null) return null;
    const problem = invalidEntryName(value);
    if (problem) {
      setError(problem);
      return null;
    }
    setError("");
    return value.trim();
  };
  const reveal = (path: string) => {
    const folder = parentFolder(path);
    setExpanded((old) => {
      const next = new Set(old);
      for (let parent = folder; parent; parent = parentFolder(parent))
        next.add(parent);
      return next;
    });
    setSelected(path);
  };
  const createFile = async () => {
    const folder = targetFolder();
    const name = await named(
      folder ? `New file in ${folder}` : "New file in this project",
    );
    if (!name) return;
    const path = joinPath(folder, name);
    if (
      await run(() => adapter.createFile!(path), [folder], "create the file")
    ) {
      reveal(path);
      onOpen({ path });
    }
  };
  const createFolder = async () => {
    const folder = targetFolder();
    const name = await named(
      folder ? `New folder in ${folder}` : "New folder in this project",
    );
    if (!name) return;
    const path = joinPath(folder, name);
    if (
      await run(
        () => adapter.createFolder!(path),
        [folder],
        "create the folder",
      )
    )
      reveal(path);
  };
  const move = async (from: string, to: string) => {
    const moved = await run(
      () => {
        checkDraftDestination(adapter.id, to);
        return adapter.move!(from, to);
      },
      [parentFolder(from), parentFolder(to)],
      `move ${baseName(from)}`,
    );
    if (!moved) return;
    onMoved?.(from, to);
    reveal(to);
    notify(`Moved to ${to}`, "info", {
      label: "Undo",
      run: () => {
        void run(
          () => {
            checkDraftDestination(adapter.id, from);
            return adapter.move!(to, from);
          },
          [parentFolder(from), parentFolder(to)],
          "undo the move",
        ).then((undone) => {
          if (undone) {
            onMoved?.(to, from);
            reveal(from);
          }
        });
      },
    });
  };
  const rename = async (path = selected) => {
    const name = await named(`Rename ${path}`, baseName(path));
    if (name && name !== baseName(path))
      await move(path, joinPath(parentFolder(path), name));
  };
  const moveTo = async (path = selected) => {
    const target = await promptDialog(
      `Move ${baseName(path)} to folder (blank for the project's top folder)`,
      { defaultValue: parentFolder(path) },
    );
    if (target === null) return;
    const folder = target.trim().replace(/^\/+|\/+$/g, "");
    const to = joinPath(folder, baseName(path));
    if (to !== path) await move(path, to);
  };
  const trash = async (path = selected) => {
    const folder = entryFor(path)?.kind === "folder";
    const drafts = unsavedDraftPaths(adapter.id).filter(
      (draft) => movedPath(draft, path, "") !== null,
    );
    const confirmed = await confirmDialog(
      `Move ${path} to the ${SYSTEM_TRASH}?${folder ? " Everything inside it goes too." : ""}${unsavedNote(drafts)}`,
      {
        title: `Move “${baseName(path)}” to the ${SYSTEM_TRASH}?`,
        confirmLabel: `Move to ${SYSTEM_TRASH}`,
        destructive: true,
      },
    );
    if (!confirmed) return;
    if (
      await run(
        () => adapter.trash!(path),
        [parentFolder(path)],
        `move ${baseName(path)} to the ${SYSTEM_TRASH}`,
      )
    ) {
      setSelected("");
      onTrashed?.(path);
    }
  };
  const importInto = useCallback(
    async (folder: string, sources: string[]) => {
      if (!adapter.importFiles || !sources.length) return;
      setError("");
      try {
        await adapter.importFiles(folder, sources);
        await refresh([folder]);
        onChanged?.();
      } catch (e) {
        setError(`Couldn't add the files. ${workbenchErrorMessage(e)}`);
      }
    },
    [adapter, refresh, onChanged, setError],
  );
  const addFiles = async () => {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const chosen = await open({ multiple: true, directory: false });
    if (!chosen) return;
    await importInto(targetFolder(), Array.isArray(chosen) ? chosen : [chosen]);
  };
  const importRef = useRef(importInto);
  importRef.current = importInto;
  const folderRef = useRef(targetFolder);
  folderRef.current = targetFolder;
  useEffect(() => {
    if (!adapter.importFiles) return;
    let disposed = false;
    let stop: (() => void) | null = null;
    const inside = (x: number, y: number) => {
      const element = root.current;
      const hit = document.elementFromPoint?.(x, y);
      return Boolean(element && hit && element.contains(hit));
    };
    void onFileDrop((event) => {
      if (event.type === "leave") setDropping(false);
      else if (event.type === "over") setDropping(inside(event.x, event.y));
      else {
        setDropping(false);
        if (inside(event.x, event.y))
          void importRef.current(folderRef.current(), event.paths);
      }
    }).then((unsubscribe) => {
      if (disposed) unsubscribe();
      else stop = unsubscribe;
    });
    return () => {
      disposed = true;
      stop?.();
    };
  }, [adapter.importFiles, root]);
  return {
    dropping,
    reveal,
    createFile,
    createFolder,
    rename,
    moveTo,
    trash,
    addFiles,
  };
}
