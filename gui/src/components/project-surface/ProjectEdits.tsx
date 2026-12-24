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
import { withAcceptedFiles } from "../../lib/projectSelection";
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
import { dateTimeLabel } from "../../lib/time";
import {
  Button,
  Checkbox,
  EmptyState,
  Notice,
  Select,
  Spinner,
  TextField,
} from "../../ui";
import EditUpToDate, { externalChangePath } from "./EditUpToDate";
import {
  Card,
  editStateLabel as editState,
  isOpenTask,
  muted,
  type SurfaceApi,
} from "./shared";
import { formatBytes } from "../../lib/format";

/** What happened to each file of an acceptance, in plain words. */
const FILE_STATES: Record<string, string> = {
  pending: "Not copied",
  applied: "Copied to your folder",
  restored: "Original restored",
};
const ownSave = ({ origin, state }: Application) =>
  state !== "imported" && (origin === "researcher" || origin === "unknown");
const fileState = (state: string) =>
  FILE_STATES[state] ?? state.replaceAll("_", " ");

/** Why a file is not in an edit's copy. */
const LEFT_OUT = {
  link: "a link",
  large: "over 32 MB",
  space: "the copy is full",
  online: "online only",
  unreadable: "couldn't be read",
};
const fileList = (files: string[]) =>
  files.length > 20
    ? `${files.slice(0, 20).join(", ")}, and ${files.length - 20} more`
    : files.join(", ");

interface Props extends SurfaceApi {
  selectedCheckpointId?: string;
  /** Bumped on every request to open an edit, so asking for the same edit again re-selects it. */
  selectedCheckpointRequest?: number;
  onConversation: (text: string, checkpoint?: string) => Promise<void>;
}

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
  if (!sides) return <Spinner label="Loading changes…" />;
  return (
    <div className="max-h-[32rem] overflow-auto rounded-md border border-line p-3">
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
                    ? `Binary or large file · ${side.size} bytes`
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
      rolled_back: "Original files restored",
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
        <div key={a.id} className="rounded-md border border-line p-3 text-xs">
          <p>
            {label(a.body)} · {a.body.files.length} file
            {a.body.files.length === 1 ? "" : "s"}
          </p>
          {a.body.error && <p className="my-2 text-danger">{a.body.error}</p>}
          <ul className={`my-2 list-inside list-disc ${muted}`}>
            {a.body.files.map((f) => (
              <li key={f.path}>
                {f.path}: {fileState(f.state)}
              </li>
            ))}
          </ul>
          {a.body.state === "applied" && (
            <Button
              size="sm"
              onClick={() => void act({ action: "undo", applicationId: a.id })}
            >
              Undo
            </Button>
          )}
          {["applying", "recovery_required"].includes(a.body.state) && (
            <Button
              size="sm"
              onClick={() =>
                void act({ action: "recover", applicationId: a.id })
              }
            >
              Restore original files
            </Button>
          )}
        </div>
      ))}
    </section>
  );
}

