// The project's Git page: a bar for the branch and remote, then Changes and
// History over a shared list-and-detail layout. Every change happens because the
// researcher chose it here; see workbench::project::version_control.
import { useCallback, useEffect, useRef, useState } from "react";
import { openExternal } from "../../lib/externalLinks";
import {
  Button,
  IconButton,
  Menu,
  MenuGroups,
  MenuItem,
  MenuLabel,
  MenuSeparator,
  Notice,
  PaneToolbar,
  SegmentedControl,
  Sheet,
  Spinner,
  Tooltip,
} from "../../ui";
import { dateTimeLabel, relativeTime } from "../../lib/time";
import { Icon } from "../../ui/icons";
import { appEvents } from "../../lib/appEvents";
import { plural } from "../../lib/format";
import {
  pullRequestUrl,
  remoteAddress,
  remoteLabel,
  remoteSummary,
} from "../../lib/repositoryClient";
import {
  versionControlClient,
  type RepositoryView,
  type VersionControlAction,
} from "../../lib/versionControlClient";
import { workspaceFileAdapter } from "../../lib/fileWorkspaceClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { confirmDialog, notify, promptDialog } from "../DialogService";
import {
  unsavedDraftPaths,
  unsavedManuscriptPaths,
} from "../file-workspace/useFileBuffers";
import ChangesPane from "./ChangesPane";
import RemoteDestinations from "./RemoteDestinations";
import GitHubCollaboration from "./GitHubCollaboration";
import GitProblem from "./GitProblem";
import type { ProjectHome } from "../../lib/projectClient";
import HistoryPane from "./HistoryPane";
import { ConnectRemote, RepositorySetup } from "./RepositorySetup";
import {
  isNewestRequest,
  NETWORK,
  nextRequest,
  readSession,
  usePageSession,
  type NetworkKind,
} from "./pageSession";
import "./versionControl.css";

/** Picks up edits made elsewhere while the page is open. */
const REFRESH_MS = 15_000;

/** The unsaved drafts an action would pass over: Git reads and replaces the saved
 * files, so it never sees a draft, and a draft may no longer match afterwards. */
function draftsIn(action: VersionControlAction, drafts: string[]) {
  // A row can be a new folder, or `.` for the whole project folder.
  const under = (row: string, draft: string) =>
    row === "." || draft === row || draft.startsWith(`${row}/`);
  switch (action.kind) {
    case "commit":
    case "discard":
      return drafts.filter((draft) =>
        action.paths.some((row) => under(row, draft)),
      );
    case "resolve":
      return drafts.filter((draft) => under(action.path, draft));
    case "pull":
    case "switchBranch":
    case "abortOperation":
      return drafts;
    default:
      return [];
  }
}

function BranchMenu({
  view,
  busy,
  note,
  onAct,
}: {
  view: RepositoryView;
  busy: boolean;
  note?: string;
  onAct: (action: VersionControlAction) => Promise<boolean>;
}) {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const { branch } = view.status;
  const others = view.branches.filter((branch) => !branch.current);
  const create = async () => {
    const name = await promptDialog(
      "Your current files come with you to the new branch.",
      { title: "New branch", label: "Branch name", confirmLabel: "Create" },
    );
    if (name?.trim()) await onAct({ kind: "createBranch", name });
  };
  const change = async (name: string) => {
    const leaving =
      view.status.branch !== null ||
      (await confirmDialog(
        "You aren’t on a branch, so any commits made here will be hard to find after you switch. To keep them, choose New branch first.",
        { title: `Switch to “${name}”?`, confirmLabel: "Switch branch" },
      ));
    if (leaving) await onAct({ kind: "switchBranch", name });
  };
  return (
    <>
      <Button
        ref={button}
        variant="quiet"
        size="sm"
        className="vc-branch"
        aria-label={branch ? `Branch: ${branch}` : undefined}
        tooltip={note}
        tooltipSide="bottom"
        aria-haspopup="menu"
        aria-expanded={open}
        disabled={busy}
        onClick={() => setOpen(!open)}
      >
        <Icon name="branch" />
        <span className="truncate text-ink">{branch ?? "No branch"}</span>
        <Icon name="chevron-down" />
      </Button>
      <Menu
        open={open}
        onClose={() => setOpen(false)}
        anchorRef={button}
        label="Branches"
        align="start"
        width={280}
      >
        <MenuItem onSelect={() => void create()}>New branch…</MenuItem>
        {others.length > 0 && <MenuSeparator />}
        {others.length > 0 && <MenuLabel>Switch to</MenuLabel>}
        <div className="vc-branch-list">
          {others.map((branch) => (
            <MenuItem
              key={branch.name}
              onSelect={() => void change(branch.name)}
            >
              {branch.name}
            </MenuItem>
          ))}
        </div>
      </Menu>
    </>
  );
}

