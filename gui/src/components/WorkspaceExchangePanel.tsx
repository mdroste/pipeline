import { displayPath } from "../lib/displayPath";
import WorkspaceStorageRetention from "./WorkspaceStorageRetention";
import { useCallback, useEffect, useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { studioClient } from "../lib/studioClient";
import { researchClient } from "../lib/workbench/researchClient";
import { executionClient } from "../lib/workbench/executionClient";
import { recipeClient } from "../lib/workbench/recipeClient";
import { releaseClient } from "../lib/workbench/releaseClient";
import { projectClient, type ProjectHome } from "../lib/projectClient";
import { workbenchErrorMessage } from "../lib/workbenchError";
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

const button =
  "rounded border px-3 py-1.5 text-xs hover:bg-gray-50 disabled:opacity-40 dark:border-neutral-700 dark:hover:bg-neutral-800";
const input =
  "rounded border bg-transparent px-2 py-1 text-xs dark:border-neutral-700";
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
  const [notice, setNotice] = useState("");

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
        <h3 className="text-xs font-semibold uppercase tracking-wide text-gray-500">
          Project exchange (coauthor package)
        </h3>
        <p className="mt-1 text-xs text-gray-500">
          Share selected research and the supporting files it needs in a{" "}
          <code>.pwex</code> package. It excludes conversations, sign-in
          details, command profiles, and raw input data.
        </p>
        <div className="mt-2 grid grid-cols-2 gap-1 text-xs md:grid-cols-3">
          {RECORD_KINDS.map(([key, label]) => (
            <label key={key} className="flex gap-2">
              <input
                type="checkbox"
                checked={kinds.includes(key)}
                onChange={(e) => toggle(kinds, setKinds, key, e.target.checked)}
              />
              {label}
            </label>
          ))}
          <label className="flex gap-2">
            <input
              type="checkbox"
              checked={includeNotes}
              onChange={(e) => setIncludeNotes(e.target.checked)}
            />
            Research notes
          </label>
          <label className="flex gap-2">
            <input
              type="checkbox"
              checked={includeSources}
              onChange={(e) => setIncludeSources(e.target.checked)}
            />
            Sources
          </label>
          <label className="flex gap-2">
            <input
              type="checkbox"
              checked={includeLedger}
              onChange={(e) => setIncludeLedger(e.target.checked)}
            />
            Claims and evidence
          </label>
          <label className="flex gap-2">
            <input
              type="checkbox"
              checked={allPapers}
              onChange={(e) => setAllPapers(e.target.checked)}
            />
            All papers
          </label>
          <label className="flex gap-2">
            <input
              type="checkbox"
              checked={allExecutions}
              onChange={(e) => setAllExecutions(e.target.checked)}
            />
            All completed executions
          </label>
          <label className="flex gap-2">
            <input
              type="checkbox"
              checked={includePdfs}
              onChange={(e) => setIncludePdfs(e.target.checked)}
            />
            Paper files
          </label>
        </div>
        <div className="mt-2 flex flex-wrap gap-2">
          <button
            type="button"
            className={button}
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
          </button>
          <button
            type="button"
            className={button}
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
                  `Exported ${report.objectCount} records and ${report.blobCount} files (${mib(report.bytes)}) to ${report.path}.`,
                );
              })
            }
          >
            Export package…
          </button>
        </div>
        {preview && (
          <div className="mt-2 rounded border p-2 text-xs dark:border-neutral-800">
            <p>
              {preview.objects.length} records including linked material ·{" "}
              {preview.blobCount} files, {mib(preview.blobBytes)}
            </p>
            <ul className="mt-1 list-inside list-disc text-gray-600 dark:text-gray-400">
              {Object.entries(
                preview.objects.reduce<Record<string, number>>(
                  (acc, o) => ({ ...acc, [o.kind]: (acc[o.kind] ?? 0) + 1 }),
                  {},
                ),
              ).map(([k, n]) => (
                <li key={k}>
                  {k}: {n}
                </li>
              ))}
            </ul>
            {preview.externalReferences.length > 0 && (
              <p className="mt-1 text-warning">
                {preview.externalReferences.length} referenced items are not
                included: raw data, missing files, or files above the size
                limit.
              </p>
            )}
            {preview.limitations.map((l) => (
              <p key={l} className="mt-1 text-gray-600 dark:text-gray-400">
                {l}
              </p>
            ))}
          </div>
        )}
        <div className="mt-3 flex flex-wrap items-center gap-2">
          <button
            type="button"
            className={button}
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
                setTargetName(`${i.workspaceName} (imported)`);
                // A package from a sender this project imported before is a
                // round trip: merging matches its records instead of copying
                // them into a new project.
                setTargetKind(
                  i.importedInto.includes(workspaceId)
                    ? "existingWorkspace"
                    : "newWorkspace",
                );
                setImportPreview(null);
              })
            }
          >
            Inspect package…
          </button>
        </div>
        {inspection && (
          <div className="mt-2 space-y-2 rounded border p-2 text-xs dark:border-neutral-800">
            <p>
              “{inspection.workspaceName}” exported {inspection.createdAt}
              {inspection.ownExport ? " from this computer" : ""} ·{" "}
              {Object.entries(inspection.counts)
                .map(([k, n]) => `${k} ${n}`)
                .join(", ")}{" "}
              · {inspection.blobCount} stored file(s),{" "}
              {mib(inspection.blobBytes)}
            </p>
            {inspection.workspaceRoot && (
              <p className="text-gray-600 dark:text-gray-400">
                Original project folder: {displayPath(inspection.workspaceRoot)}
                . Choose its location on this computer when creating a new
                project.
              </p>
            )}
            {inspection.limitations.map((l) => (
              <p key={l} className="text-gray-600 dark:text-gray-400">
                {l}
              </p>
            ))}
            {inspection.importedInto.includes(workspaceId) ? (
              <p className="text-gray-600 dark:text-gray-400">
                This project imported from the same sender before, so the
                package merges into it by default.
              </p>
            ) : (
              inspection.importedInto.length > 0 && (
                <p className="text-gray-600 dark:text-gray-400">
                  Another project imported from the same sender before. To
                  update that copy, import from there.
                </p>
              )
            )}
            <div className="flex flex-wrap items-center gap-2">
              <select
                aria-label="Import target"
                className={input}
                value={targetKind}
                onChange={(e) => {
                  setTargetKind(e.target.value as typeof targetKind);
                  setImportPreview(null);
                }}
              >
                <option value="newWorkspace">
                  Into a new separate project
                </option>
                <option value="existingWorkspace">
                  Merge into this project
                </option>
              </select>
              {targetKind === "newWorkspace" && (
                <>
                  <input
                    aria-label="New project name"
                    className={input}
                    value={targetName}
                    onChange={(e) => {
                      setTargetName(e.target.value);
                      setImportPreview(null);
                    }}
                  />
                  <button
                    type="button"
                    className={button}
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
                  </button>
                  <span>
                    {targetRoot ?? "A folder is required for the new project."}
                  </span>
                </>
              )}
              <button
                type="button"
                className={button}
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
              </button>
              <button
                type="button"
                className={button}
                disabled={busy || !importPreview || !previewMatchesTarget}
                onClick={() =>
                  onAction(async () => {
                    if (!importPreview || !previewMatchesTarget) return;
                    const report = await releaseClient.importProjectExchange(
                      importPreview.path,
                      importPreview.target,
                      `exchange-${crypto.randomUUID()}`,
                      importPreview.previewToken,
                    );
                    setNotice(
                      `Imported ${report.new + report.remapped} new object(s); ${report.updated} updated; ${report.identical} identical; ${report.conflicts} conflict(s) recorded for review; ${report.blobs} file contents saved.`,
                    );
                    setImportPreview(null);
                    if (report.workspaceId === workspaceId)
                      await refreshConflicts();
                  })
                }
              >
                Import
              </button>
            </div>
            {importPreview && previewMatchesTarget && (
              <p>
                {importPreview.new} new · {importPreview.updated} updated
                (changed only by the sender) · {importPreview.remapped} remapped
                from another namespace · {importPreview.identical} identical
                (skipped) · {importPreview.conflicts.length} conflict(s) will be
                recorded and local versions kept.
              </p>
            )}
          </div>
        )}
        {conflicts.length > 0 && (
          <div className="mt-2 rounded border p-2 text-xs dark:border-neutral-800">
            <p className="font-medium">Import conflicts awaiting review</p>
            {conflicts.map((c) => (
              <div
                key={c.id}
                className="mt-1 flex flex-wrap items-center gap-2 border-t pt-1 dark:border-neutral-800"
              >
                <span className="min-w-0 flex-1">
                  {c.objectKind} {c.objectId} · {c.state}
                </span>
                {c.state === "open" && (
                  <>
                    <button
                      type="button"
                      className={button}
                      disabled={busy}
                      onClick={() =>
                        onAction(async () => {
                          await releaseClient.resolveExchangeConflict(
                            workspaceId,
                            c.id,
                            false,
                          );
                          await refreshConflicts();
                        })
                      }
                    >
                      Keep local
                    </button>
                    <button
                      type="button"
                      className={button}
                      disabled={busy}
                      onClick={() =>
                        onAction(async () => {
                          await releaseClient.resolveExchangeConflict(
                            workspaceId,
                            c.id,
                            true,
                          );
                          await refreshConflicts();
                        })
                      }
                    >
                      Take imported
                    </button>
                  </>
                )}
                <details className="w-full">
                  <summary className="cursor-pointer">Compare</summary>
                  <pre className="max-h-40 overflow-auto whitespace-pre-wrap">
                    {JSON.stringify(
                      {
                        ...(c.base
                          ? { commonAncestor: c.base }
                          : {
                              comparison:
                                "No shared earlier version was found. Compare your version with the imported version.",
                            }),
                        local: c.local,
                        incoming: c.imported,
                      },
                      null,
                      2,
                    )}
                  </pre>
                </details>
              </div>
            ))}
          </div>
        )}
      </section>

      {showStorage && (
        <WorkspaceStorageRetention busy={busy} onAction={onAction} />
      )}

      <section>
        <h3 className="text-xs font-semibold uppercase tracking-wide text-gray-500">
          Create a review design from saved research steps
        </h3>
        <p className="mt-1 text-xs text-gray-500">
          Create a review design from completed tasks and saved research
          procedures. Save it, then import it in Review designer to check it and
          preview a run. Complete any listed local analyses separately.
        </p>
        <div className="mt-2 grid gap-2 text-xs md:grid-cols-2">
          <div>
            <p className="font-medium">Completed tasks</p>
            {completedTasks.map((t) => (
              <label key={t.id} className="flex gap-2">
                <input
                  type="checkbox"
                  checked={draftTasks.includes(t.id)}
                  onChange={(e) =>
                    toggle(draftTasks, setDraftTasks, t.id, e.target.checked)
                  }
                />
                <span className="truncate">{t.body.objective}</span>
              </label>
            ))}
            {!completedTasks.length && (
              <p className="text-gray-500">None yet.</p>
            )}
          </div>
          <div>
            <p className="font-medium">Completed steps in this conversation</p>
            {completedRuns.map((r) => (
              <label key={r.id} className="flex gap-2">
                <input
                  type="checkbox"
                  checked={draftRuns.includes(r.id)}
                  onChange={(e) =>
                    toggle(draftRuns, setDraftRuns, r.id, e.target.checked)
                  }
                />
                <span className="truncate">{r.recipe.name}</span>
              </label>
            ))}
            {!completedRuns.length && (
              <p className="text-gray-500">None yet.</p>
            )}
          </div>
        </div>
        <div className="mt-2 flex flex-wrap items-center gap-2">
          <input
            aria-label="Draft review name"
            className={input}
            value={draftName}
            onChange={(e) => setDraftName(e.target.value)}
          />
          <button
            type="button"
            className={button}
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
          </button>
          <button
            type="button"
            className={button}
            disabled={busy || !draft}
            onClick={() =>
              onAction(async () => {
                if (!draft) return;
                const path = await save({
                  defaultPath: `${draft.name.replace(/[^A-Za-z0-9]+/g, "-").toLowerCase() || "workflow"}.json`,
                  filters: [{ name: "Pipeline review", extensions: ["json"] }],
                });
                if (!path) return;
                await studioClient.exportFile({
                  path,
                  content: draft.canonicalJson,
                });
                setNotice(
                  `Saved draft review ${draft.fingerprint.slice(0, 19)}… Import it from Reviews → Designer to validate and preview it.`,
                );
              })
            }
          >
            Save draft…
          </button>
        </div>
        {draft && (
          <div className="mt-2 rounded border p-2 text-xs dark:border-neutral-800">
            <p>
              {draft.name} · {draft.steps.length} drafted step(s) plus
              consolidation · {draft.fingerprint.slice(0, 19)}…
            </p>
            <ul className="list-inside list-disc">
              {draft.steps.map((s) => (
                <li key={s.id}>
                  {s.label} <span className="text-gray-500">({s.source})</span>
                </li>
              ))}
            </ul>
            {draft.unsupported.length > 0 && (
              <div className="mt-1 text-warning">
                <p className="font-medium">
                  Steps to complete separately before running the review
                </p>
                <ul className="list-inside list-disc">
                  {draft.unsupported.map((u) => (
                    <li key={u}>{u}</li>
                  ))}
                </ul>
              </div>
            )}
            {draft.notes.map((n) => (
              <p key={n} className="mt-1 text-gray-600 dark:text-gray-400">
                {n}
              </p>
            ))}
          </div>
        )}
      </section>
      <p role="status" className="text-xs">
        {notice}
      </p>
    </div>
  );
}
