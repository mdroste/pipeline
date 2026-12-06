import ComparisonModelControl, {
  type ComparisonModel,
} from "./ComparisonModelControl";
import "../ui/page.css";
import { reviewHistoryClient } from "../lib/reviewHistoryClient";
import { reportExportClient } from "../lib/reportExportClient";
import { artifactClient } from "../lib/artifactClient";
import { Icon } from "../ui/icons";
import { useState, useEffect, useMemo, useId } from "react";
import { lineDiff, type DiffOp } from "../lib/diff";
import type { PipelineReport, StepOutput } from "../lib/reviewTypes";
import type { RunManifest } from "./ArtifactExplorer";
import CompactMarkdown from "./report-viewer/CompactMarkdown";
import RunMenuItems from "./RunMenuItems";
import { ContextMenu, useContextMenu } from "../ui/ContextMenu";

interface Props {
  runA: string;
  runB: string;
  onBack: () => void;
  /** Leave the comparison for one of its reports. */
  onOpenRun?: (runId: string) => void;
}

function baseId(id: string): string {
  return id.split("/")[0];
}

/** Map each report's outputs by base step id (joining multi-agent outputs). */
function byStep(report: PipelineReport | null): Map<string, StepOutput> {
  const map = new Map<string, StepOutput>();
  for (const o of report?.step_outputs ?? []) {
    const key = baseId(o.step_id);
    const prev = map.get(key);
    if (prev) prev.raw_text += "\n\n" + o.raw_text;
    else map.set(key, { ...o, step_id: key });
  }
  return map;
}

/** A Markdown code fence longer than any backtick run in the content, which
 *  would otherwise close it early. */
