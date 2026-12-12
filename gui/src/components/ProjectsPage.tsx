import "../ui/page.css";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { reviewCollectionClient } from "../lib/reviewCollectionClient";
import { reviewHistoryClient } from "../lib/reviewHistoryClient";
import type { Project, TrashedProject } from "../lib/reviewCollectionTypes";
import type { RunSummary } from "../lib/reviewTypes";
import { listedRunStatus } from "../lib/reportPresentation";
import { router } from "../lib/router";
import ProjectIssueLedgerPanel from "./ProjectIssueLedgerPanel";
import { confirmDialog, notify } from "./DialogService";
import type { ArtifactSelectionTarget } from "../lib/artifactTypes";
import ReportIssueLink from "./ReportIssueLink";
import RunMenuItems from "./RunMenuItems";
import { ContextMenu, useContextMenu } from "../ui/ContextMenu";

interface Props {
  onDirtyChange?: (dirty: boolean) => void;
  onSaveHandlerChange?: (save: (() => Promise<boolean>) | null) => void;
  onOpenRun: (runId: string, source?: ArtifactSelectionTarget) => void;
}

function formatDate(value: string): string {
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? value : date.toLocaleDateString();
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
  const [error, setError] = useState<string | null>(null);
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
      setProjects(projectResponse.projects);
      setWarnings(projectResponse.warnings);
      setRuns(runResponse);
      setSelectedId((current) =>
        current &&
        projectResponse.projects.some((project) => project.id === current)
          ? current
          : (projectResponse.projects[0]?.id ?? null),
      );
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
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
      setError(caught instanceof Error ? caught.message : String(caught));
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
            setError(
              "Enter a project name before leaving. Your changes have been kept.",
            );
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
        setError(
          `${caught instanceof Error ? caught.message : String(caught)}. Your changes have been kept. Retry Save details to continue.`,
        );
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
      setError(
        "Wait for the collection changes to finish saving before leaving.",
      );
      return false;
    }
    if (notesRef.current === "clean") return true;
    return confirmDialog(
      "Leave this collection and discard unsaved finding notes?",
      {
        confirmLabel: "Discard and leave",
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
      setError(caught instanceof Error ? caught.message : String(caught));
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
      setError(caught instanceof Error ? caught.message : String(caught));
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
      setError(caught instanceof Error ? caught.message : String(caught));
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
        `Move the review collection “${selected.name}” to Trash? Its reports will be kept, and the collection can be restored.`,
        {
          title: "Move collection to Trash",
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
      setError(caught instanceof Error ? caught.message : String(caught));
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
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setPending(false);
    }
  };

  const permanentlyDeleteProject = async (entry: TrashedProject) => {
    if (
      !(await confirmDialog(
        `Permanently delete the review collection “${entry.project.name}” and its issue history? Reports will remain. This cannot be undone.`,
        {
          title: "Delete collection forever",
          confirmLabel: "Delete forever",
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
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setPending(false);
    }
  };

  return (
    <div className="ui-layout-workspace flex h-full min-h-0 bg-surface">
      <aside className="flex w-[clamp(12rem,30%,18rem)] shrink-0 flex-col overflow-y-auto border-r border-line bg-sunken">
        <div className="ui-workspace-header flex flex-wrap items-center gap-3 !px-4">
          <div className="min-w-0 flex-[1_1_10rem]">
            <h1 className="ui-workspace-title">Review collections</h1>
            <p className="mt-0.5 text-xs text-ink-muted">
              Track reports and findings over time.
            </p>
          </div>
          <button
            type="button"
            onClick={() => setCreating((value) => !value)}
            className="ui-button ui-button--sm ui-button--primary"
          >
            New
          </button>
        </div>
        {creating && (
          <div className="space-y-2 border-b border-gray-200 p-4 dark:border-gray-800">
            <input
              autoFocus
              aria-label="New collection name"
              value={createName}
              onChange={(event) => setCreateName(event.target.value)}
              placeholder="Collection name"
              className="ui-input w-full"
            />
            <textarea
              aria-label="New collection description"
              value={createDescription}
              onChange={(event) => setCreateDescription(event.target.value)}
              placeholder="Optional note"
              rows={2}
              className="w-full resize-none rounded-lg border border-gray-300 bg-white px-3 py-2 text-ui-label dark:border-gray-700 dark:bg-gray-900"
            />
            <div className="flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setCreating(false)}
                className="px-2 py-1 text-ui-label text-gray-500"
              >
                Cancel
              </button>
              <button
                type="button"
                disabled={!createName.trim() || pending}
                onClick={() => void createProject()}
                className="ui-button ui-button--primary ui-button--sm"
              >
                Create
              </button>
            </div>
          </div>
        )}
        <div className="min-h-24 flex-1 overflow-auto p-2">
          {projects.map((project) => (
            <button
              type="button"
              key={project.id}
              disabled={pending}
              aria-current={project.id === selectedId ? "page" : undefined}
              onClick={() => void selectProject(project.id)}
              className={`mb-1 w-full rounded-lg px-3 py-2.5 text-left ${
                project.id === selectedId
                  ? "bg-white shadow-sm ring-1 ring-gray-200 dark:bg-gray-800 dark:ring-gray-700"
                  : "hover:bg-white/70 dark:hover:bg-gray-900"
              }`}
            >
              <span className="block truncate text-sm font-medium text-gray-900 dark:text-gray-100">
                {project.name}
              </span>
              <span className="mt-0.5 block text-ui-meta text-ink-muted">
                {project.run_ids.length} run
                {project.run_ids.length === 1 ? "" : "s"} ·{" "}
                {formatDate(project.updated)}
              </span>
            </button>
          ))}
          {!loading && projects.length === 0 && (
            <p className="px-3 py-8 text-center text-xs leading-5 text-ink-muted">
              Create a review collection, then add reports from your saved
              history.
            </p>
          )}
        </div>
        <div className="border-t border-gray-200 p-2 dark:border-gray-800">
          <button
            type="button"
            aria-expanded={trashOpen}
            aria-controls="project-trash"
            onClick={() => setTrashOpen((value) => !value)}
            className="w-full rounded-lg px-3 py-2 text-left text-ui-label text-gray-600 hover:bg-white dark:text-gray-400 dark:hover:bg-gray-900"
          >
            Trash{trashedProjects.length ? ` (${trashedProjects.length})` : ""}
          </button>
          {trashOpen && (
            <div
              id="project-trash"
              className="mt-1 max-h-64 space-y-1 overflow-y-auto"
              aria-label="Review collection Trash"
            >
              {trashLoading ? (
                <p className="px-3 py-2 text-xs text-gray-500">
                  Loading Trash…
                </p>
              ) : trashedProjects.length === 0 ? (
                <p className="px-3 py-2 text-xs text-gray-500">
                  Trash is empty.
                </p>
              ) : (
                trashedProjects.map((entry) => (
                  <div
                    key={entry.project.id}
                    className="rounded-lg border border-gray-200 bg-white p-2 dark:border-gray-800 dark:bg-gray-900"
                  >
                    <p className="truncate text-xs font-medium text-gray-900 dark:text-gray-100">
                      {entry.project.name}
                    </p>
                    <p className="mt-0.5 text-ui-meta text-gray-500">
                      Moved {formatDate(entry.deleted_at)}
                    </p>
                    <div className="mt-1 flex gap-2">
                      <button
                        type="button"
                        disabled={pending}
                        onClick={() => void restoreProject(entry)}
                        className="text-ui-label text-gray-700 disabled:opacity-40 dark:text-gray-300"
                      >
                        Restore
                      </button>
                      <button
                        type="button"
                        disabled={pending}
                        onClick={() => void permanentlyDeleteProject(entry)}
                        className="text-ui-label text-danger disabled:opacity-40"
                      >
                        Delete forever
                      </button>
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
          <div role="alert" className="m-6 ui-notice ui-notice--error">
            {error}
            <ReportIssueLink />
          </div>
        )}
        {warnings.length > 0 && (
          <div
            role="status"
            className="mx-6 mt-6 rounded-lg border border-warning bg-warning-soft p-3 text-xs text-warning"
          >
            {warnings.length} collection file
            {warnings.length === 1 ? " was" : "s were"} skipped because it could
            not be read.
          </div>
        )}
        {loading ? (
          <div className="flex h-full items-center justify-center text-sm text-gray-400">
            Loading review collections…
          </div>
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
                  className="mt-1 w-full border-0 border-b border-transparent bg-transparent px-0 py-1 text-2xl font-semibold text-gray-950 outline-none focus:border-gray-300 dark:text-gray-50 dark:focus:border-gray-700"
                />
                <textarea
                  aria-label="Collection description"
                  disabled={pending}
                  value={editDescription}
                  onChange={(event) => setEditDescription(event.target.value)}
                  placeholder="Add a note about the work, source set, or review goal…"
                  rows={2}
                  className="mt-3 w-full resize-y rounded-lg border border-gray-200 bg-gray-50 px-3 py-2 text-sm text-gray-700 dark:border-gray-800 dark:bg-gray-900 dark:text-gray-300"
                />
                <p
                  role="status"
                  aria-live="polite"
                  className="mt-1 text-ui-meta text-ink-muted"
                >
                  {detailsStatus === "saving"
                    ? "Saving…"
                    : detailsStatus === "failed"
                      ? "Save failed · changes kept"
                      : detailsDirty
                        ? "Unsaved changes"
                        : "Saved"}
                </p>
              </div>
              <div className="flex flex-wrap gap-2">
                <button
                  type="button"
                  disabled={
                    pending ||
                    savingDetails ||
                    !editName.trim() ||
                    (editName === selected.name &&
                      editDescription === selected.description)
                  }
                  onClick={() => void saveDetails()}
                  className="rounded-lg border border-gray-300 px-3 py-1.5 text-ui-label font-medium text-gray-700 disabled:opacity-40 dark:border-gray-700 dark:text-gray-300"
                >
                  Save details
                </button>
                <button
                  type="button"
                  disabled={pending}
                  onClick={() => void deleteSelected()}
                  className="rounded-lg px-3 py-1.5 text-ui-label text-danger disabled:opacity-40"
                >
                  Delete collection
                </button>
              </div>
            </div>

            <div className="mt-10 border-t border-gray-200 pt-8 dark:border-gray-800">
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

            <section className="mt-10 border-t border-gray-200 pt-8 dark:border-gray-800">
              <div className="flex flex-col gap-3">
                <div>
                  <h2 className="text-sm font-semibold text-gray-900 dark:text-gray-100">
                    Reports
                  </h2>
                  <p className="mt-0.5 text-xs text-ink-muted">
                    Adding a report keeps the saved version. A report can belong
                    to several collections.
                  </p>
                </div>
                <div className="flex flex-wrap items-center gap-2">
                  {projectRuns.some(({ run }) => run) && (
                    <button
                      type="button"
                      disabled={
                        pending ||
                        !availableRuns.some((run) =>
                          projectRuns.some(({ run: member }) =>
                            member ? sameInputLineage(member, run) : false,
                          ),
                        )
                      }
                      onClick={() => void addRelatedRuns()}
                      className="rounded-lg border border-gray-300 px-2.5 py-1.5 text-ui-label text-gray-600 disabled:opacity-40 dark:border-gray-700 dark:text-gray-400"
                    >
                      Add reports for same input
                    </button>
                  )}
                  <div className="flex min-w-0 flex-[1_1_16rem] items-center gap-2">
                    <select
                      aria-label="Report to add"
                      value={addRunId}
                      onChange={(event) => setAddRunId(event.target.value)}
                      className="min-w-0 flex-1 rounded-lg border border-gray-300 bg-white px-2.5 py-1.5 text-ui-label dark:border-gray-700 dark:bg-gray-900"
                    >
                      <option value="">Add an existing report…</option>
                      {availableRuns.map((run) => (
                        <option key={run.run_id} value={run.run_id}>
                          {runLabel(run)} · {formatDate(run.created)}
                        </option>
                      ))}
                    </select>
                    <button
                      type="button"
                      disabled={!addRunId || pending}
                      onClick={() => void setRunMembership(addRunId, true)}
                      className="ui-button ui-button--primary ui-button--sm"
                    >
                      Add
                    </button>
                  </div>
                </div>
              </div>

              <div className="mt-4 overflow-hidden rounded-xl border border-gray-200 dark:border-gray-800">
                {projectRuns.map(({ runId, run }, index) => (
                  <div
                    key={runId}
                    onContextMenu={reportMenu.onContextMenu({ runId, run })}
                    className={`flex flex-wrap items-center gap-2 px-4 py-3 ${index ? "border-t border-gray-200 dark:border-gray-800" : ""}`}
                  >
                    <div className="min-w-0 flex-[1_1_10rem]">
                      <p className="truncate text-sm font-medium text-gray-900 dark:text-gray-100">
                        {run ? runLabel(run) : runId}
                      </p>
                      <p className="mt-0.5 truncate text-xs text-ink-muted">
                        {run
                          ? `${run.profile_name} · ${formatDate(run.created)} · ${listedRunStatus(run.status)}`
                          : "Report no longer exists"}
                      </p>
                    </div>
                    {run && (
                      <button
                        type="button"
                        onClick={() => void openRun(run.run_id)}
                        className="rounded-lg border border-gray-300 px-2.5 py-1 text-ui-label dark:border-gray-700"
                      >
                        Open
                      </button>
                    )}
                    <button
                      type="button"
                      disabled={pending}
                      onClick={() => void setRunMembership(runId, false)}
                      className="px-2 py-1 text-ui-label text-gray-500 disabled:opacity-40"
                    >
                      Remove
                    </button>
                  </div>
                ))}
                {projectRuns.length === 0 && (
                  <p className="px-4 py-10 text-center text-sm text-ink-muted">
                    No reports have been added yet.
                  </p>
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
          <div className="flex h-full items-center justify-center text-sm text-ink-muted">
            Create a review collection to begin.
          </div>
        )}
      </main>
    </div>
  );
}