function checkedLabel(fetchedAt: string | null) {
  if (!fetchedAt) return "Not checked yet";
  const when = relativeTime(fetchedAt);
  return when ? `Checked ${when}` : "";
}

function MoreMenu({
  view,
  busy,
  onAct,
  onRemote,
  onRemotes,
  onPullRequests,
}: {
  view: RepositoryView;
  busy: boolean;
  onAct: (action: VersionControlAction) => Promise<boolean>;
  /** Adds a remote or changes the address of the current one. */
  onRemote: () => void;
  /** Opens the choice of where this branch goes. */
  onRemotes: () => void;
  onPullRequests: () => void;
}) {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const { remote } = view.status;
  const undo = async () => {
    const confirmed = await confirmDialog(
      "Your files stay as they are, and the changes return to your list.",
      { title: "Undo the last commit?", confirmLabel: "Undo commit" },
    );
    if (confirmed) await onAct({ kind: "undoCommit" });
  };
  return (
    <>
      <IconButton
        ref={button}
        size="sm"
        label="More actions"
        tooltipSide="bottom"
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        <Icon name="more" />
      </IconButton>
      <Menu
        open={open}
        onClose={() => setOpen(false)}
        anchorRef={button}
        label="More actions"
      >
        <MenuGroups
          groups={[
            [
              remote && (
                <MenuItem
                  disabled={busy}
                  onSelect={() => void onAct({ kind: "fetch" })}
                >
                  Check {remoteLabel(remote)} for updates
                </MenuItem>
              ),
              remote?.webUrl && (
                <MenuItem
                  onSelect={() => void openExternal(remote.webUrl as string)}
                >
                  Open on {remoteLabel(remote)}
                </MenuItem>
              ),
              remote?.provider === "github" && (
                <MenuItem onSelect={onPullRequests}>
                  Pull requests and checks…
                </MenuItem>
              ),
            ],
            [
              (remote || view.status.destinationNeeded) && (
                <MenuItem onSelect={onRemotes}>Remotes…</MenuItem>
              ),
              <MenuItem onSelect={onRemote}>
                {remote
                  ? "Change remote…"
                  : view.status.destinationNeeded
                    ? "Add remote…"
                    : "Connect remote…"}
              </MenuItem>,
            ],
            [
              view.canUndoCommit && (
                <MenuItem disabled={busy} onSelect={() => void undo()}>
                  Undo last commit…
                </MenuItem>
              ),
            ],
          ]}
        />
      </Menu>
    </>
  );
}

/** A push, pull or fetch in progress, with Stop. */
function NetworkProgress({
  running,
  onCancel,
}: {
  running: NetworkKind;
  onCancel: () => void;
}) {
  return (
    <>
      <Spinner inline label={`${NETWORK[running]}…`} />
      <Button onClick={onCancel}>Stop</Button>
    </>
  );
}

