// The folder tree beside the file tabs. Folders load one at a time, so a project
// of any size opens at once (useFileTree reads, remembers and polls them).
// Adapters without `list` get a tree of their fixed paths. Each change goes through the adapter's owner, and the tree holds no
// file contents. Its one search box finds files by name and opens the first
// match on Enter; FileSearchResults lists matches found inside files. Actions
// on a row live in that row's menu (FileMenuItems), opened by its three-dot
// button, a right-click, or the context-menu key; a search result has the same
// menu, and empty space has one for the top folder. With `onFileDrag`, a file
// row can also be dragged out (fileDrag), for a conversation to pick it up.
import useAgentFileLocks from "../../hooks/useAgentFileLocks";
import {
  memo,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type RefObject,
} from "react";
import type {
  FileAdapter,
  FileListEntry,
  FileSearchResult,
} from "../../lib/fileWorkspaceClient";
import { formatFileSize } from "../../lib/fileKinds";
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
import { isMac, SYSTEM_TRASH } from "../../lib/platform";
import { keepsNativeMenu } from "../../lib/nativeContextMenu";
import { scriptAdapter } from "../../lib/analysisSetup";
import { copyText } from "../../lib/clipboard";
import type { ProjectFileDrag } from "../../lib/appEvents";
import { confirmDialog, notify, promptDialog } from "../DialogService";
import type { FileLocation } from "../../lib/fileLinks";
import {
  ContextMenu,
  EmptyState,
  IconButton,
  Menu,
  MenuGroups,
  MenuItem,
  MenuSeparator,
  Notice,
  isContextMenuKey,
  useContextMenu,
} from "../../ui";
import { Icon } from "../../ui/icons";
import useFileSelection from "./useFileSelection";
import SelectionLockMenu from "./SelectionLockMenu";
import FileIcon from "./FileIcon";
import FileMenuItems from "./FileMenuItems";
import ReportIssueLink from "../ReportIssueLink";
import SearchResults, { LockMark, lockDescription } from "./FileSearchResults";
import useFileTree from "./useFileTree";
import { dragFileOut } from "./fileDrag";
import Tooltip from "../../ui/Tooltip";

/** Names the unsaved drafts a trash would leave without their files. */
function unsavedNote(drafts: string[]) {
  if (!drafts.length) return "";
  const named = drafts.slice(0, 3).join(", ");
  const more = drafts.length > 3 ? ` and ${drafts.length - 3} more` : "";
  return drafts.length === 1
    ? ` ${named} has unsaved changes. Its draft stays open, but the file goes to the ${SYSTEM_TRASH}.`
    : ` ${named}${more} have unsaved changes. Their drafts stay open, but the files go to the ${SYSTEM_TRASH}.`;
}
const MAX_FILTERED = 200;
const MORE_ITEMS =
  "This folder has more than 5,000 items, so only the first 5,000 are listed, folders first. Open the folder on your computer to see the rest.";

