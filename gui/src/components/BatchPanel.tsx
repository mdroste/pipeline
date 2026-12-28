/**
 * The Batch page: progress and results of a batch, one row per document.
 * Batches start only from New review, where several documents become as many
 * queued reviews; this page groups the latest of them (lib/reviewBatch).
 */
import { useCallback, useMemo, useState } from "react";
import { appClient } from "../lib/appClient";
import { batchRows } from "../lib/reviewBatch";
import { relativeTime } from "../lib/time";
import { workbenchErrorMessage } from "../lib/workbenchError";
import type { QueuedRun } from "../lib/reviewTypes";
import { confirmDialog, notify } from "./DialogService";
import ReportIssueLink from "./ReportIssueLink";
import PageHeader from "../ui/PageHeader";
import Button from "../ui/Button";
import Notice from "../ui/Notice";
import EmptyState from "../ui/EmptyState";
import Tooltip from "../ui/Tooltip";
import WorkStatus from "../ui/WorkStatus";
import "../ui/page.css";
import "./BatchPanel.css";
import { fileName, formatDuration } from "../lib/format";

interface Props {
  batchId?: string;
  onClose?: () => void;
  /** Opens a saved review from Review history. */
  onOpenRun: (runId: string) => void;
  showClose?: boolean;
  /** The run queue, which holds a New review batch's reviews. */
  runs?: QueuedRun[];
  /** Opens a review that is still in the queue. */
  onOpenQueuedRun?: (key: string) => void;
  onNewReview?: () => void;
}

interface BatchRow {
  id: string;
  name: string;
  path: string;
  /** A state in the shared workStatus vocabulary. */
  state: string;
  durationSecs: number;
  error: string | null;
  open: (() => void) | null;
}

// Include only enough parent folders to distinguish files with the same name.
function batchParents(paths: string[]) {
  const seen = new Set<string>();
  const repeats = new Set<string>();
  for (const name of paths.map(fileName)) {
    if (seen.has(name)) repeats.add(name);
    seen.add(name);
  }
  const counts = new Map<string, Set<string>>();
  const candidates = paths.map((path) => {
    const parts = path.split(/[\\/]/);
    const name = parts.pop()!;
    if (!repeats.has(name)) return [];
    return parts.map((_, index) => {
      const parent = parts.slice(-index - 1).join("/") || "/";
      const key = name + "/" + parent;
      const group = counts.get(key) ?? new Set<string>();
      group.add(path);
      counts.set(key, group);
      return { parent, key };
    });
  });
  return candidates.map(
    (list) =>
      (list.find(({ key }) => counts.get(key)?.size === 1) ?? list.at(-1))
        ?.parent ?? "",
  );
}

const ACTIVE = new Set(["queued", "running"]);

