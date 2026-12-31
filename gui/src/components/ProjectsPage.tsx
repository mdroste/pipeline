import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { reviewCollectionClient } from "../lib/reviewCollectionClient";
import { reviewHistoryClient } from "../lib/reviewHistoryClient";
import type { Project } from "../lib/reviewCollectionTypes";
import type { RunSummary } from "../lib/reviewTypes";
import { runStatusLabel } from "../lib/reportPresentation";
import { router } from "../lib/router";
import ProjectIssueLedgerPanel from "./ProjectIssueLedgerPanel";
import { notify } from "./DialogService";
import { confirmDiscard } from "./confirmDiscard";
import type { ArtifactSelectionTarget } from "../lib/artifactTypes";
import WorkspaceMenu from "./WorkspaceMenu";
import { MenuItem } from "../ui/Menu";
import useTabList from "../hooks/useTabList";
import RunMenuItems from "./RunMenuItems";
import { ContextMenu, useContextMenu } from "../ui/ContextMenu";
import {
  Button,
  EmptyState,
  Notice,
  Select,
  Skeleton,
  Spinner,
  TextField,
} from "../ui";
import { Icon } from "../ui/icons";
import PageHeader from "../ui/PageHeader";
import Tabs from "../ui/Tabs";
import {
  useProjectDetailsAutosave,
  type PageError,
} from "./useProjectDetailsAutosave";
import { useProjectTrash } from "./useProjectTrash";
import { appEvents } from "../lib/appEvents";
import { plural } from "../lib/format";
import { dateLabel, dateTimeLabel, relativeTime } from "../lib/time";
import { couldnt, workbenchErrorMessage } from "../lib/workbenchError";

interface Props {
  onDirtyChange?: (dirty: boolean) => void;
  onSaveHandlerChange?: (save: (() => Promise<boolean>) | null) => void;
  onOpenRun: (runId: string, source?: ArtifactSelectionTarget) => void;
}

/** A project's Revision list is kept with the project, not here. */
const listed = (projects: Project[]) =>
  projects.filter((project) => !project.revision_list);

/** The toast outlives the page, so an open page hears of the return. */
async function undoTrash(id: string) {
  try {
    await reviewCollectionClient.restore({ id });
    appEvents.emit("review-collection-restored", { id });
  } catch (caught) {
    notify(couldnt("restore the collection", caught), "error");
  }
}

function runLabel(run: RunSummary): string {
  return run.title || run.input_name || "Untitled report";
}

function sameInputLineage(left: RunSummary, right: RunSummary): boolean {
  const a = left.input_identity;
  const b = right.input_identity;
  if (a && b) {
    if (a.lineage_id && a.lineage_id === b.lineage_id) return true;
    if (a.content_hash && a.content_hash === b.content_hash) return true;
    if (a.selection_key && a.selection_key === b.selection_key) return true;
  }
  return Boolean(left.input_path && left.input_path === right.input_path);
}