/** Files saved in Files or Editor, or before Pipeline recorded who saved them. */
function OwnSaves({
  saves,
  act,
}: {
  saves: ProjectRecord<Application>[];
  act: SurfaceApi["act"];
}) {
  if (!saves.length) return null;
  return (
    <details>
      <summary className="cursor-pointer text-sm font-semibold">
        Your saves
      </summary>
      <ul className="mt-2 divide-y divide-line text-xs">
        {saves.map((save) => (
          <li
            key={save.id}
            className="flex items-center justify-between gap-3 py-2"
          >
            <span className="min-w-0">
              <span className="block truncate">
                {save.body.files.map((file) => file.path).join(", ")}
              </span>
              <span className="text-ink-muted">
                {save.body.state === "applied"
                  ? save.body.origin === "unknown"
                    ? "Saved by you or an assistant"
                    : "Saved"
                  : save.body.state === "undone"
                    ? "Undone"
                    : "Original file restored"}{" "}
                · {dateTimeLabel(save.updatedAt)}
              </span>
            </span>
            {save.body.state === "applied" && (
              <Button
                size="sm"
                aria-label={`Undo the save of ${save.body.files[0]?.path}`}
                onClick={() =>
                  void act({ action: "undo", applicationId: save.id })
                }
              >
                Undo
              </Button>
            )}
          </li>
        ))}
      </ul>
    </details>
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
        <Notice
          tone="warning"
          action={
            <Button
              size="sm"
              variant="link"
              onClick={() => setTab("project-settings")}
            >
              Go to Project settings
            </Button>
          }
        >
          Attach a folder in Project settings first.
        </Notice>
      )}
      {workspace?.root && !data.fileAcceptance && (
        <Notice tone="warning">
          On this platform edits can be made in a working copy but cannot be
          copied back into your folder.
        </Notice>
      )}
      {workspace?.root && (
        <>
          <div className="text-ui-label">
            <span className="block">Action item this edit is for</span>
            <Select
              label="Action item for this edit"
              className="mt-1 w-full"
              placeholder={
                openTasks.length
                  ? "Choose an action item"
                  : "No open action items; add one on the Action items tab"
              }
              value={taskId}
              onChange={(value) => setTaskId(value)}
              options={openTasks.map((t) => ({
                value: t.id,
                label: t.body.objective,
              }))}
            />
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <TextField
              hideLabel
              label="Filter files"
              placeholder="Filter files"
              className="w-full max-w-sm"
              value={fileQuery}
              onChange={(e) => setFileQuery(e.target.value)}
            />
            <Button
              size="sm"
              onClick={() => setPaths(shownFiles.map((f) => f.path))}
            >
              Select shown files
            </Button>
            {files.length > shownFiles.length && (
              <Button
                size="sm"
                onClick={() => setPaths(files.map((f) => f.path))}
              >
                Select all {files.length} matches
              </Button>
            )}
            <span className={muted} role="status">
              {paths.length} selected
            </span>
            <Button size="sm" variant="quiet" onClick={() => setPaths([])}>
              Clear
            </Button>
          </div>
          <div className="max-h-56 overflow-auto rounded-md border border-line">
            {!files.length && (
              <div className="p-3">
                <EmptyState
                  compact
                  title={
                    data.inventory
                      ? "No matching files."
                      : "Refresh the file list in Project settings to see the folder’s files."
                  }
                />
              </div>
            )}
            {shownFiles.map((f) => (
              <div
                key={f.path}
                className="flex items-center gap-2 px-3 py-1.5 text-ui-label"
              >
                <Checkbox
                  className="min-w-0 flex-1"
                  label={<span className="break-all font-mono">{f.path}</span>}
                  checked={paths.includes(f.path)}
                  onChange={(checked) =>
                    setPaths((old) =>
                      checked
                        ? [...old, f.path]
                        : old.filter((p) => p !== f.path),
                    )
                  }
                />
                <span className={muted}>{formatBytes(f.size)}</span>
                <Button
                  size="sm"
                  variant="link"
                  aria-label={`Preview ${f.path}`}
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
                </Button>
              </div>
            ))}
            {files.length > 200 && (
              <p className={`p-3 ${muted}`}>
                Showing {shownFiles.length} of {files.length} matches. Filter to
                see other files.
              </p>
            )}
          </div>
          {filePreview && (
            <div className="max-h-96 space-y-3 overflow-auto rounded-md border border-line p-4">
              <div className="flex justify-between gap-3 text-xs">
                <p className="font-mono">{filePreview.path}</p>
                <Button
                  size="sm"
                  variant="link"
                  onClick={() => setFilePreview(null)}
                >
                  Close
                </Button>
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
            <div className="flex items-center gap-2 text-ui-label">
              <span>Working copy</span>
              <Select
                size="sm"
                label="Working copy method"
                value={backend}
                onChange={setBackend}
                options={[
                  { value: "copy", label: "Plain copy of the files" },
                  { value: "git", label: "Git branch in a separate worktree" },
                ]}
              />
            </div>
            <Button
              variant="primary"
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
              Start
            </Button>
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
  const further = Boolean(props.workspace?.parentId);
  const chosen =
    data.changes.find((c) => c.id === selectedId) ?? data.changes[0];
  const selected = useMemo(
    () => chosen && withAcceptedFiles(chosen, data.applications),
    [chosen, data.applications],
  );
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
  const settled = data.applications.filter(
    (a) => !["applying", "recovery_required"].includes(a.body.state),
  );
  const active = selected
    ? ["isolated", "review"].includes(selected.body.state)
    : false;
  const taskFor = (checkpoint: ProjectRecord<Checkpoint>) =>
    data.tasks.find((t) => t.id === checkpoint.body.taskId)?.body.objective ??
    checkpoint.id;

  return (
    <div className="mx-auto max-w-6xl space-y-6">
      {selected && !further && (
        <div className="flex items-center justify-end gap-3">
          <Button
            aria-expanded={creating}
            onClick={() => setCreating(!creating)}
          >
            {creating ? "Close new edit" : "Start an edit"}
          </Button>
        </div>
      )}
      <AcceptanceHistory
        applications={data.applications.filter((a) =>
          ["applying", "recovery_required"].includes(a.body.state),
        )}
        act={act}
        recovery
      />
      {/* An edit started by hand is for an action item, which the project keeps.
          In a further folder, the conversations that work there make them. */}
      <div hidden={further || (Boolean(selected) && !creating)}>
        <StartEdit api={props} />
      </div>
      <Card title="Edits">
        {!selected && (
          <EmptyState
            title="No edits yet."
            description={
              further
                ? "A conversation edits this folder when you choose it below the message box."
                : "Start one above. The assistant’s proposed changes appear here for review."
            }
          />
        )}
        {selected && (
          <>
            <Select
              label="Edit"
              className="w-full"
              value={selected.id}
              onChange={setSelectedId}
              options={data.changes.map((c) => ({
                value: c.id,
                label:
                  c.body.instruction.split("\n")[0].slice(0, 80) ||
                  taskFor(c).slice(0, 80),
                description: `${taskFor(c).slice(0, 80)} · ${editState(c.body.state)} · ${dateTimeLabel(c.body.capturedAt)}`,
              }))}
            />
            <div className="rounded-lg border border-line p-4">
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
                {Boolean(selected.body.leftOut?.length) && (
                  <p className={`mt-2 ${muted}`}>
                    Not in this copy:{" "}
                    {fileList(
                      selected.body.leftOut!.map(
                        (file) => `${file.path} (${LEFT_OUT[file.reason]})`,
                      ),
                    )}
                    .
                  </p>
                )}
              </details>
              <div className="mt-3 flex flex-wrap gap-2">
                <Button
                  variant="primary"
                  disabled={!active}
                  onClick={() =>
                    void onConversation("", selected.id).catch((e) =>
                      reportError(workbenchErrorMessage(e)),
                    )
                  }
                >
                  Open conversation
                </Button>
                <Button
                  disabled={!active}
                  onClick={() =>
                    void act({
                      action: "captureChanges",
                      checkpointId: selected.id,
                    })
                  }
                >
                  Check for changes
                </Button>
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
                    [
                      "accepted",
                      "partially_accepted",
                      "rejected",
                      "undone",
                    ].includes(selected.body.state) && (
                      <MenuItem
                        danger
                        onSelect={() =>
                          void confirmDialog(
                            "This deletes the edit's separate copy of the files, including files not captured in its history. Saved snapshots and Undo remain available, and your project folder is unchanged. Deleting it can unblock backups when the copy contains unsupported or oversized files. This can't be undone.",
                            {
                              title: "Permanently delete this edit's copy?",
                              confirmLabel: "Delete permanently",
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
                        Delete retained copy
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
                    <Notice role="status">
                      This edit now includes the changes in your folder. Review
                      the merged changes before accepting them.
                    </Notice>
                  )}
                <div className="grid gap-4 xl:grid-cols-[18rem_1fr]">
                  <div className="space-y-2">
                    <p className={muted}>
                      Select the files to copy back into your folder.
                    </p>
                    <Button
                      size="sm"
                      disabled={!paths.length}
                      onClick={() => setAccepted(paths)}
                    >
                      Select all
                    </Button>
                    {paths.map((path) => (
                      <div
                        key={path}
                        className="flex items-center gap-2 rounded-md border border-line p-2 text-xs"
                        onContextMenu={fileMenu.onContextMenu(path)}
                      >
                        <Checkbox
                          hideLabel
                          label={`Accept ${path}`}
                          checked={accepted.includes(path)}
                          onChange={(checked) => toggleAccepted(path, checked)}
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
                      className={`rounded-md border border-line p-5 ${muted}`}
                    >
                      {finished
                        ? `No changes remain in ${finished}.`
                        : "Select a file to see what changed."}
                    </p>
                  )}
                </div>
                <div className="rounded-lg border border-line p-4">
                  <Button
                    variant="primary"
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
                  </Button>
                  <p className={`mt-3 ${muted}`}>
                    {selected.body.checkedExecutionIds.length
                      ? `${selected.body.checkedExecutionIds.length} completed run${selected.body.checkedExecutionIds.length === 1 ? "" : "s"} recorded for this edit.`
                      : "No runs were recorded for this edit."}{" "}
                    After accepting the files, rebuild the manuscript or rerun
                    the analysis to check the results.
                  </p>
                  {Boolean(selected.body.newerInFolder?.length) && (
                    <p className={`mt-2 ${muted}`}>
                      Also changed in your folder since:{" "}
                      {fileList(selected.body.newerInFolder!)}.
                    </p>
                  )}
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
        applications={settled.filter((a) => !ownSave(a.body))}
        act={act}
      />
      <OwnSaves saves={settled.filter((a) => ownSave(a.body))} act={act} />
    </div>
  );
}
