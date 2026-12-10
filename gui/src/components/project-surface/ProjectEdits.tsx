import WorkspaceMenu from "../WorkspaceMenu";
import { MenuGroups, MenuItem, MenuSeparator } from "../../ui/Menu";
import { ContextMenu, useContextMenu } from "../../ui/ContextMenu";
import { copyText } from "../../lib/clipboard";
import { displayPath } from "../../lib/displayPath";
import SourceDiff from "../file-workspace/SourceDiff";
import HighlightedCode from "../file-workspace/HighlightedCode";
import { fileLanguage } from "../../lib/fileLanguages";
import ResearchTablePreview from "../ResearchTablePreview";
import { useEffect, useMemo, useRef, useState } from "react";
import {
  changedPaths,
  projectClient,
  type Application,
  type Checkpoint,
  type ProjectRecord,
  type SnapshotPreview,
} from "../../lib/projectClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { lineDiff } from "../../lib/diff";
import { confirmDialog } from "../DialogService";
import EditUpToDate, { externalChangePath } from "./EditUpToDate";
import {
  Card,
  button,
  formatDate,
  input,
  isOpenTask,
  linkButton,
  muted,
  notice,
  primaryButton,
  type SurfaceApi,
} from "./shared";

interface Props extends SurfaceApi {
  selectedCheckpointId?: string;
  /** Bumped on every request to open an edit, so asking for the same edit again re-selects it. */
  selectedCheckpointRequest?: number;
  onConversation: (text: string, checkpoint?: string) => Promise<void>;
}

const EDIT_STATES: Record<string, string> = {
  isolated: "In progress",
  review: "Ready to review",
  applied: "Accepted",
  accepted: "Accepted",
  rejected: "Discarded",
  imported: "From the sender's computer; nothing changed here",
};
const editState = (state: string) =>
  EDIT_STATES[state] ?? state.replaceAll("_", " ");

