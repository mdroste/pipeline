import WorkspaceMenu from "../WorkspaceMenu";
import { MenuItem, MenuSeparator } from "../../ui/Menu";
import { ContextMenu, useContextMenu } from "../../ui/ContextMenu";
import { displayPath } from "../../lib/displayPath";
import { useEffect, useMemo, useRef, useState } from "react";
import { withAcceptedFiles } from "../../lib/projectSelection";
import {
  changedPaths,
  projectClient,
  type Checkpoint,
  type ProjectRecord,
} from "../../lib/projectClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { confirmDialog } from "../DialogService";
import { dateTimeLabel } from "../../lib/time";
import { Button, Checkbox, EmptyState, Notice, Select } from "../../ui";
import EditUpToDate, { externalChangePath } from "./EditUpToDate";
import {
  Card,
  editStateLabel as editState,
  muted,
  type SurfaceApi,
} from "./shared";
import AcceptanceHistory from "./edits/AcceptanceHistory";
import ChangePreview from "./edits/ChangePreview";
import EditFileMenuItems from "./edits/EditFileMenuItems";
import OwnSaves from "./edits/OwnSaves";
import StartEdit from "./edits/StartEdit";
import { fileList, LEFT_OUT, ownSave } from "./edits/labels";

interface Props extends SurfaceApi {
  selectedCheckpointId?: string;
  /** Bumped on every request to open an edit, so asking for the same edit again re-selects it. */
  selectedCheckpointRequest?: number;
  onConversation: (text: string, checkpoint?: string) => Promise<void>;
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