/** Memoized: typing in an open file must not re-render every tree row. */
export default memo(function FileBrowser({
  adapter,
  label = "Project files",
  paths,
  activePath,
  onOpen,
  onChanged,
  onMoved,
  onTrashed,
  onAddToDocuments,
  onAskFile,
  onOpenBeside,
  onRunFile,
  onFileDrag,
  searchRef,
}: {
  adapter: FileAdapter;
  label?: string;
  paths: string[];
  activePath?: string;
  onOpen: (location: FileLocation) => void;
  onChanged?: () => void;
  onMoved?: (from: string, to: string) => void;
  onTrashed?: (path: string) => void;
  onAddToDocuments?: (path: string) => Promise<void>;
  onAskFile?: (path: string) => void;
  /** Opens a file in the other pane, splitting the editor if needed. */
  onOpenBeside?: (path: string) => void;
  /** Opens the run setup for a script. */
  onRunFile?: (path: string) => void;
  onFileDrag?: (drag: ProjectFileDrag) => void;
  searchRef?: RefObject<HTMLInputElement | null>;
}) {
  const root = useRef<HTMLDivElement>(null);
  /** Drags a file out of the list, with its name following the pointer. */
  const dragFile = (path: string, event: React.PointerEvent<HTMLElement>) =>
    dragFileOut(path, event, onFileDrag);
  const [filter, setFilter] = useState("");
  const [searching, setSearching] = useState(false);
  const [found, setFound] = useState<FileSearchResult | null>(null);
  const [error, setError] = useState("");
  const { listings, latest, expanded, setExpanded, rows, read, refresh } =
    useFileTree(adapter, paths, root, setError);
  const [dropping, setDropping] = useState(false);
  const [addMenu, setAddMenu] = useState(false);
  const addButton = useRef<HTMLButtonElement>(null);
  /** The row menu's path; "" is the empty space, for the top folder. */
  const scope = adapter.reviewScope;
  const locks = useAgentFileLocks(
    scope && !scope.checkpointId && !scope.revisionId
      ? scope.workspaceId
      : undefined,
  );
  const rowMenu = useContextMenu<string>();
  const focusFrame = useRef(0);
  const filtered = useMemo(() => {
    const query = filter.trim().toLowerCase();
    if (!query) return [];
    const candidates = new Set(paths);
    for (const listing of Object.values(listings))
      for (const entry of listing.entries)
        if (entry.kind === "file") candidates.add(entry.path);
    return [...candidates]
      .filter((path) => path.toLowerCase().includes(query))
      .slice(0, MAX_FILTERED);
  }, [filter, paths, listings]);
  const toggle = (path: string) => {
    const next = new Set(expanded);
    if (next.delete(path)) {
      setExpanded(next);
      return;
    }
    next.add(path);
    setExpanded(next);
    void read(path).catch((e) =>
      setError(`Couldn't open ${path}. ${workbenchErrorMessage(e)}`),
    );
  };
  const workingRoot =
    scope && !scope.checkpointId && !scope.revisionId
      ? adapter.absolutePath?.("")
      : undefined;
  const order = useMemo(() => {
    if (!workingRoot) return [];
    if (filter.trim())
      return [
        ...new Set([
          ...filtered,
          ...(found?.matches.map((match) => match.path) ?? []),
        ]),
      ];
    return rows
      .filter(({ entry }) => entry.kind === "file" || entry.kind === "folder")
      .map(({ entry }) => entry.path);
  }, [workingRoot, filter, filtered, found, rows]);
  const selection = useFileSelection(
    JSON.stringify([adapter.id, scope?.workspaceId, workingRoot]),
    order,
  );
  const { focus: selected, selectOne: setSelected } = selection;
  const focusInTree = rows.some(({ entry }) => entry.path === selected);
  const entryFor = (path: string): FileListEntry | undefined =>
    latest.current[parentFolder(path)]?.entries.find((e) => e.path === path);
  const selectedEntry = selected ? entryFor(selected) : undefined;
  /** The folder new items go in: the selection, or the one holding it. */
  const targetFolder = () =>
    selectedEntry?.kind === "folder"
      ? selectedEntry.path
      : parentFolder(selected);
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
      () => adapter.move!(from, to),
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
          () => adapter.move!(to, from),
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
    [adapter, refresh, onChanged],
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
  }, [adapter.importFiles]);
  // Only the newest search may show its results: editing the box starts over.
  const searchRun = useRef(0);
  const searchContents = async () => {
    const query = filter.trim();
    if (!adapter.search || query.length < 2 || searching) return;
    const run = ++searchRun.current;
    setSearching(true);
    setError("");
    try {
      const result = await adapter.search(query);
      if (run === searchRun.current) setFound(result);
    } catch (e) {
      if (run === searchRun.current)
        setError(`Couldn't search inside files. ${workbenchErrorMessage(e)}`);
    } finally {
      if (run === searchRun.current) setSearching(false);
    }
  };
  const focusRow = (path: string) => {
    focusFrame.current = requestAnimationFrame(() =>
      root.current
        ?.querySelector<HTMLElement>(`[data-path="${CSS.escape(path)}"]`)
        ?.focus(),
    );
  };
  /** Opens the menu for `path` ("" for the top folder); focus returns to `from`. */
  const openRowMenu = (
    path: string,
    from: HTMLElement,
    point: { x: number; y: number } | null,
  ) => {
    // Focus handed back to a row now would close the menu opening here.
    cancelAnimationFrame(focusFrame.current);
    selection.context(path);
    rowMenu.open(path, from, point);
  };
  /** A right-click on a row or result opens that path's menu at the cursor. */
  const rightClick =
    (path: string) => (event: React.MouseEvent<HTMLElement>) => {
      if (event.defaultPrevented) return;
      event.preventDefault();
      openRowMenu(path, event.currentTarget, {
        x: event.clientX,
        y: event.clientY,
      });
    };
  /** Folders inside `path`, and `path` itself, close. */
  const collapseAll = (path: string) =>
    setExpanded(
      (old) =>
        new Set(
          [...old].filter(
            (open) => path && open !== path && !open.startsWith(`${path}/`),
          ),
        ),
    );
  /** Show a file found by name in the tree, and open it. */
  const chooseMatch = (path: string) => {
    setFilter("");
    setFound(null);
    searchRun.current++;
    setSearching(false);
    reveal(path);
    for (let parent = parentFolder(path); parent; parent = parentFolder(parent))
      if (!latest.current[parent]) void read(parent).catch(() => undefined);
    onOpen({ path });
  };
  function modifiedClick(path: string, event: React.MouseEvent<HTMLElement>) {
    if (!workingRoot || !selection.modify(path, event)) return false;
    event.preventDefault();
    event.currentTarget.focus();
    return true;
  }
  function selectionKey(path: string, event: React.KeyboardEvent) {
    if (!workingRoot) return false;
    const toggle = event.ctrlKey || event.metaKey;
    if (toggle && event.key.toLowerCase() === "a") selection.selectAll(path);
    else if (toggle && event.key === " ") selection.modify(path, event);
    else if (event.key === "Escape" && selection.selected.size > 1)
      setSelected(path);
    else return false;
    event.preventDefault();
    event.stopPropagation();
    return true;
  }
  const onRowKey = (
    event: React.KeyboardEvent,
    entry: FileListEntry,
    index: number,
  ) => {
    if (selectionKey(entry.path, event)) return;
    const go = (next: number) => {
      const row = rows[next];
      if (!row) return;
      event.preventDefault();
      if (!workingRoot || !event.shiftKey) setSelected(row.entry.path);
      else selection.modify(row.entry.path, event);
      focusRow(row.entry.path);
    };
    const folder = entry.kind === "folder";
    if (event.key === "ArrowDown") go(index + 1);
    else if (event.key === "ArrowUp") go(index - 1);
    else if (event.key === "Home") go(0);
    else if (event.key === "End") go(rows.length - 1);
    else if (event.key === "ArrowRight" && folder) {
      event.preventDefault();
      if (!expanded.has(entry.path)) toggle(entry.path);
      else go(index + 1);
    } else if (event.key === "ArrowLeft") {
      event.preventDefault();
      if (folder && expanded.has(entry.path)) toggle(entry.path);
      else {
        const parent = parentFolder(entry.path);
        if (parent) {
          setSelected(parent);
          focusRow(parent);
        }
      }
    } else if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      activate(entry);
    } else if (isContextMenuKey(event)) {
      event.preventDefault();
      openRowMenu(entry.path, event.currentTarget as HTMLElement, null);
    } else if (selection.selected.size > 1) {
      return;
    } else if (event.key === "F2" && adapter.move) {
      event.preventDefault();
      setSelected(entry.path);
      void rename(entry.path);
    } else if (
      (event.key === "Delete" ||
        (event.key === "Backspace" && event.metaKey)) &&
      adapter.trash
    ) {
      event.preventDefault();
      setSelected(entry.path);
      void trash(entry.path);
    }
  };
  const activate = (entry: FileListEntry) => {
    setSelected(entry.path);
    if (entry.kind === "folder") toggle(entry.path);
    else if (entry.kind === "file") onOpen({ path: entry.path });
  };
  const menuPath = rowMenu.target;
  const menuKind =
    menuPath === undefined || menuPath === ""
      ? null
      : (entryFor(menuPath)?.kind ?? "file");
  const { direct, folder: lockedFolder } = locks.protection(menuPath ?? "");
  const bulkMenu = Boolean(
    workingRoot &&
    menuPath &&
    selection.selected.has(menuPath) &&
    selection.selected.size > 1,
  );
  const canAdd = adapter.createFile || adapter.createFolder;
  return (
    <div
      ref={root}
      className="file-browser"
      aria-label="Project folder"
      role="region"
      data-dropping={dropping}
      onContextMenu={(event) => {
        // Empty space: actions for the top folder. Rows and results open
        // their own menu first; the search box keeps cut, copy and paste.
        if (event.defaultPrevented || filter.trim()) return;
        if (keepsNativeMenu(event.target, document.getSelection())) return;
        event.preventDefault();
        // Focus goes back to the tree's current row, not the search box.
        const row = event.currentTarget.querySelector<HTMLElement>(
          '[role="treeitem"][tabindex="0"]',
        );
        openRowMenu("", row ?? event.currentTarget, {
          x: event.clientX,
          y: event.clientY,
        });
      }}
    >
      <div className="file-browser-tools">
        <label className="file-search">
          <Icon name="search" className="h-3.5 w-3.5" />
          <input
            ref={searchRef}
            aria-label="Find a file"
            placeholder="Find a file"
            value={filter}
            onChange={(e) => {
              setSelected("");
              setFilter(e.target.value);
              setFound(null);
              searchRun.current++;
              setSearching(false);
            }}
            onKeyDown={(e) => {
              if (e.key === "Escape" && filter) {
                e.stopPropagation();
                setFilter("");
                setFound(null);
                searchRun.current++;
                setSearching(false);
              } else if (e.key === "Enter") {
                if (filtered[0]) chooseMatch(filtered[0]);
                else void searchContents();
              }
            }}
          />
          {!filter && <kbd>{isMac ? "⌘P" : "Ctrl+P"}</kbd>}
        </label>
        {canAdd && (
          <>
            <IconButton
              ref={addButton}
              size="sm"
              label="Add to this folder"
              tooltip={addMenu ? null : "New file, new folder, or add files"}
              tooltipSide="bottom"
              aria-haspopup="menu"
              aria-expanded={addMenu}
              onClick={() => setAddMenu(!addMenu)}
            >
              <Icon name="plus" className="h-4 w-4" />
            </IconButton>
            <Menu
              open={addMenu}
              onClose={() => setAddMenu(false)}
              anchorRef={addButton}
              label="Add to this folder"
            >
              {adapter.createFile && (
                <MenuItem onSelect={() => void createFile()}>New file</MenuItem>
              )}
              {adapter.createFolder && (
                <MenuItem onSelect={() => void createFolder()}>
                  New folder
                </MenuItem>
              )}
              {adapter.importFiles && (
                <>
                  <MenuSeparator />
                  <MenuItem onSelect={() => void addFiles()}>
                    Add files
                  </MenuItem>
                </>
              )}
            </Menu>
          </>
        )}
      </div>
      {error && (
        <Notice
          tone="error"
          role="alert"
          className="file-pane-notice"
          onDismiss={() => setError("")}
        >
          {error}
          <ReportIssueLink />
        </Notice>
      )}
      {filter.trim() ? (
        <div className="file-browser-list">
          <ul aria-label="Matching files">
            {filtered.map((path) => {
              const status = lockDescription(locks.protection(path));
              return (
                <li key={path}>
                  <Tooltip label={path}>
                    <button
                      className="file-match"
                      aria-label={path}
                      aria-description={status}
                      aria-pressed={
                        workingRoot ? selection.selected.has(path) : undefined
                      }
                      onClick={(e) => {
                        if (!modifiedClick(path, e)) chooseMatch(path);
                      }}
                      onPointerDown={(event) => dragFile(path, event)}
                      onContextMenu={rightClick(path)}
                      onKeyDown={(event) => {
                        if (
                          selectionKey(path, event) ||
                          !isContextMenuKey(event)
                        )
                          return;
                        event.preventDefault();
                        openRowMenu(path, event.currentTarget, null);
                      }}
                    >
                      <FileIcon name={path} />
                      <span className="file-browser-name">
                        {baseName(path)}
                      </span>
                      <LockMark description={status} />
                      <span className="file-match-folder">
                        {parentFolder(path)}
                      </span>
                    </button>
                  </Tooltip>
                </li>
              );
            })}
          </ul>
          {!filtered.length && (
            <div className="file-status">
              <EmptyState compact title="No file names match." />
            </div>
          )}
          {adapter.search && (
            <button
              className="file-browser-search"
              disabled={searching || filter.trim().length < 2}
              onClick={() => void searchContents()}
            >
              {searching ? "Searching…" : "Search inside files"}
            </button>
          )}
          {found && (
            <SearchResults
              result={found}
              protection={locks.protection}
              selected={workingRoot ? selection.selected : undefined}
              onModifiedClick={modifiedClick}
              onSelectionKey={selectionKey}
              onOpen={({ path, line }) => {
                setSelected(path);
                onOpen({ path, line });
              }}
              onMenu={openRowMenu}
            />
          )}
        </div>
      ) : (
        <ul
          role="tree"
          aria-multiselectable={workingRoot ? true : undefined}
          aria-description={
            workingRoot
              ? (isMac ? "Command-click" : "Ctrl-click") +
                " to toggle files and folders. Shift-click to select a range."
              : undefined
          }
          aria-label={label}
          className="file-browser-tree"
        >
          {rows.map(({ entry, depth }, index) => {
            const folder = entry.kind === "folder";
            const open = expanded.has(entry.path);
            const current = focusInTree ? selected === entry.path : index === 0;
            return (
              <li
                key={entry.path}
                role="treeitem"
                aria-level={depth + 1}
                aria-expanded={folder ? open : undefined}
                aria-selected={
                  workingRoot && entry.kind !== "link"
                    ? selection.selected.has(entry.path)
                    : selected === entry.path
                }
                data-path={entry.path}
                data-active={activePath === entry.path}
                data-ignored={entry.ignored}
                tabIndex={current ? 0 : -1}
                title={
                  entry.kind === "link"
                    ? `${entry.path} · link, not followed`
                    : entry.kind === "file" && entry.size
                      ? `${entry.path} · ${formatFileSize(entry.size)}`
                      : entry.path
                }
                style={{ paddingLeft: 4 + depth * 14 }}
                onClick={(e) => {
                  if (!modifiedClick(entry.path, e)) activate(entry);
                }}
                onPointerDown={
                  entry.kind === "file"
                    ? (event) => dragFile(entry.path, event)
                    : undefined
                }
                onContextMenu={rightClick(entry.path)}
                onKeyDown={(event) => onRowKey(event, entry, index)}
              >
                <span
                  aria-hidden="true"
                  className="file-browser-mark"
                  data-open={folder && open}
                >
                  {folder && (
                    <Icon name="chevron-right" className="h-3.5 w-3.5" />
                  )}
                </span>
                {folder ? (
                  <span className="file-icon" data-type="folder">
                    <Icon name="folder" className="h-4 w-4" />
                  </span>
                ) : entry.kind === "file" ? (
                  <FileIcon name={entry.name} />
                ) : (
                  <span className="file-icon">
                    <Icon name="link" className="h-4 w-4" />
                  </span>
                )}
                <span className="file-browser-name">{entry.name}</span>
                <LockMark
                  description={lockDescription(locks.protection(entry.path))}
                />
                {folder && open && listings[entry.path]?.truncated && (
                  <span className="file-browser-note" title={MORE_ITEMS}>
                    First 5,000 items
                  </span>
                )}
                {
                  // Keyboard and screen reader users reach this menu with the
                  // context-menu key, so the row keeps its one tab stop.
                  <button
                    type="button"
                    aria-hidden="true"
                    tabIndex={-1}
                    className="file-browser-row-menu"
                    data-open={menuPath === entry.path}
                    onClick={(event) => {
                      event.stopPropagation();
                      const row = event.currentTarget.closest("li");
                      if (row) openRowMenu(entry.path, row, null);
                    }}
                  >
                    <Icon name="more" className="h-4 w-4" />
                  </button>
                }
              </li>
            );
          })}
        </ul>
      )}
      {selection.selected.size > 1 && (
        <p className="file-status" role="status">
          {selection.selected.size} selected
        </p>
      )}
      {!filter.trim() && listings[""]?.truncated && (
        <p className="file-status">{MORE_ITEMS}</p>
      )}
      {!filter.trim() && listings[""] && !rows.length && (
        <div className="file-status">
          <EmptyState compact title="This folder is empty." />
        </div>
      )}
      <ContextMenu
        menu={rowMenu}
        label={
          bulkMenu
            ? `Actions for ${selection.selected.size} selected items`
            : menuPath
              ? `Actions for ${baseName(menuPath)}`
              : "Project folder"
        }
      >
        {bulkMenu && workingRoot && (
          <SelectionLockMenu
            locks={locks}
            selected={selection.selected}
            root={workingRoot}
            onError={setError}
          />
        )}
        {!bulkMenu && menuPath !== undefined && menuKind && (
          <FileMenuItems
            adapter={adapter}
            path={menuPath}
            kind={menuKind}
            onError={setError}
            actions={{
              open: () =>
                filter.trim()
                  ? chooseMatch(menuPath)
                  : onOpen({ path: menuPath }),
              openBeside: onOpenBeside && (() => onOpenBeside(menuPath)),
              ask: onAskFile && (() => onAskFile(menuPath)),
              addToDocuments:
                onAddToDocuments &&
                (() =>
                  void onAddToDocuments(menuPath).catch((e) =>
                    setError(
                      `Couldn't add ${baseName(menuPath)} to Documents. ${workbenchErrorMessage(e)}`,
                    ),
                  )),
              run:
                onRunFile && scriptAdapter(menuPath)
                  ? () => onRunFile(menuPath)
                  : undefined,
              newFile: adapter.createFile && (() => void createFile()),
              newFolder: adapter.createFolder && (() => void createFolder()),
              addFiles: adapter.importFiles && (() => void addFiles()),
              collapse: expanded.has(menuPath)
                ? () => collapseAll(menuPath)
                : undefined,
              ...((menuKind === "file" || menuKind === "folder") && {
                rename: adapter.move && (() => void rename(menuPath)),
                move: adapter.move && (() => void moveTo(menuPath)),
                trash: adapter.trash && (() => void trash(menuPath)),
              }),
            }}
          />
        )}
        {!bulkMenu &&
          menuPath &&
          (menuKind === "file" || menuKind === "folder") &&
          locks.paths && (
            <MenuItem
              icon={<Icon name="lock" className="h-4 w-4" />}
              disabled={Boolean(lockedFolder && !direct)}
              description={
                direct && lockedFolder
                  ? "Still protected by folder · " + lockedFolder
                  : undefined
              }
              onSelect={() => {
                setError("");
                void locks
                  .set(direct ?? menuPath, !direct)
                  .catch((e) =>
                    setError(
                      `Couldn't change the lock. ${workbenchErrorMessage(e)}`,
                    ),
                  );
              }}
            >
              {direct
                ? lockedFolder
                  ? "Remove direct lock"
                  : "Unlock for assistants"
                : lockedFolder
                  ? "Locked by " + lockedFolder
                  : "Lock for assistants"}
            </MenuItem>
          )}
        {menuPath && locks.error && (
          <MenuItem
            onSelect={() => {
              setError("");
              locks.reload();
            }}
          >
            Retry loading assistant locks
          </MenuItem>
        )}
        {menuPath === "" && (
          <MenuGroups
            groups={[
              [
                adapter.createFile && (
                  <MenuItem onSelect={() => void createFile()}>
                    New file…
                  </MenuItem>
                ),
                adapter.createFolder && (
                  <MenuItem onSelect={() => void createFolder()}>
                    New folder…
                  </MenuItem>
                ),
                adapter.importFiles && (
                  <MenuItem onSelect={() => void addFiles()}>
                    Add files…
                  </MenuItem>
                ),
              ],
              [
                <MenuItem onSelect={() => void refresh()}>Refresh</MenuItem>,
                expanded.size > 0 && (
                  <MenuItem onSelect={() => setExpanded(new Set())}>
                    Collapse all
                  </MenuItem>
                ),
              ],
              [
                adapter.absolutePath && (
                  <MenuItem
                    onSelect={() =>
                      void copyText(adapter.absolutePath!(""), "folder path")
                    }
                  >
                    Copy folder path
                  </MenuItem>
                ),
              ],
            ]}
          />
        )}
      </ContextMenu>
    </div>
  );
});
