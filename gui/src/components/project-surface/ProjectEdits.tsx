import WorkspaceMenu from "../WorkspaceMenu";
import { MenuItem, MenuSeparator } from "../../ui/Menu";
import { displayPath } from "../../lib/displayPath";
import { useEffect, useMemo, useState } from "react";
import { withAcceptedFiles } from "../../lib/projectSelection";
import {
  projectClient,
  type Checkpoint,
  type ProjectRecord,
} from "../../lib/projectClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { confirmDialog } from "../DialogService";
import { dateTimeLabel } from "../../lib/time";
import { Button, EmptyState, Notice, Select } from "../../ui";
import EditUpToDate, { externalChangePath } from "./EditUpToDate";
import { editStateLabel as editState, type SurfaceApi } from "./shared";
import AcceptanceHistory from "./edits/AcceptanceHistory";
import EditFiles from "./edits/EditFiles";
import { useComposerRequest } from "./composerRequest";
import "./edits/edits.css";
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
  const preferred =
    data.changes.find((c) => c.body.state === "review") ??
    data.changes.find((c) => c.body.state === "isolated") ??
    data.changes[0];
  const [selectedId, setSelectedId] = useState(
    props.selectedCheckpointId ?? preferred?.id ?? "",
  );
  const [creating, setCreating] = useState(false);
  const further = Boolean(props.workspace?.parentId);
  const openEdit = (id: string) => {
    setSelectedId(id);
    setCreating(false);
  };
  useEffect(() => {
    if (props.selectedCheckpointId) openEdit(props.selectedCheckpointId);
  }, [props.selectedCheckpointId, props.selectedCheckpointRequest]);
  useComposerRequest(workspaceId, "edit", () => setCreating(true), !further);
  const chosen = data.changes.find((c) => c.id === selectedId) ?? preferred;
  const selected = useMemo(
    () => chosen && withAcceptedFiles(chosen, data.applications),
    [chosen, data.applications],
  );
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
  const recovery = data.applications.filter((a) =>
    ["applying", "recovery_required"].includes(a.body.state),
  );
  const settled = data.applications.filter((a) => !recovery.includes(a));
  const active =
    selected && ["isolated", "review"].includes(selected.body.state);
  const taskFor = (checkpoint: ProjectRecord<Checkpoint>) =>
    data.tasks.find((t) => t.id === checkpoint.body.taskId)?.body.objective;
  const runs = selected?.body.checkedExecutionIds.length ?? 0;
  const showSetup = !further && (!selected || creating);

  return (
    <div className="project-edits">
      <AcceptanceHistory applications={recovery} act={act} recovery />
      {selected && (
        <div className="edit-picker">
          <Select
            label="Edit"
            size="sm"
            className="edit-choice"
            value={selected.id}
            onChange={openEdit}
            options={data.changes.map((c) => ({
              value: c.id,
              label:
                c.body.instruction.split("\n")[0] ||
                taskFor(c) ||
                "Untitled edit",
              description: [
                editState(c.body.state),
                dateTimeLabel(c.body.capturedAt),
              ].join(" · "),
            }))}
          />
          {!further && (
            <Button
              size="sm"
              aria-expanded={creating}
              onClick={() => setCreating(!creating)}
            >
              {creating ? "Close new edit" : "Start an edit"}
            </Button>
          )}
          {!showSetup && (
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
          )}
        </div>
      )}
      {/* Keep an unfinished file selection while its form is closed. Further
          folders receive their edits from conversations. */}
      {!further && (
        <div hidden={!showSetup}>
          <StartEdit api={props} onCreated={openEdit} />
        </div>
      )}
      {!selected && further && (
        <EmptyState
          title="No edits yet."
          description="A conversation edits this folder when you choose it below the message box."
        />
      )}
      {selected && (
        <div hidden={showSetup}>
          <div className="edit-summary">
            <span>
              {editState(selected.body.state)} ·{" "}
              {runs
                ? `${runs} completed run${runs === 1 ? "" : "s"}`
                : "No runs recorded"}
            </span>
            {active && (
              <>
                <Button
                  size="sm"
                  variant="quiet"
                  onClick={() =>
                    void act({
                      action: "captureChanges",
                      checkpointId: selected.id,
                    })
                  }
                >
                  Check for changes
                </Button>
                <Button
                  size="sm"
                  variant="quiet"
                  onClick={() =>
                    void onConversation("", selected.id).catch((e) =>
                      reportError(workbenchErrorMessage(e)),
                    )
                  }
                >
                  Open conversation
                </Button>
              </>
            )}
          </div>
          {selected.body.copyDiscarded && (
            <p>
              The retained copy was removed. Saved snapshots remain available.
            </p>
          )}
          {Boolean(selected.body.leftOut?.length) && (
            <p>
              Not in this copy:{" "}
              {fileList(
                selected.body.leftOut!.map(
                  (file) => `${file.path} (${LEFT_OUT[file.reason]})`,
                ),
              )}
              .
            </p>
          )}
          {Boolean(selected.body.newerInFolder?.length) && (
            <p>
              Also changed in your folder since:{" "}
              {fileList(selected.body.newerInFolder!)}.
            </p>
          )}
          {selected.body.limitations.map((limit, i) => (
            <p key={i}>{limit}</p>
          ))}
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

              <EditFiles
                key={JSON.stringify([selected.id, props.workspace?.root])}
                api={props}
                record={selected}
                recovering={recovery.some(
                  (a) => a.body.checkpointId === selected.id,
                )}
                onRefused={refused}
                onApply={(paths) =>
                  void props.run(async () => {
                    try {
                      await projectClient.mutate(workspaceId, {
                        action: "apply",
                        checkpointId: selected.id,
                        paths,
                        expectedRevision: selected.revision,
                      });
                    } catch (cause) {
                      refused(cause);
                      throw cause;
                    }
                  })
                }
              />
            </>
          )}
          <details className="edit-details">
            <summary>Working copy details</summary>
            {selected.body.instruction.includes("\n") && (
              <p>{selected.body.instruction}</p>
            )}
            <p>
              {selected.body.backend === "git"
                ? "Separate Git working copy"
                : "A separate copy of the files you selected."}
            </p>
            <p className="font-mono">{displayPath(selected.body.taskRoot)}</p>
            {active && (
              <p>
                After accepting the files, rebuild the manuscript or rerun the
                analysis to check the results.
              </p>
            )}
          </details>
        </div>
      )}
      <AcceptanceHistory
        applications={settled.filter((a) => !ownSave(a.body))}
        act={act}
      />
      <OwnSaves saves={settled.filter((a) => ownSave(a.body))} act={act} />
    </div>
  );
}
