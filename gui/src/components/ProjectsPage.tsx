import "../ui/page.css";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { reviewCollectionClient } from "../lib/reviewCollectionClient";
import { reviewHistoryClient } from "../lib/reviewHistoryClient";
import type { Project, TrashedProject } from "../lib/reviewCollectionTypes";
import type { RunSummary } from "../lib/reviewTypes";
import { runStatusLabel } from "../lib/reportPresentation";
import { router } from "../lib/router";
import ProjectIssueLedgerPanel from "./ProjectIssueLedgerPanel";
import { confirmDialog, notify } from "./DialogService";
import type { ArtifactSelectionTarget } from "../lib/artifactTypes";
import ReportIssueLink from "./ReportIssueLink";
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
import PageHeader from "../ui/PageHeader";
import { dateLabel, relativeTime } from "../lib/time";
import { workbenchErrorMessage } from "../lib/workbenchError";

interface Props {
  onDirtyChange?: (dirty: boolean) => void;
  onSaveHandlerChange?: (save: (() => Promise<boolean>) | null) => void;
  onOpenRun: (runId: string, source?: ArtifactSelectionTarget) => void;
}

/** A failure shown above the collection: what failed, why, and a retry. */
interface PageError {
  lead: string;
  detail?: string;
  retry?: () => void;
}

