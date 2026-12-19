/**
 * The Batch page: progress and results of a batch, one row per document.
 * Batches start only from New review, where several documents become as many
 * queued reviews; this page groups the latest of them (lib/reviewBatch).
 * A batch started by an earlier version of the app runs as one backend batch
 * and reports through batch:progress; while one exists it is shown instead.
 */
import { useCallback, useEffect, useMemo, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { appClient } from "../lib/appClient";
import { collectBatchListeners } from "../lib/batchListeners";
import { latestBatch } from "../lib/reviewBatch";
import { relativeTime } from "../lib/time";
import { workflowProfileClient } from "../lib/workflowProfileClient";
import { workbenchErrorMessage } from "../lib/workbenchError";
import type { BatchJob, QueuedRun } from "../lib/reviewTypes";
import { confirmDialog, notify } from "./DialogService";
import ReportIssueLink from "./ReportIssueLink";
import PageHeader from "../ui/PageHeader";
import Button from "../ui/Button";
import Notice from "../ui/Notice";
import EmptyState from "../ui/EmptyState";
import WorkStatus from "../ui/WorkStatus";
import "../ui/page.css";
import "./BatchPanel.css";

interface Props {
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

function fmtDuration(secs: number): string {
  if (secs <= 0) return "";
  const rounded = Math.round(secs);
  const m = Math.floor(rounded / 60);
  const s = rounded % 60;
  return m > 0 ? `${m}m ${s}s` : `${s}s`;
}

function fileName(path: string): string {
  return path.split(/[\\/]/).pop() || path;
}

const ACTIVE = new Set(["queued", "running"]);

export default function BatchPanel({
  onOpenRun,
  runs = [],
  onOpenQueuedRun,
  onNewReview,
}: Props) {
  // A batch from an earlier version of the app, run by the backend itself.
  const [jobs, setJobs] = useState<BatchJob[]>([]);
  const [designNames, setDesignNames] = useState<Record<string, string>>({});
  const [error, setError] = useState<string | null>(null);
  const [stopping, setStopping] = useState(false);

  useEffect(() => {
    let live = true;
    let unlisteners: Array<() => void> = [];
    Promise.allSettled([
      listen<BatchJob[]>("batch:progress", (event) => {
        if (live) setJobs(event.payload);
      }),
      listen("batch:done", () =>
        appClient
          .batchStatus()
          .then((next) => {
            if (live) setJobs(next);
          })
          .catch(() => {}),
      ),
    ])
      .then((registrations) => {
        const registered = collectBatchListeners(registrations, live);
        if (!registered) return;
        unlisteners = registered;
        // Read status only after every listener is active, so a batch that
        // starts in between is never missed.
        return appClient.batchStatus().then((next) => {
          if (live) setJobs(next);
        });
      })
      .catch((caught) => {
        if (live)
          setError(`Couldn't load the batch. ${workbenchErrorMessage(caught)}`);
      });
    return () => {
      live = false;
      unlisteners.forEach((unlisten) => unlisten());
    };
  }, []);

  const hasJobs = jobs.length > 0;
  useEffect(() => {
    if (!hasJobs) return;
    let live = true;
    void workflowProfileClient
      .profiles()
      .then((profiles) => {
        if (live)
          setDesignNames(
            Object.fromEntries(profiles.map((p) => [p.id, p.name])),
          );
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [hasJobs]);

  const batch = useMemo(() => latestBatch(), [runs]);
  const queued = useMemo(
    () =>
      batch
        ? batch.keys.flatMap((key) => {
            const run = runs.find((candidate) => candidate.key === key);
            return run ? [run] : [];
          })
        : [],
    [batch, runs],
  );
  const legacyActive = jobs.some(
    (job) => job.status === "pending" || job.status === "running",
  );
  const showLegacy = legacyActive || (queued.length === 0 && jobs.length > 0);

  const rows: BatchRow[] = showLegacy
    ? jobs.map((job, index) => ({
        id: `${index}:${job.path}`,
        name: job.name || fileName(job.path),
        path: job.path,
        state: job.status === "pending" ? "queued" : job.status,
        durationSecs: job.duration_secs,
        error: job.error,
        open: job.run_id ? () => onOpenRun(job.run_id!) : null,
      }))
    : queued.map((run) => ({
        id: run.key,
        name: fileName(run.inputPath) || run.label,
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

  const count = (...states: string[]) =>
    rows.filter((row) => states.includes(row.state)).length;
  const finished = count("done", "partial");
  const failed = count("failed");
  const stopped = count("cancelled");
  const interrupted = count("interrupted");
  const partial = count("partial");
  const running = rows.some((row) => ACTIVE.has(row.state));
  const legacyDesign = jobs.find((job) => job.profile_id)?.profile_id;
  const designName = showLegacy
    ? legacyDesign
      ? (designNames[legacyDesign] ?? "Saved review design")
      : null
    : (queued[0]?.profileName ?? null);
  const description = [
    designName,
    !showLegacy && batch ? `started ${relativeTime(batch.startedAt)}` : null,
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
      if (showLegacy) await appClient.cancelBatch();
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
  }, [queued, showLegacy]);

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
            {rows.map((row) => (
              <li key={row.id} className="ui-page-row batch-row">
                <span className="min-w-0 truncate text-ink" title={row.path}>
                  {row.name}
                </span>
                <WorkStatus state={row.state} />
                <span className="text-ui-meta tabular-nums text-ink-muted">
                  {fmtDuration(row.durationSecs)}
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