function ChangePreview({
  workspaceId,
  record,
  path,
  canAccept,
  onError,
  onRefused,
  onAccepted,
}: {
  workspaceId: string;
  record: ProjectRecord<Checkpoint>;
  path: string;
  canAccept: boolean;
  onError: (message: string) => void;
  /** Hears why an acceptance was refused; the diff shows the reason too. */
  onRefused: (cause: unknown) => void;
  onAccepted: () => Promise<void>;
}) {
  const checkpoint = record.body;
  // Every project refresh delivers a new checkpoint object, so the preview
  // reloads only when this file's snapshots change. The previous diff stays
  // on screen meanwhile, keeping hunk choices and the scroll position.
  const baseHash = checkpoint.base[path]?.hash;
  const proposedHash = checkpoint.proposed[path]?.hash;
  const [loaded, setLoaded] = useState<{
    path: string;
    sides: [SnapshotPreview | null, SnapshotPreview | null];
  } | null>(null);
  useEffect(() => {
    let disposed = false;
    void Promise.all(
      [baseHash, proposedHash].map((hash) =>
        hash ? projectClient.preview(workspaceId, hash) : Promise.resolve(null),
      ),
    )
      .then((result) => {
        if (!disposed)
          setLoaded({
            path,
            sides: result as [SnapshotPreview | null, SnapshotPreview | null],
          });
      })
      .catch((error) => {
        if (!disposed) onError(workbenchErrorMessage(error));
      });
    return () => {
      disposed = true;
    };
  }, [baseHash, proposedHash, onError, path, workspaceId]);
  const sides = loaded?.path === path ? loaded.sides : null;
  // A diff still on screen from an earlier capture is not what would be saved.
  const current =
    sides?.[0]?.hash === baseHash && sides?.[1]?.hash === proposedHash;
  const diff = useMemo(
    () =>
      sides && sides.every((side) => side === null || side.text !== null)
        ? lineDiff(sides[0]?.text ?? "", sides[1]?.text ?? "")
        : null,
    [sides],
  );
  if (!sides) return <p className={`p-4 ${muted}`}>Loading changes…</p>;
  return (
    <div className="max-h-[32rem] overflow-auto rounded-md border border-gray-200 p-3 dark:border-neutral-800">
      <h4 className="mb-3 font-mono text-xs">{path}</h4>
      {diff ? (
        <SourceDiff
          key={path}
          before={sides[0]?.text ?? ""}
          after={sides[1]?.text ?? ""}
          path={path}
          onAccept={
            canAccept &&
            current &&
            sides[0]?.text != null &&
            sides[1]?.text != null
              ? async (content) => {
                  try {
                    await projectClient.mutate(workspaceId, {
                      action: "acceptChanges",
                      checkpointId: record.id,
                      path,
                      content,
                      expectedRevision: record.revision,
                    });
                  } catch (cause) {
                    onRefused(cause);
                    throw cause;
                  }
                  await onAccepted();
                }
              : undefined
          }
        />
      ) : (
        <div className="grid grid-cols-2 gap-3">
          {sides.map((side, i) => (
            <div key={i}>
              <h5 className="mb-2 text-xs">{i ? "Proposed" : "Before"}</h5>
              {side?.imageUrl ? (
                <img
                  src={side.imageUrl}
                  alt={i ? "Proposed file" : "Original file"}
                />
              ) : (
                <p className={muted}>
                  {side
                    ? `Binary or large file · ${side.size} bytes · ${side.hash.slice(0, 12)}`
                    : "File absent"}
                </p>
              )}
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

function AcceptanceHistory({
  applications,
  act,
  recovery = false,
}: {
  recovery?: boolean;
  applications: ProjectRecord<Application>[];
  act: SurfaceApi["act"];
}) {
  const label = ({ state, direction }: Application) =>
    ({
      applied:
        direction === "accept_changes"
          ? "Accepted selected changes"
          : "Accepted",
      undone: "Undone",
      applying: "Interrupted while copying files",
      recovery_required: "Needs recovery",
      imported: "From the sender's computer; nothing changed here",
    })[state] ?? state.replaceAll("_", " ");
  if (!applications.length) return null;
  return (
    <section className="space-y-2">
      <h3 className="text-sm font-semibold">
        {recovery ? "Recover interrupted changes" : "Accepted edits"}
      </h3>
      {applications.map((a) => (
        <div
          key={a.id}
          className="rounded-md border border-gray-200 p-3 text-xs dark:border-neutral-800"
        >
          <p>
            {label(a.body)} · {a.body.files.length} file
            {a.body.files.length === 1 ? "" : "s"}
          </p>
          {a.body.error && <p className="my-2 text-danger">{a.body.error}</p>}
          <ul className={`my-2 list-inside list-disc ${muted}`}>
            {a.body.files.map((f) => (
              <li key={f.path}>
                {f.path}: {f.state}
              </li>
            ))}
          </ul>
          {a.body.state === "applied" && (
            <button
              className={button}
              onClick={() => void act({ action: "undo", applicationId: a.id })}
            >
              Undo
            </button>
          )}
          {["applying", "recovery_required"].includes(a.body.state) && (
            <button
              className={button}
              onClick={() =>
                void act({ action: "recover", applicationId: a.id })
              }
            >
              Restore original files
            </button>
          )}
        </div>
      ))}
    </section>
  );
}

function StartEdit({ api }: { api: SurfaceApi }) {
  const { data, workspace, workspaceId, run, taskId, setTaskId, setTab } = api;
  const [fileQuery, setFileQuery] = useState("");
  const [paths, setPaths] = useState<string[]>([]);
  const [backend, setBackend] = useState("copy");
  const [filePreview, setFilePreview] = useState<{
    path: string;
    value: SnapshotPreview;
  } | null>(null);
  const files =
    data.inventory?.body.files.filter(
      (f) => f.hash && f.path.toLowerCase().includes(fileQuery.toLowerCase()),
    ) ?? [];
  const shownFiles = files.slice(0, 200);
  const openTasks = data.tasks.filter((t) => isOpenTask(t.body.status));
  const ready =
    data.fileAcceptance &&
    Boolean(workspace?.root) &&
    Boolean(taskId) &&
    paths.length > 0;
  return (
    <Card title="Start an edit">
      <p className={muted}>
        Choose files for the assistant to edit in a separate copy. Your folder
        changes only when you accept the edits.
      </p>
      {!workspace?.root && (
        <p className={notice}>
          Attach a folder in Project settings first.{" "}
          <button
            className={linkButton}
            onClick={() => setTab("project-settings")}
          >
            Go to Project settings
          </button>
        </p>
      )}
      {workspace?.root && !data.fileAcceptance && (
        <p className={notice}>
          On this platform edits can be made in a working copy but cannot be
          copied back into your folder.
        </p>
      )}
      {workspace?.root && (
        <>
          <label className="block text-ui-label">
            Action item this edit is for
            <select
              aria-label="Action item for this edit"
              className={`${input} mt-1`}
              value={taskId}
              onChange={(e) => setTaskId(e.target.value)}
            >
              <option value="">
                {openTasks.length
                  ? "Choose an action item"
                  : "No open action items; add one on the Action items tab"}
              </option>
              {openTasks.map((t) => (
                <option key={t.id} value={t.id}>
                  {t.body.objective}
                </option>
              ))}
            </select>
          </label>
          <div className="flex flex-wrap gap-2">
            <input
              aria-label="Filter files"
              placeholder="Filter files"
              className={`${input} max-w-sm`}
              value={fileQuery}
              onChange={(e) => setFileQuery(e.target.value)}
            />
            <button
              className={button}
              onClick={() => setPaths(shownFiles.map((f) => f.path))}
            >
              Select shown files
            </button>
            {files.length > shownFiles.length && (
              <button
                className={button}
                onClick={() => setPaths(files.map((f) => f.path))}
              >
                Select all {files.length} matches
              </button>
            )}
            <span className={muted} role="status">
              {paths.length} selected
            </span>
            <button className={button} onClick={() => setPaths([])}>
              Clear
            </button>
          </div>
          <div className="max-h-56 overflow-auto rounded-md border border-gray-200 dark:border-neutral-800">
            {!files.length && (
              <p className={`p-3 ${muted}`}>
                {data.inventory
                  ? "No files match."
                  : "Refresh the file list in Project settings to see the folder’s files."}
              </p>
            )}
            {shownFiles.map((f) => (
              <label
                key={f.path}
                className="flex gap-2 px-3 py-1.5 text-ui-label"
              >
                <input
                  type="checkbox"
                  checked={paths.includes(f.path)}
                  onChange={(e) =>
                    setPaths((old) =>
                      e.target.checked
                        ? [...old, f.path]
                        : old.filter((p) => p !== f.path),
                    )
                  }
                />
                <span className="min-w-0 flex-1 break-all font-mono">
                  {f.path}
                </span>
                <span className={muted}>{Math.ceil(f.size / 1024)} KiB</span>
                <button
                  type="button"
                  aria-label={`Preview ${f.path}`}
                  className={linkButton}
                  onClick={(e) => {
                    e.preventDefault();
                    void run(async () =>
                      setFilePreview({
                        path: f.path,
                        value: await projectClient.workingFile(
                          workspaceId,
                          f.path,
                        ),
                      }),
                    );
                  }}
                >
                  Preview
                </button>
              </label>
            ))}
            {files.length > 200 && (
              <p className={`p-3 ${muted}`}>
                Showing {shownFiles.length} of {files.length} matches. Filter to
                see other files.
              </p>
            )}
          </div>
          {filePreview && (
            <div className="max-h-96 space-y-3 overflow-auto rounded-md border border-gray-200 p-4 dark:border-neutral-800">
              <div className="flex justify-between gap-3 text-xs">
                <p className="font-mono">{filePreview.path}</p>
                <button
                  className={linkButton}
                  onClick={() => setFilePreview(null)}
                >
                  Close
                </button>
              </div>
              {filePreview.value.imageUrl ? (
                <img
                  alt={filePreview.path}
                  src={filePreview.value.imageUrl}
                  className="max-h-80"
                />
              ) : filePreview.value.text !== null ? (
                /\.(csv|tsv)$/i.test(filePreview.path) ? (
                  <ResearchTablePreview
                    text={filePreview.value.text}
                    path={filePreview.path}
                  />
                ) : (
                  <HighlightedCode
                    text={filePreview.value.text}
                    language={fileLanguage(filePreview.path)}
                  />
                )
              ) : (
                <p className="text-xs">
                  Binary or large file · {filePreview.value.size} bytes. Import
                  PDFs as papers to read them page by page.
                </p>
              )}
            </div>
          )}
          <div className="flex flex-wrap items-center gap-3">
            <label className="text-ui-label">
              Working copy
              <select
                aria-label="Working copy method"
                className="ml-2 rounded-md border border-gray-300 bg-transparent p-1.5 text-ui-label dark:border-neutral-700"
                value={backend}
                onChange={(e) => setBackend(e.target.value)}
              >
                <option value="copy">Plain copy of the files</option>
                <option value="git">Git branch in a separate worktree</option>
              </select>
            </label>
            <button
              className={primaryButton}
              disabled={!ready}
              onClick={() =>
                void run(async () => {
                  await projectClient.mutate<Checkpoint>(workspaceId, {
                    action: "checkpoint",
                    taskId,
                    paths,
                    backend,
                  });
                  setPaths([]);
                })
              }
            >
              Copy {paths.length} file{paths.length === 1 ? "" : "s"} and start
            </button>
          </div>
          {backend === "git" && (
            <p className={muted}>
              Edit selected files in a separate Git worktree on a new codex/
              branch. You choose what to commit or push.
            </p>
          )}
        </>
      )}
    </Card>
  );
}

/** A file in an assistant edit, on right-click: the row's own actions, and
 * copying its path. */
function EditFileMenuItems({
  path,
  accepted,
  onPreview,
  onToggle,
}: {
  path: string;
  accepted: boolean;
  onPreview: (path: string) => void;
  onToggle: (path: string, checked: boolean) => void;
}) {
  return (
    <MenuGroups
      groups={[
        [<MenuItem onSelect={() => onPreview(path)}>Show changes</MenuItem>],
        [
          <MenuItem
            checked={accepted}
            onSelect={() => onToggle(path, !accepted)}
          >
            Select to accept
          </MenuItem>,
        ],
        [
          <MenuItem onSelect={() => void copyText(path, "path")}>
            Copy path
          </MenuItem>,
        ],
      ]}
    />
  );
}

export default function ProjectEdits(props: Props) {
  const { data, workspaceId, act, reportError, onConversation } = props;
  const [selectedId, setSelectedId] = useState<string>(
    data.changes[0]?.id ?? "",
  );
  useEffect(() => {
    if (props.selectedCheckpointId) setSelectedId(props.selectedCheckpointId);
  }, [props.selectedCheckpointId, props.selectedCheckpointRequest]);
  const [creating, setCreating] = useState(false);
  const selected =
    data.changes.find((c) => c.id === selectedId) ?? data.changes[0];
  const paths = useMemo(
    () => (selected ? changedPaths(selected.body) : []),
    [selected],
  );
  const [accepted, setAccepted] = useState<string[]>([]);
  const [preview, setPreview] = useState("");
  const [finished, setFinished] = useState("");
  // A file that changed in the folder after the edit started, named by a
  // refused acceptance, and the revision a merge brought the edit up to. Each
  // shows only while the edit is still at that revision.
  const [outdated, setOutdated] = useState<{
    id: string;
    revision: number;
    path: string;
  } | null>(null);
  const [merged, setMerged] = useState<{ id: string; revision: number } | null>(
    null,
  );
  const refused = (cause: unknown) => {
    const path = externalChangePath(cause);
    if (path && selected)
      setOutdated({ id: selected.id, revision: selected.revision, path });
  };
  const fileMenu = useContextMenu<string>();
  const toggleAccepted = (path: string, checked: boolean) =>
    setAccepted((old) =>
      checked ? [...old, path] : old.filter((p) => p !== path),
    );
  // Any new revision clears the ticks. The open diff stays through a revision
  // of the same edit, so accepting a few changes shows what is left, until its
  // file no longer differs.
  const openEdit = useRef(selected?.id);
  useEffect(() => {
    setAccepted([]);
    const sameEdit = openEdit.current === selected?.id;
    openEdit.current = selected?.id;
    if (sameEdit && (!preview || paths.includes(preview))) return;
    setFinished(sameEdit ? preview : "");
    setPreview("");
  }, [selected?.id, selected?.revision]);
  const active = selected
    ? ["isolated", "review"].includes(selected.body.state)
    : false;
  const taskFor = (checkpoint: ProjectRecord<Checkpoint>) =>
    data.tasks.find((t) => t.id === checkpoint.body.taskId)?.body.objective ??
    checkpoint.id;

  return (
    <div className="mx-auto max-w-6xl space-y-6">
      {selected && (
        <div className="flex items-center justify-between gap-3">
          <h2 className="font-semibold">Review edits</h2>
          <button
            className={button}
            aria-expanded={creating}
            onClick={() => setCreating(!creating)}
          >
            {creating ? "Close new edit" : "Start an edit"}
          </button>
        </div>
      )}
      <AcceptanceHistory
        applications={data.applications.filter((a) =>
          ["applying", "recovery_required"].includes(a.body.state),
        )}
        act={act}
        recovery
      />
      <div hidden={Boolean(selected) && !creating}>
        <StartEdit api={props} />
      </div>
      <Card title="Edits">
        {!selected && (
          <p className={muted}>
            No edits yet. Start one above; the assistant’s proposed changes will
            appear here for review.
          </p>
        )}
        {selected && (
          <>
            <select
              aria-label="Edit"
              className={input}
              value={selected.id}
              onChange={(e) => setSelectedId(e.target.value)}
            >
              {data.changes.map((c) => (
                <option key={c.id} value={c.id}>
                  {taskFor(c).slice(0, 80)} · {editState(c.body.state)} ·{" "}
                  {formatDate(c.body.capturedAt)}
                </option>
              ))}
            </select>
            <div className="rounded-lg border border-gray-200 p-4 dark:border-neutral-800">
              <p className="text-sm">
                {selected.body.instruction.split("\n")[0]}
              </p>
              <p className="mt-1 text-ui-meta text-ink-muted">
                {editState(selected.body.state)} · {paths.length} changed files
              </p>
              <details className={`mt-2 ${muted}`}>
                <summary className="cursor-pointer">
                  Working copy details
                </summary>
                <p className="mt-2 break-all font-mono">
                  {displayPath(selected.body.taskRoot)}
                </p>
                <p className={`mt-2 ${muted}`}>
                  {selected.body.backend === "git"
                    ? "Separate Git working copy"
                    : "A separate copy of the files you selected."}
                </p>
              </details>
              <div className="mt-3 flex flex-wrap gap-2">
                <button
                  className={primaryButton}
                  disabled={!active}
                  onClick={() =>
                    void onConversation("", selected.id).catch((e) =>
                      reportError(workbenchErrorMessage(e)),
                    )
                  }
                >
                  Open conversation
                </button>
                <button
                  className={button}
                  disabled={!active}
                  onClick={() =>
                    void act({
                      action: "captureChanges",
                      checkpointId: selected.id,
                    })
                  }
                >
                  Check for changes
                </button>
                <WorkspaceMenu label="Edit actions">
                  {!selected.body.copyDiscarded && (
                    <MenuItem
                      onSelect={() =>
                        void confirmDialog(
                          "Use the files for this edit in the currently selected research data folder? Choose this only after moving or copying that folder. Inspect the recovered files before accepting changes; Git working copies become ordinary edit copies and checks must be rerun.",
                          {
                            title: "Recover a moved edit copy?",
                            confirmLabel: "Recover copy",
                          },
                        ).then((confirmed) => {
                          if (confirmed)
                            void act({
                              action: "recoverCopy",
                              checkpointId: selected.id,
                              expectedRevision: selected.revision,
                            });
                        })
                      }
                    >
                      Recover moved copy
                    </MenuItem>
                  )}
                  {!selected.body.copyDiscarded && <MenuSeparator />}
                  <MenuItem
                    danger
                    disabled={!active}
                    onSelect={() =>
                      void confirmDialog(
                        "The assistant's proposed changes won't reach your folder, and this edit can't be reopened. Its separate copy of the files stays on your computer.",
                        {
                          title: "Discard this edit?",
                          confirmLabel: "Discard edit",
                          cancelLabel: "Keep edit",
                          destructive: true,
                        },
                      ).then((confirmed) => {
                        if (confirmed)
                          void act({
                            action: "reject",
                            checkpointId: selected.id,
                          });
                      })
                    }
                  >
                    Discard this edit
                  </MenuItem>
                  {!selected.body.copyDiscarded &&
                    ["accepted", "rejected", "undone"].includes(
                      selected.body.state,
                    ) && (
                      <MenuItem
                        danger
                        onSelect={() =>
                          void confirmDialog(
                            "Permanently remove this edit's separate copy, including files not captured in its history? Saved snapshots and Undo remain available. Your project folder is unchanged. This can unblock backups when the copy contains unsupported or oversized files.",
                            {
                              title: "Remove retained edit copy?",
                              confirmLabel: "Remove copy",
                              destructive: true,
                            },
                          ).then((confirmed) => {
                            if (confirmed)
                              void act({
                                action: "discardCopy",
                                checkpointId: selected.id,
                                expectedRevision: selected.revision,
                              });
                          })
                        }
                      >
                        Remove retained copy
                      </MenuItem>
                    )}
                </WorkspaceMenu>
                {selected.body.copyDiscarded && (
                  <p className={muted}>
                    The retained copy was removed. Saved snapshots remain
                    available.
                  </p>
                )}
              </div>
            </div>
            {selected.body.state !== "isolated" && (
              <>
                {outdated?.id === selected.id &&
                  outdated.revision === selected.revision && (
                    <EditUpToDate
                      workspaceId={workspaceId}
                      record={selected}
                      path={outdated.path}
                      run={props.run}
                      onMerged={(revision) =>
                        setMerged({ id: selected.id, revision })
                      }
                    />
                  )}
                {merged?.id === selected.id &&
                  merged.revision === selected.revision && (
                    <p role="status" className={notice}>
                      This edit now includes the changes in your folder. Review
                      the merged changes before accepting them.
                    </p>
                  )}
                <div className="grid gap-4 xl:grid-cols-[18rem_1fr]">
                  <div className="space-y-2">
                    <p className={muted}>
                      Select the files to copy back into your folder.
                    </p>
                    <button
                      className={button}
                      disabled={!paths.length}
                      onClick={() => setAccepted(paths)}
                    >
                      Select all
                    </button>
                    {paths.map((path) => (
                      <div
                        key={path}
                        className="flex items-center gap-2 rounded-md border border-gray-200 p-2 text-xs dark:border-neutral-800"
                        onContextMenu={fileMenu.onContextMenu(path)}
                      >
                        <input
                          type="checkbox"
                          aria-label={`Accept ${path}`}
                          checked={accepted.includes(path)}
                          onChange={(e) =>
                            toggleAccepted(path, e.target.checked)
                          }
                        />
                        <button
                          className="min-w-0 flex-1 break-all text-left font-mono"
                          onClick={() => setPreview(path)}
                          onKeyDown={(event) => fileMenu.onMenuKey(path, event)}
                        >
                          {path}
                        </button>
                      </div>
                    ))}
                    <ContextMenu
                      menu={fileMenu}
                      label={`Actions for ${fileMenu.target ?? "this file"}`}
                    >
                      {fileMenu.target !== undefined && (
                        <EditFileMenuItems
                          path={fileMenu.target}
                          accepted={accepted.includes(fileMenu.target)}
                          onPreview={setPreview}
                          onToggle={toggleAccepted}
                        />
                      )}
                    </ContextMenu>
                    {!paths.length && (
                      <p className={muted}>No files changed.</p>
                    )}
                  </div>
                  {preview ? (
                    <ChangePreview
                      workspaceId={workspaceId}
                      record={selected}
                      path={preview}
                      canAccept={
                        data.fileAcceptance && selected.body.state === "review"
                      }
                      onError={reportError}
                      onRefused={refused}
                      // The quick check re-reads only files whose size or
                      // time changed, such as the one just written; a full
                      // Refresh would re-hash the whole project folder.
                      onAccepted={() =>
                        props.act({ action: "checkForChanges" })
                      }
                    />
                  ) : (
                    <p
                      role={finished ? "status" : undefined}
                      className={`rounded-md border border-gray-200 p-5 dark:border-neutral-800 ${muted}`}
                    >
                      {finished
                        ? `No changes remain in ${finished}.`
                        : "Select a file to see what changed."}
                    </p>
                  )}
                </div>
                <div className="rounded-lg border border-gray-200 p-4 dark:border-neutral-800">
                  <button
                    className={primaryButton}
                    disabled={
                      !data.fileAcceptance ||
                      selected.body.state !== "review" ||
                      !accepted.length
                    }
                    onClick={() =>
                      void props.run(async () => {
                        try {
                          await projectClient.mutate(workspaceId, {
                            action: "apply",
                            checkpointId: selected.id,
                            paths: accepted,
                            expectedRevision: selected.revision,
                          });
                        } catch (cause) {
                          refused(cause);
                          throw cause;
                        }
                      })
                    }
                  >
                    Accept {accepted.length} file
                    {accepted.length === 1 ? "" : "s"}
                  </button>
                  <p className={`mt-3 ${muted}`}>
                    {selected.body.checkedExecutionIds.length
                      ? `${selected.body.checkedExecutionIds.length} completed run${selected.body.checkedExecutionIds.length === 1 ? "" : "s"} recorded for this edit.`
                      : "No runs were recorded for this edit."}{" "}
                    After accepting the files, rebuild the manuscript or rerun
                    the analysis to check the results.
                  </p>
                  {selected.body.limitations.map((limit, i) => (
                    <p key={i} className={`mt-2 ${muted}`}>
                      {limit}
                    </p>
                  ))}
                </div>
              </>
            )}
          </>
        )}
      </Card>
      <AcceptanceHistory
        applications={data.applications.filter(
          (a) => !["applying", "recovery_required"].includes(a.body.state),
        )}
        act={act}
      />
    </div>
  );
}