export default function ProjectsPage({
  onOpenRun,
  onDirtyChange,
  onSaveHandlerChange,
}: Props) {
  const [projects, setProjects] = useState<Project[]>([]);
  const [runs, setRuns] = useState<RunSummary[]>([]);
  const [warnings, setWarnings] = useState<string[]>([]);
  // A link can name a collection; one that no longer exists falls to the first.
  const [selectedId, setSelectedId] = useState<string | null>(() => {
    const { route } = router.getSnapshot();
    return route.page === "projects" ? (route.collectionId ?? null) : null;
  });
  const [loading, setLoading] = useState(true);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<PageError | null>(null);
  const fail = useCallback(
    (lead: string, caught: unknown, retry?: () => void) =>
      setError({ lead, detail: workbenchErrorMessage(caught), retry }),
    [],
  );
  const reportMenu = useContextMenu<{
    runId: string;
    run: RunSummary | null;
  }>();
  const [creating, setCreating] = useState(false);
  const [createName, setCreateName] = useState("");
  const [createDescription, setCreateDescription] = useState("");
  const details = useRef<HTMLElement>(null);
  const selectionSequence = useRef(0);
  const [notes, setNotes] = useState<"clean" | "dirty" | "saving">("clean");
  const notesRef = useRef(notes);
  const onNotesChange = useCallback((state: typeof notes) => {
    notesRef.current = state;
    setNotes(state);
  }, []);
  const [editing, setEditing] = useState(false);
  const [adding, setAdding] = useState(false);
  const [panel, setPanel] = useState<"Reports" | "Findings">("Reports");
  // After first opening Findings, keep it mounted so unsaved notes survive tab changes.
  const [visited, setVisited] = useState<string | null>(null);
  const tabs = useTabList(["Reports", "Findings"] as const, panel, (next) => {
    setPanel(next);
    if (next === "Findings") setVisited(selectedId);
    setAdding(false);
  });
  const [addRunId, setAddRunId] = useState("");
  const refresh = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const [projectResponse, runResponse] = await Promise.all([
        reviewCollectionClient.list(),
        reviewHistoryClient.list(),
      ]);
      const collections = listed(projectResponse.projects);
      setProjects(collections);
      setWarnings(projectResponse.warnings);
      setRuns(runResponse);
      setSelectedId((current) =>
        current && collections.some((project) => project.id === current)
          ? current
          : (collections[0]?.id ?? null),
      );
    } catch (caught) {
      fail("Couldn’t load review collections.", caught, () => void refresh());
    } finally {
      setLoading(false);
    }
  }, [fail]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  useEffect(() => {
    if (details.current) details.current.scrollTop = 0;
  }, [selectedId]);

  const selected =
    projects.find((project) => project.id === selectedId) ?? null;
  useEffect(() => {
    setAddRunId("");
    setEditing(false);
    setAdding(false);
    setVisited(null);
    onNotesChange("clean");
    setPanel("Reports");
  }, [selected?.id, onNotesChange]);
  const {
    editName,
    setEditName,
    editDescription,
    setEditDescription,
    detailsDirty,
    savingDetails,
    detailsStatus,
    saveDetails,
  } = useProjectDetailsAutosave({ selected, setProjects, setError });

  const saveProject = useCallback(async () => {
    if (!(await saveDetails())) return false;
    if (notesRef.current === "saving") {
      setError({
        lead: "Couldn’t leave this collection yet.",
        detail: "Wait for the finding notes to finish saving.",
      });
      return false;
    }
    if (notesRef.current === "clean") return true;
    return confirmDiscard("your notes on findings in this collection");
  }, [saveDetails]);

  useEffect(() => {
    onDirtyChange?.(detailsDirty || savingDetails || notes !== "clean");
  }, [detailsDirty, savingDetails, notes, onDirtyChange]);
  useEffect(() => {
    onSaveHandlerChange?.(saveProject);
    return () => {
      onSaveHandlerChange?.(null);
      onDirtyChange?.(false);
    };
  }, [onSaveHandlerChange, onDirtyChange, saveProject]);
  useEffect(() => {
    const guard = (event: BeforeUnloadEvent) => {
      if (!detailsDirty && !savingDetails && notes === "clean") return;
      event.preventDefault();
      event.returnValue = "";
    };
    window.addEventListener("beforeunload", guard);
    return () => window.removeEventListener("beforeunload", guard);
  }, [detailsDirty, savingDetails, notes]);

  const {
    trashOpen,
    setTrashOpen,
    trashedProjects,
    trashLoading,
    refreshTrash,
    restoreProject,
    permanentlyDeleteProject,
  } = useProjectTrash({
    refresh,
    saveProject,
    saveDetails,
    setSelectedId,
    setPending,
    setError,
    fail,
  });

  useEffect(
    () =>
      appEvents.on("review-collection-restored", ({ id }) => {
        if (trashOpen) void refreshTrash();
        void reviewCollectionClient.list().then(
          (response) => {
            setProjects(listed(response.projects));
            // Never take the researcher away from what they are writing.
            if (!editing && notesRef.current === "clean") setSelectedId(id);
          },
          (caught) =>
            fail(
              "Couldn’t load review collections.",
              caught,
              () => void refresh(),
            ),
        );
      }),
    [editing, trashOpen],
  );

  const runsById = useMemo(
    () => new Map(runs.map((run) => [run.run_id, run])),
    [runs],
  );
  const projectRuns = selected
    ? selected.run_ids.map((runId) => ({
        runId,
        run: runsById.get(runId) ?? null,
      }))
    : [];
  const availableRuns = selected
    ? runs.filter((run) => !selected.run_ids.includes(run.run_id))
    : [];

  const replaceProject = (project: Project) => {
    setProjects((current) =>
      current.map((candidate) =>
        candidate.id === project.id ? project : candidate,
      ),
    );
  };

  const createProject = async () => {
    if (!createName.trim() || pending) return;
    if (!(await saveProject())) return;
    setPending(true);
    setError(null);
    try {
      const project = await reviewCollectionClient.create({
        name: createName,
        description: createDescription || null,
      });
      setProjects((current) => [project, ...current]);
      setSelectedId(project.id);
      setCreateName("");
      setCreateDescription("");
      setCreating(false);
    } catch (caught) {
      fail("Couldn’t create the collection.", caught);
    } finally {
      setPending(false);
    }
  };

  const selectProject = async (id: string) => {
    const sequence = ++selectionSequence.current;
    if (id === selectedId || pending) return;
    if (!(await saveProject())) return;
    if (sequence === selectionSequence.current) setSelectedId(id);
  };

  const openRun = async (id: string, source?: ArtifactSelectionTarget) => {
    // When the router owns the leave guard it will invoke saveProject.
    // A second check here would ask twice about the same unsaved note.
    if (!onSaveHandlerChange && !(await saveProject())) return;
    if (source) onOpenRun(id, source);
    else onOpenRun(id);
  };

  const setRunMembership = async (runId: string, included: boolean) => {
    if (!selected || pending) return;
    if (!(await saveDetails())) return;
    setPending(true);
    setError(null);
    try {
      replaceProject(
        await reviewCollectionClient.setRun({
          projectId: selected.id,
          runId,
          included,
        }),
      );
      setAddRunId("");
      if (included) setAdding(false);
    } catch (caught) {
      fail(
        included ? "Couldn’t add the report." : "Couldn’t remove the report.",
        caught,
      );
    } finally {
      setPending(false);
    }
  };

  const addRelatedRuns = async () => {
    if (!selected || pending) return;
    const members = projectRuns.flatMap(({ run }) => (run ? [run] : []));
    const related = availableRuns.filter((run) =>
      members.some((member) => sameInputLineage(member, run)),
    );
    if (related.length === 0) return;
    if (!(await saveDetails())) return;
    setPending(true);
    setError(null);
    let updated = selected;
    try {
      for (const run of related) {
        updated = await reviewCollectionClient.setRun({
          projectId: selected.id,
          runId: run.run_id,
          included: true,
        });
      }
    } catch (caught) {
      fail("Couldn’t add every report for the same input.", caught);
    } finally {
      // Reports added before a failure are saved, so the page shows them.
      if (updated !== selected) replaceProject(updated);
      setPending(false);
    }
  };

  /** One collection goes to Trash at once, and its toast can bring it back. */
  const trashSelected = async () => {
    if (!selected || pending) return;
    if (!(await saveProject())) return;
    setPending(true);
    setError(null);
    try {
      await reviewCollectionClient.trash({ id: selected.id });
      const remaining = projects.filter(
        (project) => project.id !== selected.id,
      );
      setProjects(remaining);
      setSelectedId(remaining[0]?.id ?? null);
      notify(`Moved “${selected.name}” to Trash.`, "info", {
        label: "Undo",
        run: () => void undoTrash(selected.id),
      });
      if (trashOpen) void refreshTrash();
    } catch (caught) {
      fail("Couldn’t move the collection to Trash.", caught);
    } finally {
      setPending(false);
    }
  };

  const relatedAvailable = availableRuns.some((run) =>
    projectRuns.some(({ run: member }) =>
      member ? sameInputLineage(member, run) : false,
    ),
  );

  return (
    <div className="ui-layout-workspace flex h-full min-h-0 flex-col bg-surface">
      <PageHeader
        variant="workspace"
        title="Review collections"
        action={
          <Button
            variant="primary"
            aria-expanded={creating}
            aria-controls="new-collection"
            onClick={() => setCreating((value) => !value)}
          >
            <Icon name="plus" />
            New collection
          </Button>
        }
      />
      <div className="flex min-h-0 flex-1">
        <aside className="flex w-[clamp(12rem,30%,18rem)] shrink-0 flex-col overflow-y-auto border-r border-line bg-sunken">
          {creating && (
            <form
              id="new-collection"
              aria-label="New collection"
              className="space-y-3 border-b border-line p-4"
              onSubmit={(event) => {
                event.preventDefault();
                void createProject();
              }}
            >
              <TextField
                autoFocus
                label="Name"
                value={createName}
                onChange={(event) => setCreateName(event.target.value)}
                placeholder="Minimum wage paper"
              />
              <TextField
                multiline
                label="Note (optional)"
                value={createDescription}
                onChange={(event) => setCreateDescription(event.target.value)}
                rows={2}
                inputClassName="resize-none"
              />
              <div className="flex justify-end gap-2">
                <Button
                  size="sm"
                  variant="quiet"
                  onClick={() => setCreating(false)}
                >
                  Cancel
                </Button>
                <Button
                  size="sm"
                  variant="primary"
                  type="submit"
                  disabled={!createName.trim() || pending}
                >
                  Create
                </Button>
              </div>
            </form>
          )}
          <div className="min-h-24 flex-1 overflow-auto p-2">
            {loading && projects.length === 0 && (
              <Skeleton label="Loading review collections…" className="p-2" />
            )}
            {projects.map((project) => (
              <button
                type="button"
                key={project.id}
                disabled={pending}
                aria-current={project.id === selectedId ? "page" : undefined}
                onClick={() => void selectProject(project.id)}
                className={`mb-1 w-full rounded-ui-md px-3 py-2.5 text-left ${
                  project.id === selectedId
                    ? "bg-raised shadow-ui-1 ring-1 ring-line"
                    : "hover:bg-surface"
                }`}
              >
                <span className="block truncate text-ui-body font-medium text-ink">
                  {project.name}
                </span>
                <span className="mt-0.5 block text-ui-meta text-ink-muted">
                  {plural(project.run_ids.length, "report")} ·{" "}
                  <time title={dateTimeLabel(project.updated)}>
                    {relativeTime(project.updated)}
                  </time>
                </span>
              </button>
            ))}
            {!loading && projects.length === 0 && (
              <div className="px-2">
                <EmptyState compact title="No collections yet." />
              </div>
            )}
          </div>
          <div className="border-t border-line p-2">
            <Button
              variant="quiet"
              align="start"
              block
              aria-expanded={trashOpen}
              aria-controls="project-trash"
              onClick={() => setTrashOpen((value) => !value)}
            >
              Trash
              {trashedProjects.length ? ` (${trashedProjects.length})` : ""}
            </Button>
            {trashOpen && (
              <div
                id="project-trash"
                className="mt-1 max-h-64 space-y-1 overflow-y-auto"
                aria-label="Review collection Trash"
              >
                {trashLoading ? (
                  <Skeleton label="Loading Trash…" lines={2} className="p-3" />
                ) : trashedProjects.length === 0 ? (
                  <div className="px-2">
                    <EmptyState compact title="Trash is empty." />
                  </div>
                ) : (
                  trashedProjects.map((entry) => (
                    <div
                      key={entry.project.id}
                      className="rounded-ui-md border border-line bg-surface p-2"
                    >
                      <p
                        id={`trash-${entry.project.id}`}
                        className="truncate text-ui-meta font-medium text-ink"
                      >
                        {entry.project.name}
                      </p>
                      <p
                        className="mt-0.5 text-ui-meta text-ink-muted"
                        title={dateTimeLabel(entry.deleted_at)}
                      >
                        Moved {relativeTime(entry.deleted_at)}
                      </p>
                      <div className="mt-2 flex flex-wrap gap-2">
                        <Button
                          size="sm"
                          disabled={pending}
                          aria-describedby={`trash-${entry.project.id}`}
                          onClick={() => void restoreProject(entry)}
                        >
                          Restore
                        </Button>
                        <Button
                          size="sm"
                          variant="danger"
                          disabled={pending}
                          aria-describedby={`trash-${entry.project.id}`}
                          onClick={() => void permanentlyDeleteProject(entry)}
                        >
                          Delete permanently…
                        </Button>
                      </div>
                    </div>
                  ))
                )}
              </div>
            )}
          </div>
        </aside>

        <main ref={details} className="min-w-0 flex-1 overflow-auto">
          {error && (
            <Notice
              tone="error"
              role="alert"
              className="m-6"
              title={error.lead}
              action={
                error.retry && (
                  <Button size="sm" onClick={error.retry}>
                    Retry
                  </Button>
                )
              }
            >
              {error.detail}
            </Notice>
          )}
          {warnings.length > 0 && (
            <Notice tone="warning" role="status" className="mx-6 mt-6">
              {warnings.length === 1
                ? "1 collection file couldn’t be read and was skipped."
                : `${warnings.length} collection files couldn’t be read and were skipped.`}
            </Notice>
          )}
          {loading ? (
            <Spinner label="Loading review collections…" />
          ) : selected ? (
            <div className="mx-auto max-w-5xl p-5">
              <div className="flex flex-wrap items-start gap-3">
                <div className="min-w-0 flex-[1_1_12rem]">
                  <h2 className="text-ui-title font-semibold [overflow-wrap:anywhere]">
                    {selected.name}
                  </h2>
                  {selected.description && !editing && (
                    <p className="mt-1 whitespace-pre-wrap text-ui-label text-ink-muted [overflow-wrap:anywhere]">
                      {selected.description}
                    </p>
                  )}
                </div>
                <Button
                  size="sm"
                  disabled={pending}
                  aria-expanded={adding}
                  onClick={() => {
                    setPanel("Reports");
                    setAdding(!adding);
                  }}
                >
                  Add report
                </Button>
                <WorkspaceMenu label="Collection actions">
                  {relatedAvailable && (
                    <MenuItem
                      disabled={pending}
                      onSelect={() => void addRelatedRuns()}
                    >
                      Add reports for same input
                    </MenuItem>
                  )}
                  <MenuItem
                    onSelect={() => setEditing(true)}
                    disabled={pending}
                  >
                    Details…
                  </MenuItem>
                  <MenuItem
                    danger
                    disabled={pending}
                    onSelect={() => void trashSelected()}
                  >
                    Move to Trash
                  </MenuItem>
                </WorkspaceMenu>
              </div>
              {editing && (
                <div className="mt-4">
                  <div className="flex flex-wrap items-start gap-4">
                    <div className="min-w-0 flex-[1_1_19rem]">
                      <TextField
                        label="Collection name"
                        autoFocus
                        disabled={pending}
                        value={editName}
                        onChange={(event) => setEditName(event.target.value)}
                      />
                      <TextField
                        multiline
                        hideLabel
                        label="Collection description"
                        className="mt-3"
                        disabled={pending}
                        value={editDescription}
                        onChange={(event) =>
                          setEditDescription(event.target.value)
                        }
                        placeholder="Add a note about the work, source set, or review goal…"
                        rows={2}
                        inputClassName="resize-y"
                      />
                      <p
                        role="status"
                        aria-live="polite"
                        className="mt-1 text-ui-meta text-ink-muted"
                      >
                        {detailsStatus === "saving"
                          ? "Saving…"
                          : detailsStatus === "failed"
                            ? "Couldn’t save · changes kept"
                            : detailsDirty
                              ? "Unsaved changes"
                              : "Saved"}
                      </p>
                    </div>
                    <div className="flex flex-wrap gap-2">
                      <Button
                        size="sm"
                        disabled={
                          pending ||
                          savingDetails ||
                          !editName.trim() ||
                          (editName === selected.name &&
                            editDescription === selected.description)
                        }
                        onClick={() => void saveDetails()}
                      >
                        Save details
                      </Button>
                      <Button
                        size="sm"
                        variant="quiet"
                        disabled={pending || savingDetails}
                        onClick={async () => {
                          if (await saveDetails()) setEditing(false);
                        }}
                      >
                        Done
                      </Button>
                    </div>
                  </div>
                </div>
              )}
              {/* Both panels stay mounted, so the page places them itself. */}
              <Tabs
                label="Collection contents"
                className="my-4"
                value={panel}
                list={tabs}
                tabs={[
                  { value: "Reports", label: "Reports" },
                  { value: "Findings", label: "Findings" },
                ]}
              />
              <div
                {...tabs.panelProps("Findings")}
                hidden={panel !== "Findings"}
              >
                {visited === selected.id && (
                  <ProjectIssueLedgerPanel
                    onNotesChange={onNotesChange}
                    readOnly={pending}
                    project={selected}
                    runs={runs}
                    onOpenRun={(id, source) => {
                      void openRun(id, source);
                    }}
                  />
                )}
              </div>
              <section
                {...tabs.panelProps("Reports")}
                hidden={panel !== "Reports"}
              >
                {adding &&
                  (availableRuns.length ? (
                    <div className="mb-4">
                      <div className="flex min-w-0 flex-[1_1_16rem] items-center gap-2">
                        <Select
                          size="sm"
                          label="Report to add"
                          className="min-w-0 flex-1"
                          placeholder="Add an existing report…"
                          value={addRunId}
                          onChange={setAddRunId}
                          options={availableRuns.map((run) => ({
                            value: run.run_id,
                            label: `${runLabel(run)} · ${run.profile_name || "Unknown workflow"} · ${dateLabel(run.created)}`,
                          }))}
                        />
                        <Button
                          size="sm"
                          variant="primary"
                          disabled={!addRunId || pending}
                          onClick={() => void setRunMembership(addRunId, true)}
                        >
                          Add
                        </Button>
                      </div>
                    </div>
                  ) : (
                    <EmptyState
                      compact
                      title="No other reports are available in Review history."
                    />
                  ))}
                <div className="border-t border-line">
                  {projectRuns.map(({ runId, run }, index) => (
                    <div
                      key={runId}
                      onContextMenu={reportMenu.onContextMenu({ runId, run })}
                      className={`flex flex-wrap items-center gap-2 px-1 py-3 ${index ? "border-t border-line" : ""}`}
                    >
                      <div className="min-w-0 flex-[1_1_10rem]">
                        {run ? (
                          <button
                            type="button"
                            className="text-left text-ui-body font-medium hover:underline [overflow-wrap:anywhere]"
                            onClick={() => void openRun(run.run_id)}
                          >
                            {runLabel(run)}
                          </button>
                        ) : (
                          <p>Missing report</p>
                        )}
                        <p className="mt-0.5 truncate text-ui-meta text-ink-muted">
                          {run ? (
                            <>
                              {run.profile_name} ·{" "}
                              <time title={dateTimeLabel(run.created)}>
                                {relativeTime(run.created)}
                              </time>{" "}
                              · {runStatusLabel(run.status)}
                            </>
                          ) : (
                            "This review is no longer in Review history."
                          )}
                        </p>
                      </div>
                      <Button
                        size="sm"
                        variant="quiet"
                        aria-description="Remove from this collection and keep in Review history"
                        disabled={pending}
                        onClick={() => void setRunMembership(runId, false)}
                      >
                        Remove
                      </Button>
                    </div>
                  ))}
                  {projectRuns.length === 0 && (
                    <EmptyState title="No reports yet." />
                  )}
                  <ContextMenu
                    menu={reportMenu}
                    label={`Actions for ${
                      reportMenu.target?.run
                        ? runLabel(reportMenu.target.run)
                        : "this report"
                    }`}
                  >
                    {reportMenu.target && (
                      <RunMenuItems
                        actions={{
                          open: reportMenu.target.run
                            ? () => void openRun(reportMenu.target!.runId)
                            : undefined,
                          removeFromCollection: pending
                            ? undefined
                            : () =>
                                void setRunMembership(
                                  reportMenu.target!.runId,
                                  false,
                                ),
                          inputPath:
                            reportMenu.target.run?.input_path || undefined,
                          runId: reportMenu.target.runId,
                        }}
                      />
                    )}
                  </ContextMenu>
                </div>
              </section>
            </div>
          ) : (
            <EmptyState
              title="No review collections yet."
              description="Choose New collection to group reports and follow their findings across reviews."
            />
          )}
        </main>
      </div>
    </div>
  );
}