const reports = (count: number) => `${count} report${count === 1 ? "" : "s"}`;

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
  const fail = (lead: string, caught: unknown, retry?: () => void) =>
    setError({ lead, detail: workbenchErrorMessage(caught), retry });
  const reportMenu = useContextMenu<{
    runId: string;
    run: RunSummary | null;
  }>();
  const [creating, setCreating] = useState(false);
  const [createName, setCreateName] = useState("");
  const [createDescription, setCreateDescription] = useState("");
  const [editName, setEditName] = useState("");
  const [editDescription, setEditDescription] = useState("");
  const details = useRef<HTMLElement>(null);
  const draftProjectId = useRef<string | null>(null);
  const saveInFlight = useRef<Promise<boolean> | null>(null);
  const selectionSequence = useRef(0);
  const detailsTimer = useRef<number | null>(null);
  const [savingDetails, setSavingDetails] = useState(false);
  const [notes, setNotes] = useState<"clean" | "dirty" | "saving">("clean");
  const notesRef = useRef(notes);
  const onNotesChange = useCallback((state: typeof notes) => {
    notesRef.current = state;
    setNotes(state);
  }, []);
  const [addRunId, setAddRunId] = useState("");
  const [detailsStatus, setDetailsStatus] = useState<
    "saved" | "saving" | "unsaved" | "failed"
  >("saved");
  const [trashOpen, setTrashOpen] = useState(false);
  const [trashedProjects, setTrashedProjects] = useState<TrashedProject[]>([]);
  const [trashLoading, setTrashLoading] = useState(false);

  const refresh = async () => {
    setLoading(true);
    setError(null);
    try {
      const [projectResponse, runResponse] = await Promise.all([
        reviewCollectionClient.list(),
        reviewHistoryClient.list(),
      ]);
      // A project's Revision list is kept with the project, not here.
      const collections = projectResponse.projects.filter(
        (project) => !project.revision_list,
      );
      setProjects(collections);
      setWarnings(projectResponse.warnings);
      setRuns(runResponse);
      setSelectedId((current) =>
        current && collections.some((project) => project.id === current)
          ? current
          : (collections[0]?.id ?? null),
      );
    } catch (caught) {
      fail("Couldn't load review collections.", caught, () => void refresh());
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    void refresh();
  }, []);

  const refreshTrash = async () => {
    setTrashLoading(true);
    try {
      setTrashedProjects(await reviewCollectionClient.trashed());
    } catch (caught) {
      fail("Couldn't load Trash.", caught, () => void refreshTrash());
    } finally {
      setTrashLoading(false);
    }
  };

  useEffect(() => {
    if (trashOpen) void refreshTrash();
  }, [trashOpen]);

  useEffect(() => {
    if (details.current) details.current.scrollTop = 0;
  }, [selectedId]);

  const selected =
    projects.find((project) => project.id === selectedId) ?? null;
  const detailsDirty =
    Boolean(selected) &&
    draftProjectId.current === selected?.id &&
    (editName !== selected?.name || editDescription !== selected?.description);
  const detailsRef = useRef({ selected, editName, editDescription });
  detailsRef.current = { selected, editName, editDescription };
  useEffect(() => {
    draftProjectId.current = selected?.id ?? null;
    setEditName(selected?.name ?? "");
    setEditDescription(selected?.description ?? "");
    setAddRunId("");
    setDetailsStatus("saved");
  }, [selected?.id]);

  // Autosave, explicit Save, collection switching, and route leaving share one
  // write. Edits made during a write are drained in order before leaving.
  const saveDetails = useCallback((): Promise<boolean> => {
    if (detailsTimer.current !== null)
      window.clearTimeout(detailsTimer.current);
    detailsTimer.current = null;
    if (saveInFlight.current) return saveInFlight.current;
    const save = async () => {
      setSavingDetails(true);
      try {
        for (;;) {
          const draft = detailsRef.current;
          const record = draft.selected;
          if (!record || draftProjectId.current !== record.id) return true;
          if (
            draft.editName === record.name &&
            draft.editDescription === record.description
          )
            return true;
          if (!draft.editName.trim()) {
            setDetailsStatus("failed");
            setError({
              lead: "Couldn't save the collection.",
              detail: "Enter a collection name. Your changes have been kept.",
            });
            return false;
          }
          setDetailsStatus("saving");
          setError(null);
          const updated = await reviewCollectionClient.update({
            id: record.id,
            name: draft.editName,
            description: draft.editDescription,
          });
          setProjects((current) =>
            current.map((project) =>
              project.id === updated.id ? updated : project,
            ),
          );
          const latest = detailsRef.current;
          if (latest.selected?.id !== record.id) return false;
          // Accept normalization only if the user has not edited that field
          // since this write began. Never replace a newer draft with a response.
          const name =
            latest.editName === draft.editName ? updated.name : latest.editName;
          const description =
            latest.editDescription === draft.editDescription
              ? updated.description
              : latest.editDescription;
          detailsRef.current = {
            selected: updated,
            editName: name,
            editDescription: description,
          };
          setEditName(name);
          setEditDescription(description);
          setDetailsStatus(
            name === updated.name && description === updated.description
              ? "saved"
              : "unsaved",
          );
        }
      } catch (caught) {
        setDetailsStatus("failed");
        setError({
          lead: "Couldn't save the collection.",
          detail: `${workbenchErrorMessage(caught)} Your changes have been kept.`,
          retry: () => void saveDetails(),
        });
        return false;
      } finally {
        setSavingDetails(false);
      }
    };
    const operation = save();
    saveInFlight.current = operation;
    void operation.finally(() => {
      if (saveInFlight.current === operation) saveInFlight.current = null;
    });
    return operation;
  }, []);

  useEffect(() => {
    if (draftProjectId.current !== selected?.id || !detailsDirty) return;
    setDetailsStatus("unsaved");
    detailsTimer.current = window.setTimeout(() => {
      void saveDetails();
    }, 700);
    return () => {
      if (detailsTimer.current !== null)
        window.clearTimeout(detailsTimer.current);
    };
    // A failed save waits for an edit or explicit retry, not an automatic loop.
  }, [editName, editDescription, selected?.id, saveDetails]);

  const saveProject = useCallback(async () => {
    if (!(await saveDetails())) return false;
    if (notesRef.current === "saving") {
      setError({
        lead: "Couldn't leave this collection yet.",
        detail: "Wait for the finding notes to finish saving.",
      });
      return false;
    }
    if (notesRef.current === "clean") return true;
    return confirmDialog(
      "Your notes on findings in this collection haven't been saved.",
      {
        title: "Discard unsaved notes?",
        confirmLabel: "Discard and leave",
        cancelLabel: "Keep editing",
        destructive: true,
      },
    );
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
      fail("Couldn't create the collection.", caught);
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
    } catch (caught) {
      fail(
        included ? "Couldn't add the report." : "Couldn't remove the report.",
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
      fail("Couldn't add every report for the same input.", caught);
    } finally {
      // Reports added before a failure are saved, so the page shows them.
      if (updated !== selected) replaceProject(updated);
      setPending(false);
    }
  };

  const deleteSelected = async () => {
    if (!selected || pending) return;
    if (
      !(await confirmDialog(
        "Its reports are kept, and you can restore the collection from Trash.",
        {
          title: `Move “${selected.name}” to Trash?`,
          confirmLabel: "Move to Trash",
          destructive: true,
        },
      ))
    )
      return;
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
      notify("Review collection moved to Trash.", "success");
      if (trashOpen) void refreshTrash();
    } catch (caught) {
      fail("Couldn't move the collection to Trash.", caught);
    } finally {
      setPending(false);
    }
  };

  const restoreProject = async (entry: TrashedProject) => {
    if (!(await saveProject())) return;
    setPending(true);
    setError(null);
    try {
      await reviewCollectionClient.restore({ id: entry.project.id });
      notify("Review collection restored.", "success");
      await Promise.all([refresh(), refreshTrash()]);
      setSelectedId(entry.project.id);
    } catch (caught) {
      fail("Couldn't restore the collection.", caught);
    } finally {
      setPending(false);
    }
  };

  const permanentlyDeleteProject = async (entry: TrashedProject) => {
    if (
      !(await confirmDialog(
        "The collection and its finding history are deleted. Its reports stay in your history. This can't be undone.",
        {
          title: `Permanently delete “${entry.project.name}”?`,
          confirmLabel: "Delete permanently",
          destructive: true,
        },
      ))
    )
      return;
    if (!(await saveDetails())) return;
    setPending(true);
    setError(null);
    try {
      await reviewCollectionClient.remove({
        id: entry.project.id,
      });
      notify("Review collection permanently deleted.", "success");
      await refreshTrash();
    } catch (caught) {
      fail("Couldn't delete the collection.", caught);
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
        description="Track reports and findings over time."
        action={
          <Button
            variant="primary"
            aria-expanded={creating}
            aria-controls="new-collection"
            onClick={() => setCreating((value) => !value)}
          >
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
                className={`mb-1 w-full rounded-lg px-3 py-2.5 text-left ${
                  project.id === selectedId
                    ? "bg-raised shadow-ui-1 ring-1 ring-line"
                    : "hover:bg-surface"
                }`}
              >
                <span className="block truncate text-sm font-medium text-ink">
                  {project.name}
                </span>
                <span className="mt-0.5 block text-ui-meta text-ink-muted">
                  {reports(project.run_ids.length)} ·{" "}
                  {relativeTime(project.updated)}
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
                      className="rounded-lg border border-line bg-surface p-2"
                    >
                      <p
                        id={`trash-${entry.project.id}`}
                        className="truncate text-xs font-medium text-ink"
                      >
                        {entry.project.name}
                      </p>
                      <p className="mt-0.5 text-ui-meta text-ink-muted">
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
                          Delete permanently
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
              <ReportIssueLink />
            </Notice>
          )}
          {warnings.length > 0 && (
            <Notice tone="warning" role="status" className="mx-6 mt-6">
              {warnings.length === 1
                ? "1 collection file couldn't be read and was skipped."
                : `${warnings.length} collection files couldn't be read and were skipped.`}
            </Notice>
          )}
          {loading ? (
            <Spinner label="Loading review collections…" />
          ) : selected ? (
            <div className="mx-auto max-w-5xl p-[clamp(1rem,4%,2rem)]">
              <div className="flex flex-wrap items-start gap-4">
                <div className="min-w-0 flex-[1_1_19rem]">
                  <label
                    className="text-ui-label font-medium text-ink-muted"
                    htmlFor="project-name"
                  >
                    Collection name
                  </label>
                  <input
                    id="project-name"
                    disabled={pending}
                    value={editName}
                    onChange={(event) => setEditName(event.target.value)}
                    className="mt-1 w-full border-0 border-b border-transparent bg-transparent px-0 py-1 text-2xl font-semibold text-ink outline-none focus:border-line-strong"
                  />
                  <TextField
                    multiline
                    hideLabel
                    label="Collection description"
                    className="mt-3"
                    disabled={pending}
                    value={editDescription}
                    onChange={(event) => setEditDescription(event.target.value)}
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
                        ? "Couldn't save · changes kept"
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
                    variant="danger"
                    disabled={pending}
                    onClick={() => void deleteSelected()}
                  >
                    Move to Trash
                  </Button>
                </div>
              </div>

              <div className="mt-10 border-t border-line pt-8">
                <ProjectIssueLedgerPanel
                  onNotesChange={onNotesChange}
                  readOnly={pending}
                  project={selected}
                  runs={runs}
                  onOpenRun={(id, source) => {
                    void openRun(id, source);
                  }}
                />
              </div>

              <section className="mt-10 border-t border-line pt-8">
                <div className="flex flex-col gap-3">
                  <div>
                    <h2 className="text-sm font-semibold text-ink">Reports</h2>
                    <p className="mt-0.5 text-xs text-ink-muted">
                      Adding a report keeps the saved version. A report can
                      belong to several collections.
                    </p>
                  </div>
                  <div className="flex flex-wrap items-center gap-2">
                    {projectRuns.some(({ run }) => run) && (
                      <Button
                        size="sm"
                        disabled={pending || !relatedAvailable}
                        onClick={() => void addRelatedRuns()}
                      >
                        Add reports for same input
                      </Button>
                    )}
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
                          label: `${runLabel(run)} · ${dateLabel(run.created)}`,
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
                </div>

                <div className="mt-4 overflow-hidden rounded-xl border border-line">
                  {projectRuns.map(({ runId, run }, index) => (
                    <div
                      key={runId}
                      onContextMenu={reportMenu.onContextMenu({ runId, run })}
                      className={`flex flex-wrap items-center gap-2 px-4 py-3 ${index ? "border-t border-line" : ""}`}
                    >
                      <div className="min-w-0 flex-[1_1_10rem]">
                        <p className="truncate text-sm font-medium text-ink">
                          {run ? runLabel(run) : "Missing report"}
                        </p>
                        <p className="mt-0.5 truncate text-xs text-ink-muted">
                          {run
                            ? `${run.profile_name} · ${dateLabel(run.created)} · ${runStatusLabel(run.status)}`
                            : "This report is no longer in your history."}
                        </p>
                      </div>
                      {run && (
                        <Button
                          size="sm"
                          onClick={() => void openRun(run.run_id)}
                        >
                          Open
                        </Button>
                      )}
                      <Button
                        size="sm"
                        variant="quiet"
                        disabled={pending}
                        onClick={() => void setRunMembership(runId, false)}
                      >
                        Remove
                      </Button>
                    </div>
                  ))}
                  {projectRuns.length === 0 && (
                    <EmptyState
                      title="No reports yet."
                      description="Add a report from your history above."
                    />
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
