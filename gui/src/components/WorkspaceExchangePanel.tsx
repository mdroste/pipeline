import { displayPath } from "../lib/displayPath";
import WorkspaceStorageRetention from "./WorkspaceStorageRetention";
import WorkspaceExchangeConflicts from "./WorkspaceExchangeConflicts";
import { useCallback, useEffect, useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { appEvents } from "../lib/appEvents";
import { router } from "../lib/router";
import { studioClient } from "../lib/studioClient";
import { researchClient } from "../lib/workbench/researchClient";
import { executionClient } from "../lib/workbench/executionClient";
import { recipeClient } from "../lib/workbench/recipeClient";
import { releaseClient } from "../lib/workbench/releaseClient";
import { projectClient, type ProjectHome } from "../lib/projectClient";
import { workbenchErrorMessage } from "../lib/workbenchError";
import { dateTimeLabel } from "../lib/time";
import { Button, Checkbox, EmptyState, Notice, Select, TextField } from "../ui";
import type {
  DraftWorkflow,
  ExchangeConflict,
  ExchangeImportPreview,
  ExchangeInspection,
  ExchangePreview,
  ExchangeSelection,
  ExchangeTarget,
  RecipeRun,
} from "../lib/workbench/releaseTypes";

const RECORD_KINDS: Array<[string, string]> = [
  ["task", "Tasks"],
  ["anchor", "Saved selections"],
  ["response", "Findings and referee responses"],
  ["theory", "Theory notes"],
  ["check", "Theory checks"],
  ["direction", "Research directions"],
  ["experiment", "Experiments"],
  ["specification", "Specifications"],
  ["binding", "Result links"],
  ["series", "Result series"],
  ["literature", "Literature notes"],
  ["bibliography", "Bibliography entries"],
  ["build", "Build configurations"],
  ["checkpoint", "Captured edits"],
  ["application", "Accepted edits"],
];
/** Counts in a preview or package, by kind, as researchers know them. */
const KIND_COUNT_LABELS: Record<string, string> = {
  ...Object.fromEntries(RECORD_KINDS),
  note: "Research notes",
  paper: "Papers",
  source: "Sources",
  execution: "Runs",
  claim: "Claims",
  evidence: "Evidence",
};
const kindCounts = (counts: Record<string, number>) =>
  Object.entries(counts).map(
    ([kind, n]) => `${KIND_COUNT_LABELS[kind] ?? "Other items"}: ${n}`,
  );
const exportedAt = (value: string) => dateTimeLabel(value) || value;
const DEFAULT_KINDS = [
  "task",
  "anchor",
  "response",
  "theory",
  "check",
  "direction",
  "experiment",
  "specification",
  "binding",
  "literature",
  "bibliography",
];
const mib = (bytes: number) =>
  `${(bytes / 1048576).toFixed(bytes < 1048576 ? 2 : 1)} MiB`;

interface Props {
  showStorage?: boolean;
  workspaceId: string;
  sessionId: string | null;
  busy: boolean;
  onAction: (action: () => Promise<void>) => void;
  onError: (message: string) => void;
}

export default function WorkspaceExchangePanel({
  workspaceId,
  showStorage = true,
  sessionId,
  busy,
  onAction,
  onError,
}: Props) {
  const [kinds, setKinds] = useState<string[]>(DEFAULT_KINDS);
  const [includeNotes, setIncludeNotes] = useState(true);
  const [includeSources, setIncludeSources] = useState(true);
  const [includeLedger, setIncludeLedger] = useState(true);
  const [includePdfs, setIncludePdfs] = useState(true);
  const [allPapers, setAllPapers] = useState(true);
  const [allExecutions, setAllExecutions] = useState(false);
  const [preview, setPreview] = useState<ExchangePreview | null>(null);
  const [inspection, setInspection] = useState<ExchangeInspection | null>(null);
  const [targetKind, setTargetKind] = useState<
    "newWorkspace" | "existingWorkspace"
  >("newWorkspace");
  const [targetName, setTargetName] = useState("");
  const [targetRoot, setTargetRoot] = useState<string | null>(null);
  // The preview keeps the package and target it was computed for; Import uses
  // exactly those and stays disabled once the selection differs.
  const [importPreview, setImportPreview] = useState<
    (ExchangeImportPreview & { path: string; target: ExchangeTarget }) | null
  >(null);
  const [conflicts, setConflicts] = useState<ExchangeConflict[]>([]);
  const [home, setHome] = useState<ProjectHome | null>(null);
  const [runs, setRuns] = useState<RecipeRun[]>([]);
  const [draftName, setDraftName] = useState("Research follow-up");
  const [draftTasks, setDraftTasks] = useState<string[]>([]);
  const [draftRuns, setDraftRuns] = useState<string[]>([]);
  const [draft, setDraft] = useState<DraftWorkflow | null>(null);
  // The link to a project created by an import belongs to the notice that
  // announced it; any later notice replaces both.
  const [statusLine, setStatusLine] = useState<{
    notice: string;
    importedProject: { id: string; name: string } | null;
  }>({ notice: "", importedProject: null });
  const { notice, importedProject } = statusLine;
  const setNotice = (
    text: string,
    project: { id: string; name: string } | null = null,
  ) => setStatusLine({ notice: text, importedProject: project });
  // A preview describes one selection; any change to it clears the preview.
  const choose =
    <T,>(set: (value: T) => void) =>
    (value: T) => {
      set(value);
      setPreview(null);
    };

  // Run choices and a draft built from them belong to one conversation.
  useEffect(() => {
    setRuns([]);
    setDraftRuns([]);
    setDraft(null);
  }, [sessionId]);
  // Only what is listed now goes into a draft, so a choice the list no longer
  // shows can't be sent unseen.
  const completedTasks =
    home?.tasks.filter((t) => t.body.status === "completed") ?? [];
  const completedRuns = runs.filter((r) => r.status === "completed");
  const chosenTasks = draftTasks.filter((id) =>
    completedTasks.some((t) => t.id === id),
  );
  const chosenRuns = draftRuns.filter((id) =>
    completedRuns.some((r) => r.id === id),
  );

  const refreshConflicts = useCallback(async () => {
    setConflicts(await releaseClient.listExchangeConflicts(workspaceId));
  }, [workspaceId]);
  useEffect(() => {
    let disposed = false;
    void Promise.all([
      releaseClient.listExchangeConflicts(workspaceId),
      projectClient.home(workspaceId),
      sessionId ? recipeClient.listRecipeRuns(sessionId) : Promise.resolve([]),
    ])
      .then(([c, h, r]) => {
        if (disposed) return;
        setConflicts(c);
        setHome(h);
        setRuns(r);
      })
      .catch((e) => {
        if (!disposed) onError(workbenchErrorMessage(e));
      });
    return () => {
      disposed = true;
    };
  }, [workspaceId, sessionId, onError]);

  const selection = async (): Promise<ExchangeSelection> => {
    const papers = allPapers
      ? await researchClient.listPapers(workspaceId)
      : [];
    const executions = allExecutions
      ? await executionClient.listExecutions(workspaceId)
      : [];
    return {
      includeNotes,
      recordKinds: kinds,
      paperIds: papers.map((p) => p.paper.id),
      executionIds: executions
        .filter((e) => e.outcome === "completed")
        .map((e) => e.id),
      includeSources,
      includeLedger,
      includeCompiledPdfs: includePdfs,
    };
  };
  const toggle = (
    list: string[],
    set: (v: string[]) => void,
    key: string,
    on: boolean,
  ) => set(on ? [...list, key] : list.filter((k) => k !== key));
  const target = (): ExchangeTarget =>
    targetKind === "newWorkspace"
      ? {
          kind: "newWorkspace",
          name:
            targetName.trim() ||
            `${inspection?.workspaceName ?? "Imported"} (imported)`,
          root: targetRoot,
        }
      : { kind: "existingWorkspace", workspaceId };
  const previewMatchesTarget =
    importPreview !== null &&
    importPreview.path === inspection?.path &&
    JSON.stringify(importPreview.target) === JSON.stringify(target());

  return (
    <div className="space-y-5">
      <section>
        <h3 className="ui-section-label">
          Project exchange (coauthor package)
        </h3>
        <p className="mt-1 text-xs text-ink-muted">
          Share selected research and the supporting files it needs in a{" "}
          <code>.pwex</code> package. It excludes conversations, sign-in
          details, command profiles, and raw input data.
        </p>
        <div className="mt-2 grid grid-cols-2 gap-1 text-xs md:grid-cols-3">
          {RECORD_KINDS.map(([key, label]) => (
            <Checkbox
              key={key}
              label={label}
              checked={kinds.includes(key)}
              onChange={(checked) =>
                toggle(kinds, choose(setKinds), key, checked)
              }
            />
          ))}
          <Checkbox
            label="Research notes"
            checked={includeNotes}
            onChange={choose(setIncludeNotes)}
          />
          <Checkbox
            label="Sources"
            checked={includeSources}
            onChange={choose(setIncludeSources)}
          />
          <Checkbox
            label="Claims and evidence"
            checked={includeLedger}
            onChange={choose(setIncludeLedger)}
          />
          <Checkbox
            label="All papers"
            checked={allPapers}
            onChange={choose(setAllPapers)}
          />
          <Checkbox
            label="All completed runs"
            checked={allExecutions}
            onChange={choose(setAllExecutions)}
          />
          <Checkbox
            label="Paper files"
            checked={includePdfs}
            onChange={choose(setIncludePdfs)}
          />
        </div>
        <div className="mt-2 flex flex-wrap gap-2">
          <Button
            size="sm"
            disabled={busy}
            onClick={() =>
              onAction(async () =>
                setPreview(
                  await releaseClient.previewProjectExchange(
                    workspaceId,
                    await selection(),
                  ),
                ),
              )
            }
          >
            Preview package
          </Button>
          <Button
            size="sm"
            disabled={busy}
            onClick={() =>
              onAction(async () => {
                const path = await save({
                  defaultPath: "project-exchange.pwex",
                  filters: [
                    { name: "Project exchange package", extensions: ["pwex"] },
                  ],
                });
                if (!path) return;
                const report = await releaseClient.exportProjectExchange(
                  workspaceId,
                  path,
                  await selection(),
                );
                setNotice(
                  `Exported ${report.objectCount} records and ${report.blobCount} files (${mib(report.bytes)}) to ${displayPath(report.path)}.`,
                );
              })
            }
          >
            Export package…
          </Button>
        </div>
        {preview && (
          <div className="mt-2 rounded border p-2 text-xs">
            <p>
              {preview.objects.length} records including linked material ·{" "}
              {preview.blobCount} files, {mib(preview.blobBytes)}
            </p>
            <ul className="mt-1 list-inside list-disc text-ink-muted">
              {kindCounts(
                preview.objects.reduce<Record<string, number>>(
                  (acc, o) => ({ ...acc, [o.kind]: (acc[o.kind] ?? 0) + 1 }),
                  {},
                ),
              ).map((line) => (
                <li key={line}>{line}</li>
              ))}
            </ul>
            {preview.externalReferences.length > 0 && (
              <Notice tone="warning" className="mt-2">
                {preview.externalReferences.length} referenced items are not
                included: raw data, missing files, or files above the size
                limit.
              </Notice>
            )}
            {preview.limitations.map((l) => (
              <p key={l} className="mt-1 text-ink-muted">
                {l}
              </p>
            ))}
          </div>
        )}
        <div className="mt-3 flex flex-wrap items-center gap-2">
          <Button
            size="sm"
            disabled={busy}
            onClick={() =>
              onAction(async () => {
                const path = await open({
                  multiple: false,
                  filters: [
                    { name: "Project exchange package", extensions: ["pwex"] },
                  ],
                });
                if (typeof path !== "string") return;
                const i = await releaseClient.inspectProjectExchange(path);
                setInspection(i);
                setStatusLine((old) => ({ ...old, importedProject: null }));
                setTargetName(`${i.workspaceName} (imported)`);
                // A package from a sender this project imported before, also
                // from another of the sender's computers, is a round trip:
                // merging matches its records instead of copying them into a
                // new project.
                setTargetKind(
                  i.importedInto.includes(workspaceId) ||
                    (i.sameProjectInto ?? []).includes(workspaceId)
                    ? "existingWorkspace"
                    : "newWorkspace",
                );
                setImportPreview(null);
              })
            }
          >
            Inspect package…
          </Button>
        </div>
        {inspection && (
          <div className="mt-2 space-y-2 rounded border p-2 text-xs">
            <p>
              “{inspection.workspaceName}” exported{" "}
              {exportedAt(inspection.createdAt)}
              {inspection.ownExport ? " from this computer" : ""} ·{" "}
              {kindCounts(inspection.counts).join(", ")} ·{" "}
              {inspection.blobCount} stored file(s), {mib(inspection.blobBytes)}
            </p>
            {inspection.workspaceRoot && (
              <p className="text-ink-muted">
                Original project folder: {displayPath(inspection.workspaceRoot)}
                . Choose its location on this computer when creating a new
                project.
              </p>
            )}
            {inspection.limitations.map((l) => (
              <p key={l} className="text-ink-muted">
                {l}
              </p>
            ))}
            {inspection.importedInto.includes(workspaceId) ? (
              <p className="text-ink-muted">
                This project imported from the same sender before, so the
                package merges into it by default.
              </p>
            ) : (inspection.sameProjectInto ?? []).includes(workspaceId) ? (
              <p className="text-ink-muted">
                This package comes from the same project on another of the
                sender's computers, which this project imported before, so it
                merges into it by default. Items changed on either side are
                listed for review.
              </p>
            ) : (
              (inspection.importedInto.length > 0 ||
                (inspection.sameProjectInto ?? []).length > 0) && (
                <p className="text-ink-muted">
                  Another project imported from the same sender before. To
                  update that copy, import from there.
                </p>
              )
            )}
            <div className="flex flex-wrap items-center gap-2">
              <Select
                size="sm"
                label="Import target"
                value={targetKind}
                onChange={(value) => {
                  setTargetKind(value);
                  setImportPreview(null);
                }}
                options={[
                  {
                    value: "newWorkspace",
                    label: "Into a new separate project",
                  },
                  {
                    value: "existingWorkspace",
                    label: "Merge into this project",
                  },
                ]}
              />
              {targetKind === "newWorkspace" && (
                <>
                  <TextField
                    hideLabel
                    label="New project name"
                    className="min-w-0"
                    value={targetName}
                    onChange={(e) => {
                      setTargetName(e.target.value);
                      setImportPreview(null);
                    }}
                  />
                  <Button
                    size="sm"
                    disabled={busy}
                    onClick={() =>
                      onAction(async () => {
                        const selected = await open({
                          directory: true,
                          multiple: false,
                        });
                        if (typeof selected === "string") {
                          setTargetRoot(selected);
                          setImportPreview(null);
                        }
                      })
                    }
                  >
                    Choose project folder…
                  </Button>
                  <span>
                    {targetRoot
                      ? displayPath(targetRoot)
                      : "A folder is required for the new project."}
                  </span>
                </>
              )}
              <Button
                size="sm"
                disabled={
                  busy || (targetKind === "newWorkspace" && !targetRoot)
                }
                onClick={() =>
                  onAction(async () => {
                    if (targetKind === "newWorkspace" && !targetRoot) return;
                    const previewTarget = target();
                    const result =
                      await releaseClient.previewProjectExchangeImport(
                        inspection.path,
                        previewTarget,
                      );
                    setImportPreview({
                      ...result,
                      path: inspection.path,
                      target: previewTarget,
                    });
                  })
                }
              >
                Preview import
              </Button>
              <Button
                size="sm"
                disabled={busy || !importPreview || !previewMatchesTarget}
                onClick={() =>
                  onAction(async () => {
                    if (!importPreview || !previewMatchesTarget) return;
                    const target = importPreview.target;
                    const report = await releaseClient.importProjectExchange(
                      importPreview.path,
                      target,
                      `exchange-${crypto.randomUUID()}`,
                      importPreview.previewToken,
                    );
                    const into =
                      target.kind === "newWorkspace"
                        ? ` into “${target.name}”`
                        : "";
                    setNotice(
                      `Imported ${report.new + report.remapped} new item(s)${into}; ${report.updated} updated; ${report.identical} identical; ${report.conflicts} conflict(s) recorded for review; ${report.blobs} file contents saved.`,
                      target.kind === "newWorkspace"
                        ? { id: report.workspaceId, name: target.name }
                        : null,
                    );
                    setImportPreview(null);
                    if (target.kind === "newWorkspace") {
                      // The package now belongs to that project: start over
                      // rather than offer to import the same package again.
                      setInspection(null);
                      setTargetRoot(null);
                      setTargetKind("newWorkspace");
                      appEvents.emit("projects-changed", {});
                    }
                    if (report.workspaceId === workspaceId) {
                      appEvents.emit("project-notes-changed", { workspaceId });
                      await refreshConflicts();
                    }
                  })
                }
              >
                Import
              </Button>
            </div>
            {importPreview && previewMatchesTarget && (
              <p>
                {importPreview.new} new · {importPreview.updated} updated
                (changed only by the sender) · {importPreview.remapped} kept
                separate from another copy here · {importPreview.identical}{" "}
                identical (skipped) · {importPreview.conflicts.length}{" "}
                conflict(s) will be recorded and local versions kept.
              </p>
            )}
          </div>
        )}
        <WorkspaceExchangeConflicts
          workspaceId={workspaceId}
          conflicts={conflicts}
          busy={busy}
          onAction={onAction}
          onChanged={refreshConflicts}
        />
      </section>

      {showStorage && (
        <WorkspaceStorageRetention busy={busy} onAction={onAction} />
      )}

      <section>
        <h3 className="ui-section-label">
          Create a review design from saved research steps
        </h3>
        <p className="mt-1 text-xs text-ink-muted">
          Create a review design from completed tasks and saved research
          procedures. Save it, then import it in Review designer to check it and
          preview a run. Complete any listed local analyses separately.
        </p>
        <div className="mt-2 grid gap-2 text-xs md:grid-cols-2">
          <div>
            <p className="font-medium">Completed tasks</p>
            {completedTasks.map((t) => (
              <Checkbox
                key={t.id}
                label={t.body.objective}
                checked={draftTasks.includes(t.id)}
                onChange={(checked) =>
                  toggle(draftTasks, setDraftTasks, t.id, checked)
                }
              />
            ))}
            {!completedTasks.length && (
              <EmptyState compact title="No completed tasks yet." />
            )}
          </div>
          <div>
            <p className="font-medium">Completed steps in this conversation</p>
            {completedRuns.map((r) => (
              <Checkbox
                key={r.id}
                label={r.recipe.name}
                checked={draftRuns.includes(r.id)}
                onChange={(checked) =>
                  toggle(draftRuns, setDraftRuns, r.id, checked)
                }
              />
            ))}
            {!completedRuns.length && (
              <EmptyState compact title="No completed steps yet." />
            )}
          </div>
        </div>
        <div className="mt-2 flex flex-wrap items-center gap-2">
          <TextField
            hideLabel
            label="Draft review name"
            className="min-w-0"
            value={draftName}
            onChange={(e) => setDraftName(e.target.value)}
          />
          <Button
            size="sm"
            disabled={busy || (!chosenTasks.length && !chosenRuns.length)}
            onClick={() =>
              onAction(async () =>
                setDraft(
                  await releaseClient.draftWorkflow({
                    workspaceId,
                    name: draftName,
                    recipeRunIds: chosenRuns,
                    taskIds: chosenTasks,
                    theoryIds: [],
                  }),
                ),
              )
            }
          >
            Draft review
          </Button>
          <Button
            size="sm"
            disabled={busy || !draft}
            onClick={() =>
              onAction(async () => {
                if (!draft) return;
                const saved = await studioClient.exportFile({
                  suggestedName: `${draft.name.replace(/[^A-Za-z0-9]+/g, "-").toLowerCase() || "workflow"}.json`,
                  content: draft.canonicalJson,
                });
                if (!saved) return;
                setNotice(
                  `Saved the draft review “${draft.name}”. Import it from Reviews → Designer to check and preview it.`,
                );
              })
            }
          >
            Save draft…
          </Button>
        </div>
        {draft && (
          <div className="mt-2 rounded border p-2 text-xs">
            <p>
              {draft.name} · {draft.steps.length} drafted step
              {draft.steps.length === 1 ? "" : "s"} plus consolidation
            </p>
            <ul className="list-inside list-disc">
              {draft.steps.map((s) => (
                <li key={s.id}>
                  {s.label} <span className="text-ink-muted">({s.source})</span>
                </li>
              ))}
            </ul>
            {draft.unsupported.length > 0 && (
              <Notice
                tone="warning"
                className="mt-2"
                title="Complete these steps separately before running the review."
              >
                <ul className="list-inside list-disc">
                  {draft.unsupported.map((u) => (
                    <li key={u}>{u}</li>
                  ))}
                </ul>
              </Notice>
            )}
            {draft.notes.map((n) => (
              <p key={n} className="mt-1 text-ink-muted">
                {n}
              </p>
            ))}
          </div>
        )}
      </section>
      <p role="status" className="text-xs">
        {notice}
        {importedProject && (
          <>
            {" "}
            <Button
              size="sm"
              variant="link"
              onClick={() =>
                void router.navigate({
                  page: "workspace",
                  projectId: importedProject.id,
                  surface: "project",
                })
              }
            >
              Open “{importedProject.name}”
            </Button>
          </>
        )}
      </p>
    </div>
  );
}
