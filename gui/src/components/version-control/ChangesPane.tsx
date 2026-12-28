import {
  memo,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import {
  Button,
  Checkbox,
  ContextMenu,
  EmptyState,
  IconButton,
  Menu,
  MenuGroups,
  MenuItem,
  Notice,
  TextField,
  useContextMenu,
} from "../../ui";
import { Icon } from "../../ui/icons";
import { copyText } from "../../lib/clipboard";
import type {
  ChangedFile,
  ConflictChoice,
  RepositoryView,
  VersionControlAction,
} from "../../lib/versionControlClient";
import { confirmDialog } from "../DialogService";
import DiffView from "./DiffView";
import {
  checkedAgain,
  checkedAll,
  followRenames,
  leftOutBy,
  uncheckedAll,
  uncheckedInside,
  useExcludedFiles,
  withoutCommitted,
  withoutPaths,
  withRenames,
} from "./excludedFiles";
import { FileName, StatusMark } from "./fileRows";
import { formatBytes } from "../../lib/format";

/** Files reads no generated input, though an earlier version could commit one. */
const opensInFiles = (file: ChangedFile) =>
  !file.isDirectory &&
  !file.isSubmodule &&
  file.status !== "deleted" &&
  !file.path.split("/").includes(".pipeline-workbench");

/** The one action list for a changed file: its ⋯ menu and its right-click
 * menu show these items, in this order. */
function ChangedFileMenuItems({
  file,
  busy,
  include,
  canChooseSide,
  onOpen,
  onResolve,
  onIgnore,
  onDiscard,
}: {
  file: ChangedFile;
  busy: boolean;
  /** Whether the next commit takes the file; absent while merging. */
  include?: { checked: boolean; toggle: () => void };
  canChooseSide: boolean;
  onOpen: () => void;
  onResolve: (choice: ConflictChoice) => void;
  onIgnore: () => void;
  onDiscard: () => void;
}) {
  const conflicted = file.status === "conflicted";
  const isNew = file.status === "untracked" || file.status === "added";
  return (
    <MenuGroups
      groups={[
        [
          opensInFiles(file) && (
            <MenuItem onSelect={onOpen}>Open in Files</MenuItem>
          ),
        ],
        [
          include && !file.nestedRepository && (
            <MenuItem checked={include.checked} onSelect={include.toggle}>
              Include in commit
            </MenuItem>
          ),
          conflicted && canChooseSide && (
            <MenuItem disabled={busy} onSelect={() => onResolve("ours")}>
              Keep this branch&rsquo;s version…
            </MenuItem>
          ),
          conflicted && canChooseSide && (
            <MenuItem disabled={busy} onSelect={() => onResolve("theirs")}>
              Keep incoming version…
            </MenuItem>
          ),
          conflicted && (
            <MenuItem disabled={busy} onSelect={() => onResolve("edited")}>
              I fixed this file
            </MenuItem>
          ),
        ],
        [
          <MenuItem onSelect={() => void copyText(file.path, "path")}>
            Copy path
          </MenuItem>,
        ],
        [
          !conflicted && isNew && (
            <MenuItem disabled={busy} onSelect={onIgnore}>
              Add to .gitignore
            </MenuItem>
          ),
        ],
        [
          !conflicted && !file.isSubmodule && (
            <MenuItem danger disabled={busy} onSelect={onDiscard}>
              Discard changes…
            </MenuItem>
          ),
        ],
      ]}
    />
  );
}

function FileActions({
  file,
  disabled,
  items,
}: {
  file: ChangedFile;
  disabled: boolean;
  /** Built when the menu opens, not for every row. */
  items: () => ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  return (
    <>
      <IconButton
        ref={button}
        size="sm"
        className="vc-row-more"
        label={`More actions for ${file.path}`}
        tooltip="More actions"
        aria-haspopup="menu"
        aria-expanded={open}
        disabled={disabled}
        onClick={(event) => {
          event.stopPropagation();
          setOpen(!open);
        }}
      >
        <Icon name="more" className="h-4 w-4" />
      </IconButton>
      <Menu
        open={open}
        onClose={() => setOpen(false)}
        anchorRef={button}
        label={`Actions for ${file.path}`}
      >
        {open && items()}
      </Menu>
    </>
  );
}

function ConflictActions({
  path,
  disabled,
  onResolve,
  canChooseSide,
}: {
  path: string;
  disabled: boolean;
  onResolve: (path: string, choice: ConflictChoice) => void;
  canChooseSide: boolean;
}) {
  return (
    <div className="vc-conflict-actions">
      {canChooseSide && (
        <>
          <Button disabled={disabled} onClick={() => onResolve(path, "ours")}>
            Keep this branch&rsquo;s version
          </Button>
          <Button disabled={disabled} onClick={() => onResolve(path, "theirs")}>
            Keep incoming version
          </Button>
        </>
      )}
      <Button disabled={disabled} onClick={() => onResolve(path, "edited")}>
        I fixed this file
      </Button>
    </div>
  );
}

function IdentityForm({
  disabled,
  onSave,
}: {
  disabled: boolean;
  onSave: (name: string, email: string) => void;
}) {
  const [name, setName] = useState("");
  const [email, setEmail] = useState("");
  return (
    <form
      className="vc-identity"
      onSubmit={(event) => {
        event.preventDefault();
        onSave(name, email);
      }}
    >
      <p>
        Commits record who made them. Add your name and email for this project.
      </p>
      <TextField
        label="Your name"
        autoComplete="name"
        value={name}
        onChange={(event) => setName(event.target.value)}
      />
      <TextField
        label="Your email"
        type="email"
        autoComplete="email"
        value={email}
        onChange={(event) => setEmail(event.target.value)}
      />
      <Button
        type="submit"
        disabled={disabled || !name.trim() || !email.trim()}
      >
        Save
      </Button>
    </form>
  );
}

/** Checking a folder commits everything in it, so it says what that takes in. */
const includeHeld = (held: string[]) =>
  !held.length ||
  confirmDialog(
    `You unchecked ${held.join(", ")}. Git lists a new folder as one item, so including the folder commits what you unchecked too.`,
    { title: "Include this folder?", confirmLabel: "Include folder" },
  );

/** The changed files. Kept apart from the commit box, so typing a summary
 * doesn't redraw thousands of rows. */
const FileList = memo(function FileList({
  files,
  merging,
  busy,
  canChooseSide,
  currentPath,
  leftOut,
  onToggle,
  onSelect,
  onDiscard,
  onIgnore,
  onOpen,
  onResolve,
}: {
  files: ChangedFile[];
  merging: boolean;
  busy: boolean;
  canChooseSide: boolean;
  currentPath: string | undefined;
  leftOut: (file: ChangedFile) => boolean;
  onToggle: (file: ChangedFile) => void;
  onSelect: (path: string) => void;
  onDiscard: (file: ChangedFile) => void;
  onIgnore: (path: string) => void;
  onOpen: (path: string) => void;
  onResolve: (path: string, choice: ConflictChoice) => void;
}) {
  const menu = useContextMenu<ChangedFile>();
  const items = (file: ChangedFile) => (
    <ChangedFileMenuItems
      file={file}
      busy={busy}
      include={
        merging
          ? undefined
          : { checked: !leftOut(file), toggle: () => onToggle(file) }
      }
      canChooseSide={canChooseSide}
      onOpen={() => onOpen(file.path)}
      onResolve={(choice) => onResolve(file.path, choice)}
      onIgnore={() => onIgnore(file.path)}
      onDiscard={() => onDiscard(file)}
    />
  );
  return (
    <>
      <ul className="vc-files">
        {files.map((file) => (
          <li
            key={file.path}
            className={`vc-file${file.path === currentPath ? " is-selected" : ""}`}
            onContextMenu={menu.onContextMenu(file)}
          >
            {!merging && (
              <Checkbox
                label={`Include ${file.path}`}
                hideLabel
                checked={!leftOut(file) && !file.nestedRepository}
                disabled={file.nestedRepository}
                onChange={() => onToggle(file)}
              />
            )}
            <button
              type="button"
              className="vc-file-open"
              aria-current={file.path === currentPath ? "true" : undefined}
              onClick={() => onSelect(file.path)}
              onKeyDown={(event) => menu.onMenuKey(file, event)}
            >
              <StatusMark status={file.status} />
              <FileName path={file.path} />
            </button>
            {file.status !== "conflicted" && (
              <FileActions
                file={file}
                disabled={busy}
                items={() => items(file)}
              />
            )}
          </li>
        ))}
      </ul>
      <ContextMenu
        menu={menu}
        label={`Actions for ${menu.target?.path ?? "this file"}`}
      >
        {menu.target && items(menu.target)}
      </ContextMenu>
    </>
  );
});

export default function ChangesPane({
  workspaceId,
  view,
  busy,
  stamp,
  message,
  onMessage,
  onAct,
  onOpenFile,
}: {
  workspaceId: string;
  view: RepositoryView;
  busy: boolean;
  stamp: unknown;
  /** The commit box, kept for the project so it survives leaving this pane. */
  message: { summary: string; description: string };
  onMessage: (message: { summary: string; description: string }) => void;
  onAct: (action: VersionControlAction) => Promise<boolean>;
  onOpenFile: (path: string) => void;
}) {
  const { files, operation } = view;
  // Unchecked files, so anything newly changed starts out included.
  const [unchecked, setExcluded] = useExcludedFiles(workspaceId);
  const excluded = useMemo(
    () => withRenames(files, unchecked),
    [files, unchecked],
  );
  useEffect(() => {
    if (excluded !== unchecked) setExcluded(excluded);
  }, [excluded, unchecked, setExcluded]);
  // Before paint, so a file renamed elsewhere never shows as checked.
  useLayoutEffect(
    () => followRenames(workspaceId, files),
    [workspaceId, files, unchecked],
  );
  const [selected, setSelected] = useState<string | null>(null);
  const merging = operation !== null;
  const conflicts = files.filter((file) => file.status === "conflicted");
  // A folder with its own repository would commit as a bare link.
  const committable = files.filter((file) => !file.nestedRepository);
  const leftOut = useMemo(() => leftOutBy(excluded), [excluded]);
  const included = merging
    ? files
    : committable.filter((file) => !leftOut(file));
  const current =
    files.find((file) => file.path === selected) ?? files[0] ?? null;

  const heldInCurrent = current ? uncheckedInside(current, excluded) : [];

  const { summary, description } = message;
  const allIncluded = included.length === committable.length;
  const request = useMemo(
    () =>
      current && {
        kind: "working" as const,
        path: current.path,
        oldPath: current.oldPath,
      },
    [current],
  );

  const toggle = useCallback(
    async (file: ChangedFile) => {
      if (!leftOut(file)) setExcluded(new Set(excluded).add(file.path));
      else if (await includeHeld(uncheckedInside(file, excluded)))
        setExcluded(checkedAgain(file, excluded, files));
    },
    [leftOut, excluded, files, setExcluded],
  );
  // Both directions change only the listed rows: a file left out while it is
  // off the list must still be left out when it comes back.
  const toggleAll = async () => {
    if (allIncluded) setExcluded(uncheckedAll(files, excluded));
    else if (
      await includeHeld(
        files.flatMap((file) => uncheckedInside(file, excluded)),
      )
    )
      setExcluded(checkedAll(files, excluded));
  };
  const ignore = useCallback(
    async (path: string) => {
      if (await onAct({ kind: "ignore", path }))
        setExcluded((old) => withoutPaths([path], old));
    },
    [onAct, setExcluded],
  );

  const discard = useCallback(
    async (file: ChangedFile) => {
      const isNew = file.status === "untracked" || file.status === "added";
      const confirmed = await confirmDialog(
        isNew
          ? `Move ${file.path} to the Trash?`
          : file.status === "deleted"
            ? `Bring ${file.path} back from its last commit?`
            : `Discard your changes to ${file.path}? Your current copy goes to the Trash, and the file returns to its last commit.`,
        isNew
          ? {
              title: "Move to Trash?",
              confirmLabel: "Move to Trash",
              destructive: true,
            }
          : file.status === "deleted"
            ? { title: "Restore this file?", confirmLabel: "Restore file" }
            : {
                title: "Discard changes?",
                confirmLabel: "Discard changes",
                destructive: true,
              },
      );
      if (confirmed) await onAct({ kind: "discard", paths: [file.path] });
    },
    [onAct],
  );
  const onToggle = useCallback(
    (file: ChangedFile) => void toggle(file),
    [toggle],
  );
  const onDiscard = useCallback(
    (file: ChangedFile) => void discard(file),
    [discard],
  );
  const onIgnore = useCallback((path: string) => void ignore(path), [ignore]);
  const commit = async () => {
    const done = await onAct({
      kind: "commit",
      paths: included.map((file) => file.path),
      summary,
      description: description.trim() || null,
    });
    if (!done) return;
    onMessage({ summary: "", description: "" });
    // A merge commits every staged file, unchecked or not.
    const taken = merging ? files.filter((file) => file.staged) : included;
    setExcluded((old) => withoutCommitted(taken, old));
  };
  const resolve = useCallback(
    async (path: string, choice: ConflictChoice) => {
      if (choice !== "edited") {
        const version =
          choice === "ours"
            ? "this branch\u2019s version"
            : "the incoming version";
        const confirmed = await confirmDialog(
          `Keep ${version} of ${path}? Your current copy goes to the Trash, with any edits you made to it.`,
          {
            title: "Keep one version?",
            confirmLabel:
              choice === "ours" ? "Keep this version" : "Keep incoming version",
            destructive: true,
          },
        );
        if (!confirmed) return;
      }
      await onAct({ kind: "resolve", path, choice });
    },
    [onAct],
  );
  const onResolve = useCallback(
    (path: string, choice: ConflictChoice) => void resolve(path, choice),
    [resolve],
  );

  if (!files.length && !merging)
    return (
      <>
        <aside className="vc-list" aria-label="Changed files">
          <div className="vc-list-empty">
            <EmptyState
              compact
              title="No changes to commit."
              description="Edits to files in this folder appear here."
            />
          </div>
        </aside>
        <div className="vc-detail" />
      </>
    );

  const unresolved = conflicts.length + view.outsideConflicts;
  const commitLabel = merging
    ? `Commit ${operation}`
    : `Commit ${included.length} ${included.length === 1 ? "file" : "files"}${view.status.branch ? ` to ${view.status.branch}` : ""}`;
  return (
    <>
      <aside className="vc-list" aria-label="Changed files">
        {operation === "rebase" && (
          <Notice tone="warning" className="vc-notice">
            A rebase is unfinished. Finish it from a terminal, or abort it here.
          </Notice>
        )}
        {(view.largeFiles.length > 0 || view.largeFilesCutShort) && (
          <Notice tone="warning" role="status" className="vc-notice vc-held">
            {view.largeFiles.length > 0 && (
              <>
                <p>
                  GitHub refuses files over 100 MB, and large data slows every
                  copy of this repository. Leave these out of Git:
                </p>
                <ul>
                  {view.largeFiles.map((file) => (
                    <li key={file.path}>
                      <span title={file.path}>
                        {file.path} ({formatBytes(file.size)})
                      </span>
                      <Button
                        variant="link"
                        disabled={busy}
                        onClick={() => void ignore(file.path)}
                      >
                        Add to .gitignore
                      </Button>
                    </li>
                  ))}
                </ul>
              </>
            )}
            {view.largeFilesCutShort && (
              <p>
                There are too many new files to check them all. Others may be
                over GitHub&rsquo;s 100 MB limit.
              </p>
            )}
          </Notice>
        )}
        <div className="vc-list-head">
          {!merging && (
            <Checkbox
              label="Include all files"
              hideLabel
              checked={allIncluded && committable.length > 0}
              disabled={!committable.length}
              indeterminate={included.length > 0 && !allIncluded}
              onChange={() => void toggleAll()}
            />
          )}
          <span>
            {files.length}
            {view.filesTruncated ? "+" : ""} changed{" "}
            {files.length === 1 ? "file" : "files"}
          </span>
        </div>
        <FileList
          files={files}
          merging={merging}
          busy={busy}
          canChooseSide={operation !== "rebase"}
          currentPath={current?.path}
          leftOut={leftOut}
          onToggle={onToggle}
          onSelect={setSelected}
          onDiscard={onDiscard}
          onIgnore={onIgnore}
          onOpen={onOpenFile}
          onResolve={onResolve}
        />
        {view.filesTruncated && (
          <p className="vc-list-note">
            Showing the first {files.length.toLocaleString()} changed files. The
            rest appear after you commit these.
          </p>
        )}
        <div className="vc-commit">
          {view.identity ? (
            <>
              <TextField
                label="Commit summary"
                hideLabel
                placeholder="Summary of this change"
                value={summary}
                onChange={(event) =>
                  onMessage({ summary: event.target.value, description })
                }
              />
              <TextField
                multiline
                label="Commit description"
                hideLabel
                placeholder="Description (optional)"
                rows={2}
                value={description}
                onChange={(event) =>
                  onMessage({ summary, description: event.target.value })
                }
              />
              <Button
                variant="primary"
                className="w-full"
                disabled={
                  busy ||
                  !summary.trim() ||
                  (!merging && !included.length) ||
                  unresolved > 0 ||
                  operation === "rebase"
                }
                onClick={() => void commit()}
              >
                {unresolved
                  ? `Resolve ${unresolved} ${unresolved === 1 ? "conflict" : "conflicts"} first`
                  : commitLabel}
              </Button>
            </>
          ) : (
            <IdentityForm
              disabled={busy}
              onSave={(name, email) =>
                void onAct({ kind: "setIdentity", name, email })
              }
            />
          )}
        </div>
      </aside>
      <section className="vc-detail" aria-label="File changes">
        {current && request && (
          <>
            <header className="vc-detail-head">
              <StatusMark status={current.status} />
              <div className="min-w-0 flex-1">
                <h2 title={current.path}>{current.path}</h2>
                {(current.oldPath || current.conflict) && (
                  <p>
                    {current.conflict
                      ? `Conflict: ${current.conflict}`
                      : `Renamed from ${current.oldPath}`}
                  </p>
                )}
              </div>
              {opensInFiles(current) && (
                <Button onClick={() => onOpenFile(current.path)}>
                  Open in Files
                </Button>
              )}
            </header>
            {current.status === "conflicted" && (
              <ConflictActions
                path={current.path}
                disabled={busy}
                onResolve={onResolve}
                canChooseSide={operation !== "rebase"}
              />
            )}
            {!merging && heldInCurrent.length > 0 && (
              <Notice
                tone="warning"
                role="status"
                className="vc-notice vc-held"
              >
                <p>
                  Git lists this new folder as one item, so it stays out of the
                  commit while it holds a file you unchecked. To commit the
                  rest, keep that file out of Git:
                </p>
                <ul>
                  {heldInCurrent.map((path) => (
                    <li key={path}>
                      <span title={path}>{path}</span>
                      <Button
                        variant="link"
                        disabled={busy}
                        onClick={() => void ignore(path)}
                      >
                        Add to .gitignore
                      </Button>
                    </li>
                  ))}
                </ul>
              </Notice>
            )}
            {current.nestedRepository ? (
              <p className="vc-diff-message">
                This folder holds its own Git repository, so it stays out of
                commits here: a commit would save a link to it and none of its
                files. Commit it in its own repository, or add it to .gitignore.
              </p>
            ) : (
              <DiffView
                workspaceId={workspaceId}
                request={request}
                stamp={stamp}
              />
            )}
          </>
        )}
      </section>
    </>
  );
}