function SyncButton({
  view,
  running,
  busy,
  onAct,
  onCancel,
  onConnect,
  onChoose,
}: {
  view: RepositoryView;
  running: NetworkKind | null;
  busy: boolean;
  onAct: (action: VersionControlAction) => Promise<boolean>;
  onCancel: () => void;
  onConnect: () => void;
  /** Opens the choice of where this branch goes. */
  onChoose: () => void;
}) {
  const { status } = view;
  if (running) return <NetworkProgress running={running} onCancel={onCancel} />;
  // Pipeline never picks one of several remotes: it could be the public one.
  if (status.destinationNeeded)
    return (
      <>
        {!status.branch && (
          <span className="vc-checked">Switch to a branch first</span>
        )}
        <Button variant="primary" disabled={!status.branch} onClick={onChoose}>
          Choose remote
        </Button>
      </>
    );
  if (!status.remote)
    return (
      <Button variant="primary" onClick={onConnect}>
        Connect remote
      </Button>
    );
  const blocked = busy || view.operation !== null;
  const why = view.operation
    ? `Finish the ${view.operation} first`
    : !status.branch
      ? "Switch to a branch first"
      : null;
  const reason = why && <span className="vc-checked">{why}</span>;
  if (status.upstream === null)
    return (
      <>
        {reason}
        <Button
          variant="primary"
          disabled={blocked || !status.head || !status.branch}
          onClick={() => void onAct({ kind: "push" })}
        >
          Publish branch
        </Button>
      </>
    );
  if (status.behind)
    return (
      <>
        {reason}
        <Button
          variant="primary"
          disabled={blocked}
          onClick={() => void onAct({ kind: "pull" })}
        >
          Pull {status.behind}
        </Button>
      </>
    );
  if (status.ahead)
    return (
      <>
        {reason}
        <Button
          variant="primary"
          disabled={blocked}
          onClick={() => void onAct({ kind: "push" })}
        >
          Push {status.ahead}
        </Button>
      </>
    );
  return (
    <Button disabled={busy} onClick={() => void onAct({ kind: "fetch" })}>
      Check for updates
    </Button>
  );
}

function OperationBanner({
  view,
  busy,
  onAct,
}: {
  view: RepositoryView;
  busy: boolean;
  onAct: (action: VersionControlAction) => Promise<boolean>;
}) {
  const listed = view.files.filter(
    (file) => file.status === "conflicted",
  ).length;
  const conflicts = listed + view.outsideConflicts;
  const abort = async () => {
    const confirmed = await confirmDialog(
      `Stop this ${view.operation}? Your files return to how they were before it started. Conflicts you resolved and changes you staged since then are undone.`,
      {
        title: `Abort the ${view.operation}?`,
        confirmLabel: `Abort ${view.operation}`,
        destructive: true,
      },
    );
    if (confirmed) await onAct({ kind: "abortOperation" });
  };
  return (
    <Notice
      tone="warning"
      role="status"
      className="vc-notice"
      action={
        <Button size="sm" disabled={busy} onClick={() => void abort()}>
          Abort
        </Button>
      }
    >
      <p>
        {view.outsideConflicts
          ? `${plural(view.outsideConflicts, "conflicted file is", "conflicted files are")} outside this project’s folder. Resolve ${view.outsideConflicts === 1 ? "it" : "them"} from a terminal, then commit here.`
          : conflicts
            ? `${plural(conflicts, "file needs", "files need")} a decision: choose which version to keep. Then commit to finish.`
            : `All conflicts are resolved. Commit to finish the ${view.operation}.`}
      </p>
    </Notice>
  );
}

