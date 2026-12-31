import { displayPath } from "../lib/displayPath";
import WorkspaceStorageRetention from "./WorkspaceStorageRetention";
import WorkspaceExchangeConflicts from "./WorkspaceExchangeConflicts";
import { useCallback, useEffect, useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { useDropboxSync } from "../hooks/useDropboxSync";
import { appEvents } from "../lib/appEvents";
import { router } from "../lib/router";
import { studioClient } from "../lib/studioClient";
import { recipeClient } from "../lib/workbench/recipeClient";
import { releaseClient } from "../lib/workbench/releaseClient";
import { projectClient, type ProjectHome } from "../lib/projectClient";
import { workbenchErrorMessage } from "../lib/workbenchError";
import { dateTimeLabel } from "../lib/time";
import {
  Button,
  Checkbox,
  EmptyState,
  Fold,
  Notice,
  SectionHeading,
  Select,
  TextField,
  Well,
} from "../ui";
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
import { formatBytes, plural } from "../lib/format";

/** The record kinds a package can hold, in the words of their checkboxes. */
const RECORD_KINDS: Array<[string, string]> = [
  ["task", "Action items"],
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

/** What a package includes besides record kinds. */
type Extra =
  | "includeNotes"
  | "includeSources"
  | "includeLedger"
  | "allPapers"
  | "includeCompiledPdfs"
  | "allCompletedRuns";
const EXTRA_LABELS: Record<Extra, string> = {
  includeNotes: "Research notes",
  includeSources: "Sources",
  includeLedger: "Claims and evidence",
  allPapers: "All papers",
  includeCompiledPdfs: "Paper files",
  allCompletedRuns: "All completed runs",
};
/** Every item, in the few groups most researchers choose from. */
const GROUPS: Array<{ label: string; extras: Extra[]; kinds: string[] }> = [
  {
    label: "Notes and sources",
    extras: ["includeNotes", "includeSources", "includeLedger"],
    kinds: [
      "literature",
      "bibliography",
      "anchor",
      "task",
      "theory",
      "check",
      "direction",
    ],
  },
  {
    label: "Papers and reviews",
    extras: ["allPapers", "includeCompiledPdfs"],
    kinds: ["response"],
  },
  {
    label: "Results",
    extras: ["allCompletedRuns"],
    kinds: ["experiment", "specification", "binding", "series", "build"],
  },
  { label: "Edits", extras: [], kinds: ["checkpoint", "application"] },
];
const RECORD_KIND_LABELS = new Map(RECORD_KINDS);

/** What an import did, in a sentence for each count that isn't zero. */
function importSummary(
  report: {
    new: number;
    remapped: number;
    updated: number;
    identical: number;
    conflicts: number;
    blobs: number;
  },
  into: string,
) {
  const added = report.new + report.remapped;
  return (
    [
      (added || into) && `Imported ${plural(added, "new item")}${into}.`,
      report.updated && `Updated ${plural(report.updated, "item")}.`,
      report.identical &&
        `Skipped ${plural(report.identical, "identical item")}.`,
      report.conflicts && `${plural(report.conflicts, "conflict")} to review.`,
      report.blobs && `Saved ${plural(report.blobs, "file")}.`,
    ]
      .filter(Boolean)
      .join(" ") || "Nothing new to import."
  );
}

/** What an import would do, leaving out what it wouldn't. */
function importOutlook(preview: ExchangeImportPreview) {
  return (
    [
      preview.new && `${preview.new} new`,
      preview.updated &&
        `${preview.updated} updated (changed only by the sender)`,
      preview.remapped &&
        `${preview.remapped} kept separate from another copy here`,
      preview.identical && `${preview.identical} identical (skipped)`,
      preview.conflicts.length &&
        `${plural(preview.conflicts.length, "conflict")} to review, with your versions kept`,
    ]
      .filter(Boolean)
      .join(" · ") || "Nothing to import."
  );
}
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
  const syncs = !!useDropboxSync().status?.config?.enabled;
  const [kinds, setKinds] = useState<string[]>(DEFAULT_KINDS);
  const [extras, setExtras] = useState<Extra[]>([
    "includeNotes",
    "includeSources",
    "includeLedger",
    "includeCompiledPdfs",
    "allPapers",
  ]);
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
  const include = (
    items: { extras?: Extra[]; kinds?: string[] },
    on: boolean,
  ) => {
    const change = <T,>(list: T[], chosen: T[] = []) => {
      const rest = list.filter((item) => !chosen.includes(item));
      return on ? [...rest, ...chosen] : rest;
    };
    setExtras((old) => change(old, items.extras));
    setKinds((old) => change(old, items.kinds));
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

  const selection: ExchangeSelection = {
    includeNotes: extras.includes("includeNotes"),
    recordKinds: kinds,
    allPapers: extras.includes("allPapers"),
    allCompletedRuns: extras.includes("allCompletedRuns"),
    includeSources: extras.includes("includeSources"),
    includeLedger: extras.includes("includeLedger"),
    includeCompiledPdfs: extras.includes("includeCompiledPdfs"),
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
        <SectionHeading level={3} look="label">
          Share project
        </SectionHeading>
        <p className="mt-1 text-ui-meta text-ink-muted">
          Share selected research and the supporting files it needs in a{" "}
          <code>.pwex</code> package. It excludes conversations, sign-in
          details, saved commands, and raw input data.
        </p>
        <div className="mt-3 grid grid-cols-2 gap-1 text-ui-meta">
          {GROUPS.map((group) => {
            const chosen =
              group.extras.filter((key) => extras.includes(key)).length +
              group.kinds.filter((key) => kinds.includes(key)).length;
            const all = group.extras.length + group.kinds.length;
            return (
              <Checkbox
                key={group.label}
                label={group.label}
                checked={chosen === all}
                indeterminate={chosen > 0 && chosen < all}
                onChange={(checked) => include(group, checked)}
              />
            );
          })}
        </div>
        <Fold title="Choose individual items" className="mt-2">
          {GROUPS.map((group) => (
            <div
              key={group.label}
              role="group"
              aria-label={`Items in ${group.label}`}
            >
              <SectionHeading level={4} look="label">
                {group.label}
              </SectionHeading>
              <div className="mt-1 grid grid-cols-2 gap-1 text-ui-meta md:grid-cols-3">
                {group.extras.map((key) => (
                  <Checkbox
                    key={key}
                    label={EXTRA_LABELS[key]}
                    checked={extras.includes(key)}
                    onChange={(checked) => include({ extras: [key] }, checked)}
                  />
                ))}
                {group.kinds.map((key) => (
                  <Checkbox
                    key={key}
                    label={RECORD_KIND_LABELS.get(key)}
                    checked={kinds.includes(key)}
                    onChange={(checked) => include({ kinds: [key] }, checked)}
                  />
                ))}
              </div>
            </div>
          ))}
        </Fold>
        <div className="mt-2 flex flex-wrap gap-2">
          <Button
            size="sm"
            disabled={busy}
            onClick={() =>
              onAction(async () =>
                setPreview(
                  await releaseClient.previewProjectExchange(
                    workspaceId,
                    selection,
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
                  filters: [{ name: "Shared project", extensions: ["pwex"] }],
                });
                if (!path) return;
                const report = await releaseClient.exportProjectExchange(
                  workspaceId,
                  path,
                  selection,
                );
                setNotice(
                  `Exported ${plural(report.objectCount, "record")} and ${plural(report.blobCount, "file")} (${formatBytes(report.bytes)}) to ${displayPath(report.path)}.`,
                );
              })
            }
          >
            Export package…
          </Button>
        </div>
        {preview && (
          <Well className="mt-2 text-ui-meta">
            <p>
              {plural(preview.objects.length, "record")} including linked
              material · {plural(preview.blobCount, "file")},{" "}
              {formatBytes(preview.blobBytes)}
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
                {plural(preview.externalReferences.length, "referenced item")}{" "}
                not included: raw data, missing files, or files above the size
                limit.
              </Notice>
            )}
            {preview.limitations.map((l) => (
              <p key={l} className="mt-1 text-ink-muted">
                {l}
              </p>
            ))}
          </Well>
        )}
        <div className="mt-3 flex flex-wrap items-center gap-2">
          <Button
            size="sm"
            disabled={busy}
            onClick={() =>
              onAction(async () => {
                const path = await open({
                  multiple: false,
                  filters: [{ name: "Shared project", extensions: ["pwex"] }],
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
          <Well className="mt-2 space-y-2 text-ui-meta">
            <p>
              “{inspection.workspaceName}” exported{" "}
              {exportedAt(inspection.createdAt)}
              {inspection.ownExport ? " from this computer" : ""} ·{" "}
              {kindCounts(inspection.counts).join(", ")} ·{" "}
              {plural(inspection.blobCount, "stored file")},{" "}
              {formatBytes(inspection.blobBytes)}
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
                sender’s computers, which this project imported before, so it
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
            {syncs && targetKind === "newWorkspace" && (
              <p>
                Import this package as a new project on one computer only.
                Dropbox sync brings the project to your others.
              </p>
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
                      importSummary(report, into),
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
              <p>{importOutlook(importPreview)}</p>
            )}
          </Well>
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
        <SectionHeading level={3} look="label">
          Create a workflow from saved research steps
        </SectionHeading>
        <p className="mt-1 text-ui-meta text-ink-muted">
          Create a workflow from completed action items and saved research
          steps. Save it, then import it in the workflow designer to check it
          and preview a run. Complete any listed local analyses separately.
        </p>
        <div className="mt-2 grid gap-2 text-ui-meta md:grid-cols-2">
          <div>
            <p className="font-medium">Completed action items</p>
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
              <EmptyState compact title="No completed action items yet." />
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
            label="Workflow name"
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
            Draft workflow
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
                  `Saved the draft workflow “${draft.name}”. Import it from Reviews → Workflow designer to check and preview it.`,
                );
              })
            }
          >
            Save draft…
          </Button>
        </div>
        {draft && (
          <Well className="mt-2 text-ui-meta">
            <p>
              {draft.name} · {plural(draft.steps.length, "drafted step")} plus
              consolidation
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
                title="Complete these steps separately before running the workflow."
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
          </Well>
        )}
      </section>
      <p role="status" className="text-ui-meta">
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