function fenceFor(content: string): string {
  const longest = Math.max(
    2,
    ...(content.match(/`+/g) ?? []).map((run) => run.length),
  );
  return "`".repeat(longest + 1);
}

function DiffBlock({ ops }: { ops: DiffOp[] }) {
  return (
    <pre className="text-xs font-mono whitespace-pre-wrap leading-relaxed overflow-x-auto">
      {ops.map((op, i) => (
        <span
          key={i}
          className={`block ${
            op.type === "add"
              ? "bg-success-soft text-success"
              : op.type === "del"
                ? "bg-danger-soft text-danger"
                : "text-gray-600 dark:text-gray-400"
          }`}
        >
          <span className="select-none opacity-50 mr-2">
            {op.type === "add" ? "+" : op.type === "del" ? "−" : " "}
          </span>
          {op.text || " "}
        </span>
      ))}
    </pre>
  );
}

function LazyDiffBlock({ before, after }: { before: string; after: string }) {
  const ops = useMemo(() => lineDiff(before, after), [before, after]);
  return <DiffBlock ops={ops} />;
}

export default function ComparePage({ runA, runB, onBack, onOpenRun }: Props) {
  const disclosureId = useId();
  const cardMenu = useContextMenu<string>();
  const [comparisonModel, setComparisonModel] =
    useState<ComparisonModel | null>(null);
  const [reportA, setReportA] = useState<PipelineReport | null>(null);
  const [reportB, setReportB] = useState<PipelineReport | null>(null);
  const [manifestA, setManifestA] = useState<RunManifest | null>(null);
  const [manifestB, setManifestB] = useState<RunManifest | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [reconcile, setReconcile] = useState<string | null>(null);
  const [reconciling, setReconciling] = useState(false);
  const [showUnchanged, setShowUnchanged] = useState(false);
  const [changeIndex, setChangeIndex] = useState(-1);
  const [expanded, setExpanded] = useState<Set<string>>(new Set());

  useEffect(() => {
    setLoading(true);
    setReportA(null);
    setReportB(null);
    Promise.all([
      reviewHistoryClient.report({ runId: runA }),
      reviewHistoryClient.report({ runId: runB }),
      artifactClient.manifest(runA),
      artifactClient.manifest(runB),
    ])
      .then(([a, b, aManifest, bManifest]) => {
        setReportA(a);
        setReportB(b);
        setManifestA(aManifest);
        setManifestB(bManifest);
        setError(null);
      })
      .catch((e) => setError(e instanceof Error ? e.message : String(e)))
      .finally(() => setLoading(false));
  }, [runA, runB]);

  const mapA = useMemo(() => byStep(reportA), [reportA]);
  const mapB = useMemo(() => byStep(reportB), [reportB]);

  // Union of step ids, preserving each report's order.
  const stepKeys = useMemo(() => {
    const keys: string[] = [];
    const seen = new Set<string>();
    for (const o of reportA?.step_outputs ?? []) {
      const k = baseId(o.step_id);
      if (!seen.has(k)) {
        seen.add(k);
        keys.push(k);
      }
    }
    for (const o of reportB?.step_outputs ?? []) {
      const k = baseId(o.step_id);
      if (!seen.has(k)) {
        seen.add(k);
        keys.push(k);
      }
    }
    return keys;
  }, [reportA, reportB]);

  const changedKeys = useMemo(
    () =>
      stepKeys.filter((k) => mapA.get(k)?.raw_text !== mapB.get(k)?.raw_text),
    [stepKeys, mapA, mapB],
  );
  const moveChange = (direction: number) => {
    if (!changedKeys.length) return;
    const index =
      (changeIndex + direction + changedKeys.length) % changedKeys.length;
    setChangeIndex(index);
    const key = changedKeys[index];
    setExpanded((old) => new Set([...old, key]));
    requestAnimationFrame(() =>
      document
        .getElementById(`${disclosureId}-trigger-${encodeURIComponent(key)}`)
        ?.focus(),
    );
  };
  // A run with no saved report, such as a failed one, leaves nothing to compare.
  const reportsLoaded = !!reportA && !!reportB;
  const canExport = reportsLoaded && stepKeys.length > 0;

  const comparisonSummary = useMemo(() => {
    let changed = 0;
    let added = 0;
    let removed = 0;
    let unchanged = 0;
    for (const key of stepKeys) {
      const older = mapA.get(key);
      const newer = mapB.get(key);
      if (!older) added++;
      else if (!newer) removed++;
      else if (older.raw_text !== newer.raw_text) changed++;
      else unchanged++;
    }
    return { changed, added, removed, unchanged };
  }, [mapA, mapB, stepKeys]);

  const exportDiff = async () => {
    if (!canExport) return;
    const blocks = stepKeys.map((key) => {
      const older = mapA.get(key);
      const newer = mapB.get(key);
      const label = (newer?.step_label || older?.step_label || key)
        .replace(/\s+/g, " ")
        .trim();
      // An oversized or unchanged output arrives as one multi-line operation.
      const lines = lineDiff(older?.raw_text ?? "", newer?.raw_text ?? "")
        .flatMap((operation) => {
          const mark =
            operation.type === "add"
              ? "+"
              : operation.type === "del"
                ? "-"
                : " ";
          return operation.text.split("\n").map((line) => `${mark} ${line}`);
        })
        .join("\n");
      const fence = fenceFor(lines);
      return `## ${label}\n\n${fence}diff\n${lines}\n${fence}`;
    });
    const content = [
      "# Pipeline report comparison",
      `Older run: ${runA}`,
      `Newer run: ${runB}`,
      `Summary: ${comparisonSummary.changed} changed, ${comparisonSummary.added} added, ${comparisonSummary.removed} removed, ${comparisonSummary.unchanged} unchanged.`,
      ...blocks,
    ].join("\n\n");
    try {
      await reportExportClient.saveText({
        content,
        suggestedName: `pipeline-diff-${runA.slice(0, 8)}-${runB.slice(0, 8)}.md`,
      });
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    }
  };

  const runReconcile = async () => {
    if (!comparisonModel) return;
    setReconciling(true);
    setError(null);
    try {
      const md = await reviewHistoryClient.reconcile({
        runA,
        runB,
        model: comparisonModel,
      });
      setReconcile(md);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setReconciling(false);
    }
  };

  const toggle = (k: string) =>
    setExpanded((prev) => {
      const next = new Set(prev);
      next.has(k) ? next.delete(k) : next.add(k);
      return next;
    });

  return (
    <div className="ui-layout-workspace flex flex-col h-full text-ink">
      <div className="ui-workspace-header flex flex-wrap items-center gap-3">
        <button
          onClick={onBack}
          className="ui-button ui-button--link ui-button--sm"
        >
          ← Back
        </button>
        <h1 className="ui-workspace-title">Compare reports</h1>
        <button
          onClick={() => void exportDiff()}
          disabled={loading || !canExport}
          className="ui-button ui-button--sm ml-auto"
        >
          Export diff…
        </button>
        <button
          onClick={runReconcile}
          disabled={
            reconciling || loading || !reportsLoaded || !comparisonModel
          }
          className="ui-button ui-button--sm ui-button--primary"
          title="Ask AI which concerns were addressed, which remain, and which are new. Uses one model call."
        >
          {reconciling ? "Comparing findings…" : "Compare findings with AI"}
        </button>
      </div>

      <div className="flex-1 overflow-auto p-4 space-y-3">
        <ComparisonModelControl
          onChange={setComparisonModel}
          disabled={reconciling}
        />
        {error && (
          <div className="p-3 bg-danger-soft border border-danger rounded text-sm text-danger">
            {error}
          </div>
        )}
        {loading ? (
          <p className="text-sm text-ink-muted px-2">Loading both reports…</p>
        ) : !reportsLoaded ? (
          <p className="text-sm text-ink-muted px-2">
            These reports cannot be compared because one of them could not be
            opened.
          </p>
        ) : (
          <>
            <div className="grid gap-3 sm:grid-cols-2">
              {(
                [
                  ["Older report", runA, manifestA, "border-line"],
                  ["Newer report", runB, manifestB, "border-line"],
                ] as const
              ).map(([label, id, manifest, tone]) => (
                <section
                  key={id}
                  onContextMenu={cardMenu.onContextMenu(id)}
                  className={`rounded-lg border bg-white p-3 dark:bg-gray-900 ${tone}`}
                >
                  <h3 className="text-sm font-semibold text-gray-900 dark:text-gray-100">
                    {label}
                  </h3>
                  <p className="mt-1 text-sm text-gray-800 dark:text-gray-200">
                    {manifest?.title ||
                      manifest?.profile_name ||
                      "Untitled report"}
                  </p>
                  <details className="mt-2 text-ui-meta">
                    <summary className="cursor-pointer">Report details</summary>
                    <p className="mt-1 break-all font-mono text-ui-meta text-ink-muted">
                      {id}
                    </p>
                    <dl className="mt-2 grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-xs">
                      <dt className="text-gray-500">Created</dt>
                      <dd>
                        {manifest?.created
                          ? new Date(manifest.created).toLocaleString()
                          : "Unknown"}
                      </dd>
                      <dt className="text-gray-500">Provider</dt>
                      <dd>{manifest?.provider || "Unknown"}</dd>
                      <dt className="text-gray-500">Review</dt>
                      <dd>{manifest?.profile_name || "Unknown"}</dd>
                      <dt className="text-gray-500">Saved files</dt>
                      <dd>{manifest?.artifacts.length ?? 0}</dd>
                    </dl>
                  </details>
                </section>
              ))}
              <ContextMenu menu={cardMenu} label="Report actions">
                {cardMenu.target && (
                  <RunMenuItems
                    actions={{
                      open: onOpenRun
                        ? () => onOpenRun(cardMenu.target!)
                        : undefined,
                      runId: cardMenu.target,
                    }}
                  />
                )}
              </ContextMenu>
            </div>
            {stepKeys.length === 0 && (
              <p className="px-2 text-sm text-ink-muted">
                Neither report has any step output, so there is no difference to
                show or export.
              </p>
            )}
            <div className="rounded-lg border border-gray-200 bg-gray-50 px-3 py-2 text-xs text-gray-600 dark:border-gray-800 dark:bg-gray-900/60 dark:text-gray-300">
              <span className="font-medium">Summary:</span>{" "}
              {comparisonSummary.changed} changed · {comparisonSummary.added}{" "}
              added · {comparisonSummary.removed} removed ·{" "}
              {comparisonSummary.unchanged} unchanged.
              <span className="ml-2 text-ink-muted">
                Diffs show <span className="text-danger">− older</span> and{" "}
                <span className="text-success">+ newer</span> lines.
              </span>
            </div>

            {reconcile && (
              <div className="border border-gray-200 dark:border-gray-800 rounded-lg p-4 bg-white dark:bg-gray-900">
                <div className="report-content !max-w-none !p-0">
                  <CompactMarkdown markdown={reconcile} />
                </div>
              </div>
            )}

            <div
              className="flex flex-wrap items-center gap-2"
              role="group"
              aria-label="Comparison navigation"
            >
              <button
                className="ui-button ui-button--sm"
                disabled={!changedKeys.length}
                onClick={() => moveChange(-1)}
              >
                Previous change
              </button>
              <button
                className="ui-button ui-button--sm"
                disabled={!changedKeys.length}
                onClick={() => moveChange(1)}
              >
                Next change
              </button>
              <button
                className="ui-button ui-button--sm"
                disabled={!changedKeys.length}
                onClick={() => setExpanded(new Set(changedKeys))}
              >
                Expand changed
              </button>
              <button
                className="ui-button ui-button--sm"
                onClick={() => setExpanded(new Set())}
              >
                Collapse all
              </button>
              <label className="flex items-center gap-2 text-ui-label">
                <input
                  type="checkbox"
                  checked={showUnchanged}
                  onChange={(e) => setShowUnchanged(e.target.checked)}
                />
                Show unchanged
              </label>
            </div>
            {!!stepKeys.length && !changedKeys.length && (
              <p role="status" className="text-ui-label text-ink-muted">
                No changes between these reports.
              </p>
            )}
            {(showUnchanged ? stepKeys : changedKeys).map((k) => {
              const a = mapA.get(k);
              const b = mapB.get(k);
              const label = b?.step_label || a?.step_label || k;
              const before = a?.raw_text ?? "";
              const after = b?.raw_text ?? "";
              const changed = before !== after;
              const isOpen = expanded.has(k);
              return (
                <div
                  key={k}
                  className="border border-gray-200 dark:border-gray-800 rounded-lg bg-white dark:bg-gray-900"
                >
                  <button
                    id={`${disclosureId}-trigger-${encodeURIComponent(k)}`}
                    onClick={() => toggle(k)}
                    aria-label={`${label} · ${!a ? "Only in newer" : !b ? "Only in older" : changed ? "Changed" : "Unchanged"}`}
                    aria-expanded={isOpen}
                    aria-controls={`${disclosureId}-${encodeURIComponent(k)}`}
                    className="w-full flex items-center gap-2 px-3 py-2 text-left"
                  >
                    <span className="text-sm font-medium text-gray-800 dark:text-gray-200">
                      {label}
                    </span>
                    {!a && (
                      <span className="text-ui-meta text-success">
                        only in newer
                      </span>
                    )}
                    {!b && (
                      <span className="text-ui-meta text-danger">
                        only in older
                      </span>
                    )}
                    <span
                      className={`ml-auto text-xs ${changed ? "text-warning" : "text-ink-muted"}`}
                    >
                      {changed ? "changed" : "unchanged"}
                    </span>
                    <Icon
                      name="chevron-right"
                      className={`h-4 w-4 shrink-0 text-ink-muted transition-transform ${isOpen ? "rotate-90" : ""}`}
                    />
                  </button>
                  <div
                    hidden={!isOpen}
                    id={`${disclosureId}-${encodeURIComponent(k)}`}
                    className="px-3 pb-3 border-t border-gray-100 dark:border-gray-800 pt-2"
                  >
                    {isOpen && <LazyDiffBlock before={before} after={after} />}
                  </div>
                </div>
              );
            })}
          </>
        )}
      </div>
    </div>
  );
}
