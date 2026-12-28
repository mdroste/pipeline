import ComparisonModelControl, {
  type ComparisonModel,
} from "./ComparisonModelControl";
import "../ui/page.css";
import Button from "../ui/Button";
import Checkbox from "../ui/Checkbox";
import IconButton from "../ui/IconButton";
import { Menu, MenuItem } from "../ui/Menu";
import Notice from "../ui/Notice";
import PageHeader from "../ui/PageHeader";
import Popover from "../ui/Popover";
import Spinner from "../ui/Spinner";
import { dateTimeLabel } from "../lib/time";
import { PROVIDER_LABELS, type Provider } from "../lib/providers";
import { workbenchErrorMessage } from "../lib/workbenchError";
import { reviewHistoryClient } from "../lib/reviewHistoryClient";
import { reportExportClient } from "../lib/reportExportClient";
import { artifactClient } from "../lib/artifactClient";
import { Icon } from "../ui/icons";
import {
  useState,
  useEffect,
  useMemo,
  useId,
  useRef,
  type MouseEvent,
} from "react";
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

function documentName(path: string | undefined): string {
  const parts = (path ?? "").replaceAll("\\", "/").split("/").filter(Boolean);
  return parts[parts.length - 1] ?? "";
}

/** One report's identity at a glance: its title, document, workflow and date. */
function ReportCard({
  label,
  id,
  manifest,
  onContextMenu,
}: {
  label: string;
  id: string;
  manifest: RunManifest | null;
  onContextMenu: (event: MouseEvent<HTMLElement>) => void;
}) {
  const document = documentName(manifest?.input_path);
  const title = manifest?.title || document || "Untitled report";
  const facts = [
    document && document !== title ? document : "",
    manifest?.profile_name ?? "",
    manifest?.created ? dateTimeLabel(manifest.created) : "",
  ].filter(Boolean);
  return (
    <section
      onContextMenu={onContextMenu}
      className="rounded-lg border border-line bg-surface p-3"
    >
      <h3 className="text-ui-meta font-medium text-ink-muted">{label}</h3>
      <p className="mt-1 text-sm font-medium text-ink">{title}</p>
      {facts.length > 0 && (
        <p className="mt-0.5 text-ui-meta text-ink-muted">
          {facts.join(" · ")}
        </p>
      )}
      <details className="mt-2 text-ui-meta">
        <summary className="cursor-pointer text-ink-muted">
          Report details
        </summary>
        <dl className="mt-2 grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-xs">
          <dt className="text-ink-muted">Model service</dt>
          <dd>
            {(manifest?.provider &&
              (PROVIDER_LABELS[manifest.provider as Provider] ??
                manifest.provider)) ||
              "Unknown"}
          </dd>
          <dt className="text-ink-muted">Saved files</dt>
          <dd>{manifest?.artifacts.length ?? 0}</dd>
          <dt className="text-ink-muted">Review ID</dt>
          <dd className="break-all font-mono">{id}</dd>
        </dl>
      </details>
    </section>
  );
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
                : "text-ink-muted"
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

// A fresh pair must never inherit AI results or open disclosures from another pair.
export default function ComparePage(props: Props) {
  return (
    <Comparison key={JSON.stringify([props.runA, props.runB])} {...props} />
  );
}
function Comparison({ runA, runB, onBack, onOpenRun }: Props) {
  const disclosureId = useId();
  const cardMenu = useContextMenu<string>();
  const [comparisonModel, setComparisonModel] =
    useState<ComparisonModel | null>(null);
  const [reportA, setReportA] = useState<PipelineReport | null>(null);
  const [reportB, setReportB] = useState<PipelineReport | null>(null);
  const [manifestA, setManifestA] = useState<RunManifest | null>(null);
  const [manifestB, setManifestB] = useState<RunManifest | null>(null);
  const [error, setError] = useState<{ title: string; detail: string } | null>(
    null,
  );
  const [moreOpen, setMoreOpen] = useState(false);
  const moreAnchor = useRef<HTMLButtonElement>(null);
  const [aiOpen, setAiOpen] = useState(false);
  const aiAnchor = useRef<HTMLButtonElement>(null);
  const fail = (title: string) => (cause: unknown) =>
    setError({ title, detail: workbenchErrorMessage(cause) });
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
      .catch(fail("Couldn't open both reports."))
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
      ((changeIndex < 0 && direction < 0 ? 0 : changeIndex) +
        direction +
        changedKeys.length) %
      changedKeys.length;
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
      fail("Couldn't export the comparison.")(caught);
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
      fail("Couldn't compare the findings.")(e);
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
      <div className="shrink-0 border-b border-line px-5 pt-3">
        <PageHeader
          variant="compact"
          title="Compare reports"
          context={
            <Button variant="link" size="sm" onClick={onBack}>
              Back to Review history
            </Button>
          }
          action={
            <>
              <Button
                ref={aiAnchor}
                size="sm"
                aria-haspopup="dialog"
                aria-expanded={aiOpen}
                onClick={() => {
                  setComparisonModel(null);
                  setAiOpen((open) => !open);
                }}
                disabled={reconciling || loading || !reportsLoaded}
              >
                {reconciling
                  ? "Comparing findings…"
                  : "Compare findings with AI…"}
              </Button>
              <Popover
                open={aiOpen}
                onClose={() => setAiOpen(false)}
                anchorRef={aiAnchor}
                label="Compare findings with AI"
                align="end"
                width={380}
                className="space-y-3 p-3"
              >
                <p className="text-ui-label text-ink">
                  Ask AI which concerns were addressed, which remain, and which
                  are new.
                </p>
                <ComparisonModelControl
                  onChange={setComparisonModel}
                  disabled={reconciling}
                />
                <div className="flex justify-end">
                  <Button
                    variant="primary"
                    size="sm"
                    disabled={reconciling || !comparisonModel}
                    onClick={() => {
                      setAiOpen(false);
                      void runReconcile();
                    }}
                  >
                    Compare findings
                  </Button>
                </div>
              </Popover>
              <IconButton
                ref={moreAnchor}
                label="More actions"
                aria-haspopup="menu"
                aria-expanded={moreOpen}
                onClick={() => setMoreOpen((open) => !open)}
              >
                <Icon name="more" />
              </IconButton>
              <Menu
                open={moreOpen}
                onClose={() => setMoreOpen(false)}
                anchorRef={moreAnchor}
                label="More actions"
              >
                <MenuItem
                  disabled={loading || !canExport}
                  onSelect={() => void exportDiff()}
                >
                  Export diff…
                </MenuItem>
              </Menu>
            </>
          }
        />
      </div>

      <div className="flex-1 overflow-auto p-4 space-y-3">
        {error && (
          <Notice tone="error" role="alert" title={error.title}>
            <p>{error.detail}</p>
          </Notice>
        )}
        {loading ? (
          <Spinner label="Loading both reports…" />
        ) : !reportsLoaded ? (
          error ? null : (
            <p className="text-sm text-ink-muted px-2">
              These reports can't be compared because one of them couldn't be
              opened.
            </p>
          )
        ) : (
          <>
            <div className="grid gap-3 sm:grid-cols-2">
              <ReportCard
                label="Older report"
                id={runA}
                manifest={manifestA}
                onContextMenu={cardMenu.onContextMenu(runA)}
              />
              <ReportCard
                label="Newer report"
                id={runB}
                manifest={manifestB}
                onContextMenu={cardMenu.onContextMenu(runB)}
              />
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
            {reconcile && (
              <section
                aria-label="Findings compared with AI"
                className="border border-line rounded-lg p-4 bg-surface"
              >
                <div className="report-content !max-w-none !p-0">
                  <CompactMarkdown markdown={reconcile} />
                </div>
              </section>
            )}

            <section aria-label="Saved differences" className="space-y-2">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <h2 className="text-ui-body font-semibold">
                  Saved reviewer responses
                </h2>
                {changedKeys.length > 0 && (
                  <div
                    className="flex items-center gap-2"
                    role="group"
                    aria-label="Comparison navigation"
                  >
                    {changedKeys.length > 1 && (
                      <Button
                        size="sm"
                        variant="quiet"
                        onClick={() => moveChange(-1)}
                      >
                        Previous change
                      </Button>
                    )}
                    <Button
                      size="sm"
                      variant="primary"
                      onClick={() => moveChange(1)}
                    >
                      Next change
                    </Button>
                  </div>
                )}
              </div>
              {!stepKeys.length ? (
                <p className="text-ui-label text-ink-muted">
                  Neither report saved reviewer responses. There is no
                  difference to show or export. You can still compare the
                  findings with AI.
                </p>
              ) : (
                <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-ui-label text-ink-muted">
                  <p>
                    {comparisonSummary.changed} changed ·{" "}
                    {comparisonSummary.added} added ·{" "}
                    {comparisonSummary.removed} removed ·{" "}
                    {comparisonSummary.unchanged} unchanged
                  </p>
                  {changedKeys.length > 1 && (
                    <Button
                      variant="link"
                      size="sm"
                      onClick={() => setExpanded(new Set(changedKeys))}
                    >
                      Expand changed
                    </Button>
                  )}
                  {expanded.size > 0 && (
                    <Button
                      size="sm"
                      variant="link"
                      onClick={() => setExpanded(new Set())}
                    >
                      Collapse all
                    </Button>
                  )}
                  {comparisonSummary.unchanged > 0 && (
                    <Checkbox
                      label="Show unchanged"
                      checked={showUnchanged}
                      onChange={setShowUnchanged}
                    />
                  )}
                </div>
              )}
            </section>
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
                  className="border border-line rounded-lg bg-surface"
                >
                  <button
                    id={`${disclosureId}-trigger-${encodeURIComponent(k)}`}
                    onClick={() => toggle(k)}
                    aria-label={`${label} · ${!a ? "Only in newer" : !b ? "Only in older" : changed ? "Changed" : "Unchanged"}`}
                    aria-expanded={isOpen}
                    aria-controls={`${disclosureId}-${encodeURIComponent(k)}`}
                    className="w-full flex items-center gap-2 px-3 py-2 text-left"
                  >
                    <span className="text-sm font-medium text-ink">
                      {label}
                    </span>
                    {!a && (
                      <span className="text-ui-meta text-ink-muted">
                        only in newer
                      </span>
                    )}
                    {!b && (
                      <span className="text-ui-meta text-ink-muted">
                        only in older
                      </span>
                    )}
                    <span
                      className={`ml-auto text-xs ${changed ? "text-ink" : "text-ink-muted"}`}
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
                    className="px-3 pb-3 border-t border-line pt-2"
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