export default function BatchPanel({
  batchId: requested,
  onOpenRun,
  runs = [],
  onOpenQueuedRun,
  onNewReview,
}: Props) {
  const [error, setError] = useState<string | null>(null);
  const [stopping, setStopping] = useState(false);

  const {
    batchId,
    rows: queued,
    startedAt,
  } = useMemo(() => batchRows(runs, requested), [runs, requested]);
  const rows: BatchRow[] = queued.map((run) => ({
    id: run.key,
    name: fileName(run.inputPath) || run.inputPath || run.label,
    path: run.inputPath,
    state: run.status === "done" && run.partial ? "partial" : run.status,
    durationSecs:
      run.startedAt && run.finishedAt
        ? (run.finishedAt - run.startedAt) / 1000
        : 0,
    error: run.status === "failed" ? run.error : null,
    open: onOpenQueuedRun
      ? () => onOpenQueuedRun(run.key)
      : run.runId
        ? () => onOpenRun(run.runId!)
        : null,
  }));

  const parents = useMemo(
    () => batchParents(queued.map((run) => run.inputPath)),
    [queued],
  );
  const count = (...states: string[]) =>
    rows.filter((row) => states.includes(row.state)).length;
  const finished = count("done", "partial");
  const failed = count("failed");
  const stopped = count("cancelled");
  const interrupted = count("interrupted");
  const partial = count("partial");
  const running = rows.some((row) => ACTIVE.has(row.state));
  const description = [
    queued[0]?.profileName,
    startedAt && `started ${relativeTime(startedAt)}`,
  ]
    .filter(Boolean)
    .join(" · ");
  const progress = [
    `${finished} of ${rows.length} ${rows.length === 1 ? "review" : "reviews"} finished`,
    partial > 0 && `${partial} with a partial result`,
    failed > 0 && `${failed} failed`,
    stopped > 0 && `${stopped} stopped`,
    interrupted > 0 && `${interrupted} interrupted`,
  ]
    .filter(Boolean)
    .join(" · ");

  const stop = useCallback(async () => {
    if (
      !(await confirmDialog(
        "Reviews that are running stop, and the ones still waiting leave the queue. Finished reviews stay in Review history.",
        {
          title: "Stop this batch?",
          confirmLabel: "Stop batch",
          cancelLabel: "Keep running",
          destructive: true,
        },
      ))
    )
      return;
    setError(null);
    setStopping(true);
    try {
      if (batchId) await appClient.cancelBatch(batchId);
      else
        await Promise.all(
          queued
            .filter((run) => ACTIVE.has(run.status))
            .map((run) => appClient.cancelRun(run.key)),
        );
    } catch (caught) {
      setError(`Couldn't stop the batch. ${workbenchErrorMessage(caught)}`);
    } finally {
      setStopping(false);
    }
  }, [batchId, queued]);

  return (
    <div className="ui-page ui-page--index batch-page">
      <PageHeader
        title={
          rows.length
            ? `Batch reviews · ${rows.length} ${rows.length === 1 ? "document" : "documents"}`
            : "Batch reviews"
        }
        description={description || undefined}
        action={
          running && (
            <Button onClick={() => void stop()} disabled={stopping}>
              {stopping ? "Stopping…" : "Stop batch"}
            </Button>
          )
        }
      />
      {error && (
        <Notice tone="error" role="alert" className="mb-4">
          {error}
          <ReportIssueLink />
        </Notice>
      )}
      {rows.length === 0 ? (
        <EmptyState
          title="No batch yet."
          description="Choose several documents on New review to review each one separately. Their progress and reports appear here."
          action={
            onNewReview && (
              <Button variant="primary" onClick={onNewReview}>
                New review
              </Button>
            )
          }
        />
      ) : (
        <>
          <div className="ui-page-toolbar">
            <p role="status" className="text-ui-label text-ink-muted">
              {progress}
            </p>
          </div>
          <ul aria-label="Documents in this batch" className="batch-rows">
            {rows.map((row, index) => (
              <li key={row.id} className="ui-page-row batch-row">
                <Tooltip label={row.path}>
                  <span
                    tabIndex={row.path ? 0 : undefined}
                    className="min-w-0 text-ink"
                  >
                    <span className="block truncate">{row.name}</span>
                    {parents[index] && (
                      <span className="block text-ui-meta text-ink-muted [overflow-wrap:anywhere]">
                        {parents[index]}
                      </span>
                    )}
                  </span>
                </Tooltip>
                <WorkStatus state={row.state} />
                <span className="text-ui-meta tabular-nums text-ink-muted">
                  {row.durationSecs > 0 && formatDuration(row.durationSecs)}
                </span>
                <span className="batch-row-action">
                  {row.open && (
                    <Button size="sm" variant="quiet" onClick={row.open}>
                      {row.state === "done" || row.state === "partial"
                        ? "Open report"
                        : "Open"}
                    </Button>
                  )}
                </span>
                {row.error && (
                  <details className="batch-row-error text-ui-label text-danger">
                    <summary className="cursor-pointer">
                      Why {row.name} failed
                    </summary>
                    <p className="mt-2 whitespace-pre-wrap break-words select-text">
                      {row.error}
                    </p>
                    <Button
                      size="sm"
                      className="mt-2"
                      onClick={() =>
                        void navigator.clipboard.writeText(row.error!).then(
                          () => notify("Details copied.", "success"),
                          () =>
                            setError(
                              "Couldn't copy the details. Select the message to copy it.",
                            ),
                        )
                      }
                    >
                      Copy details
                    </Button>
                  </details>
                )}
              </li>
            ))}
          </ul>
        </>
      )}
    </div>
  );
}