export default function VersionControl({
  workspaceId,
  active,
  onAttachFolder,
  onFilesChanged,
  data,
  view: controlledView,
  onViewChange,
}: {
  data?: ProjectHome;
  view?: "changes" | "history";
  onViewChange?: (view: "changes" | "history") => void;
  workspaceId: string;
  active: boolean;
  onAttachFolder: () => void;
  /** Called after an action that may have rewritten files in the folder. */
  onFilesChanged: () => void;
}) {
  const [session, update] = usePageSession(workspaceId);
  const { state, stamp, message, actionError, actionErrorCode, busy, running } =
    session;
  // A failed action stays on screen until the next action; a failed refresh
  // clears on the next good one.
  const [loadError, setLoadError] = useState("");
  const error = actionError || loadError;
  const [localView, setLocalView] = useState<"changes" | "history">("changes");
  const view = controlledView ?? localView;
  const setView = useCallback(
    (next: "changes" | "history") => {
      setLocalView(next);
      onViewChange?.(next);
    },
    [onViewChange],
  );
  const [connecting, setConnecting] = useState(false);
  const [remotesOpen, setRemotesOpen] = useState(false);
  const [pullRequestsOpen, setPullRequestsOpen] = useState(false);
  const setMessage = useCallback(
    (next: { summary: string; description: string }) =>
      update({ message: next }),
    [update],
  );

  const load = useCallback(async () => {
    if (readSession(workspaceId).busy) return;
    const request = nextRequest(workspaceId);
    try {
      const next = await versionControlClient.state(workspaceId);
      if (!isNewestRequest(workspaceId, request)) return;
      update((current) => ({ state: next, stamp: current.stamp + 1 }));
      setLoadError("");
    } catch (cause) {
      if (isNewestRequest(workspaceId, request))
        setLoadError(workbenchErrorMessage(cause));
    }
  }, [workspaceId, update]);

  // Offers Git's merge message, and takes it back if the merge is abandoned.
  const merged = state?.state === "ready" ? (state.operationMessage ?? "") : "";
  useEffect(() => {
    if (merged === readSession(workspaceId).offered) return;
    update(({ offered: previous, message: current }) => ({
      offered: merged,
      message:
        merged && !current.summary
          ? { ...current, summary: merged }
          : !merged && current.summary === previous
            ? { ...current, summary: "" }
            : current,
    }));
  }, [merged, workspaceId, update]);

  useEffect(() => {
    if (!active) return;
    void load();
    const timer = window.setInterval(() => {
      if (document.visibilityState === "visible") void load();
    }, REFRESH_MS);
    const onFocus = () => void load();
    window.addEventListener("focus", onFocus);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener("focus", onFocus);
    };
  }, [active, load]);

  const act = useCallback(
    async (action: VersionControlAction) => {
      const drafts = draftsIn(action, [
        ...new Set([
          ...unsavedDraftPaths(workspaceFileAdapter({ workspaceId }).id),
          ...unsavedManuscriptPaths(workspaceId),
        ]),
      ]);
      if (
        drafts.length &&
        !(await confirmDialog(
          `Git will use the saved files. Your unsaved drafts of ${drafts.join(", ")} will stay open.`,
          { title: "Use the saved files?", confirmLabel: "Use saved files" },
        ))
      )
        return false;
      nextRequest(workspaceId);
      update({
        busy: true,
        actionError: "",
        actionErrorCode: "",
        running: action.kind in NETWORK ? (action.kind as NetworkKind) : null,
      });
      try {
        const result = await versionControlClient.act(workspaceId, action);
        update((current) => ({
          state: result.state,
          stamp: current.stamp + 1,
        }));
        if (result.undoneMessage !== null) {
          const [summary, ...rest] = result.undoneMessage.split("\n");
          update(({ message: current }) => ({
            message:
              current.summary.trim() || current.description.trim()
                ? current
                : { summary, description: rest.join("\n").trim() },
          }));
          setView("changes");
        }
        if (result.notice) notify(result.notice, "info");
        if (
          [
            "clone",
            "pull",
            "switchBranch",
            "discard",
            "abortOperation",
            "resolve",
          ].includes(action.kind)
        )
          onFilesChanged();
        return true;
      } catch (cause) {
        const { code } = (cause ?? {}) as { code?: unknown };
        update({
          actionError: workbenchErrorMessage(cause),
          actionErrorCode: typeof code === "string" ? code : "",
        });
        return false;
      } finally {
        update({ busy: false, running: null });
      }
    },
    [workspaceId, update, onFilesChanged, setView],
  );

  const openFile = useCallback(
    (path: string) =>
      appEvents.emit("open-file", { workspaceId, location: { path } }),
    [workspaceId],
  );

  const problem = error ? (
    <GitProblem
      message={error}
      code={actionError ? actionErrorCode : ""}
      remote={state?.state === "ready" ? state.status.remote : null}
      busy={busy}
      onAct={act}
    />
  ) : null;

  if (!state)
    return (
      <div className="vc-page">
        {problem ?? (
          <div className="vc-diff-message">
            <Spinner label="Loading changes…" />
          </div>
        )}
      </div>
    );

  if (state.state !== "ready")
    return (
      <div className="vc-page">
        {problem}
        <RepositorySetup
          onCancel={() => void versionControlClient.cancel(workspaceId)}
          state={state}
          busy={busy}
          onAct={act}
          onAttachFolder={onAttachFolder}
        />
      </div>
    );

  const { status } = state;
  const { remote, branch } = status;
  // History shows which commits are pushed and where branches point, so a
  // push, fetch, new branch or new remote reloads it too, not only a commit.
  const historyStamp = [
    status.head,
    status.branch,
    status.upstream,
    status.ahead,
    status.fetchedAt,
    remote?.name,
  ].join("|");
  const changeCount = state.files.length;
  const folderNote = state.folderPrefix
    ? "Showing only this project’s folder in the repository"
    : undefined;
  const stop = () => void versionControlClient.cancel(workspaceId);
  const pullRequest =
    branch && status.upstream && !["main", "master"].includes(branch)
      ? pullRequestUrl(remote, branch)
      : null;
  return (
    <div className="vc-page">
      <PaneToolbar>
        <BranchMenu
          view={state}
          busy={busy}
          // The remote carries the note when there is one.
          note={remote ? undefined : folderNote}
          onAct={act}
        />
        {remote && (
          <Tooltip
            side="bottom"
            label={
              <>
                <span className="block break-all">{remoteAddress(remote)}</span>
                {folderNote}
              </>
            }
          >
            <span className="vc-remote" tabIndex={0}>
              {remoteSummary(remote)}
              {status.pushRemote &&
                `, pushes to ${status.pushRemote.host ? remoteSummary(status.pushRemote) : "another address"}`}
            </span>
          </Tooltip>
        )}
        {status.destinationNeeded && (
          <span className="vc-remote">No remote chosen</span>
        )}
        <span className="flex-1" />
        {remote && status.upstream && !running && (
          <span
            className="vc-checked vc-fetched"
            title={dateTimeLabel(status.fetchedAt) || undefined}
          >
            {checkedLabel(status.fetchedAt)}
          </span>
        )}
        {pullRequest && (
          <Button onClick={() => void openExternal(pullRequest)}>
            Open pull request
          </Button>
        )}
        <SyncButton
          view={state}
          running={running}
          busy={busy}
          onAct={act}
          onCancel={stop}
          onConnect={() => setConnecting(true)}
          onChoose={() => setRemotesOpen(true)}
        />
        <MoreMenu
          view={state}
          busy={busy}
          onAct={act}
          onRemote={() => setConnecting(true)}
          onRemotes={() => setRemotesOpen(true)}
          onPullRequests={() => setPullRequestsOpen(true)}
        />
      </PaneToolbar>
      {/* A remote panel covers this part of the page, so it shows the problem. */}
      {!connecting && !remotesOpen && problem}
      {state.operation && (
        <OperationBanner view={state} busy={busy} onAct={act} />
      )}
      {!controlledView && (
        <PaneToolbar>
          <SegmentedControl
            label="Changes view"
            value={view}
            onChange={setView}
            options={[
              {
                value: "changes",
                label: changeCount
                  ? `Your changes (${changeCount})`
                  : "Your changes",
              },
              { value: "history", label: "History" },
            ]}
          />
        </PaneToolbar>
      )}
      <div className="vc-split">
        {view === "changes" ? (
          <ChangesPane
            workspaceId={workspaceId}
            view={state}
            busy={busy}
            stamp={stamp}
            message={message}
            onMessage={setMessage}
            onAct={act}
            onOpenFile={openFile}
          />
        ) : (
          <HistoryPane
            workspaceId={workspaceId}
            remote={remote}
            stamp={historyStamp}
          />
        )}
      </div>
      {remote?.provider === "github" && (
        <GitHubCollaboration
          key={`${workspaceId}/${remote.owner}/${remote.repo}`}
          workspaceId={workspaceId}
          head={status.head}
          data={data}
          open={pullRequestsOpen}
          onClose={() => setPullRequestsOpen(false)}
          onRefresh={onFilesChanged}
        />
      )}
      <RemoteDestinations
        // Each branch has its own remote, so its form starts over.
        key={`${branch ?? ""}/${remote?.name ?? "local"}`}
        workspaceId={workspaceId}
        view={state}
        busy={busy}
        open={remotesOpen}
        onClose={() => setRemotesOpen(false)}
        onAct={act}
        onAdd={() => setConnecting(true)}
        status={
          !connecting && (
            <>
              {problem}
              {running && (
                <div className="flex items-center gap-2 px-4 pt-3">
                  <NetworkProgress running={running} onCancel={stop} />
                </div>
              )}
            </>
          )
        }
      />
      {/* Last, so it opens over Remotes, where Add remote… opens it too. */}
      <Sheet
        open={connecting}
        onClose={() => setConnecting(false)}
        title={
          remote
            ? "Change remote"
            : status.destinationNeeded
              ? "Add remote"
              : "Connect remote"
        }
        width={420}
      >
        {problem}
        <ConnectRemote
          remote={remote}
          another={status.destinationNeeded}
          busy={busy}
          onAct={act}
          onDone={() => setConnecting(false)}
        />
      </Sheet>
    </div>
  );
}
