// Presentation rules for reviews in the run queue: the sidebar list, the
// queued-review panel, and the Home "continue" card all describe runs the
// same way. Status words come from workStatus and stage names from
// stageLabels, so the sidebar agrees with the run page.

import type { QueuedRun } from "./reviewTypes";
import { reviewStepLabel } from "./autoReview";
import { STAGE_LABELS, stageLabel } from "./stageLabels";
import { workStatus } from "./workStatus";

/** The one name for a review whose PDF parsing the researcher paused. */
export const PARSING_PAUSED_LABEL = "Parsing paused";

export function isActiveRun(run: QueuedRun): boolean {
  return run.status === "queued" || run.status === "running";
}

/** Running first (oldest start first), then queued in queue order, then
 *  finished (newest first). */
export function orderRuns(runs: QueuedRun[]): QueuedRun[] {
  const running = runs
    .filter((run) => run.status === "running")
    .sort((a, b) => (a.startedAt ?? 0) - (b.startedAt ?? 0));
  const queued = runs.filter((run) => run.status === "queued");
  const finished = runs
    .filter((run) => !isActiveRun(run))
    .sort((a, b) => (b.finishedAt ?? 0) - (a.finishedAt ?? 0));
  return [...running, ...queued, ...finished];
}

/** 1-based place of a queued review in line, or null when not queued. */
export function queuePosition(runs: QueuedRun[], key: string): number | null {
  const index = runs
    .filter((run) => run.status === "queued")
    .findIndex((run) => run.key === key);
  return index < 0 ? null : index + 1;
}

/** The current stage's name, as the step list shows it. With the run, a
 *  single-step stage takes its step's name. */
export function stageWord(
  stage: string | null,
  run?: Pick<QueuedRun, "stages" | "stageLabel">,
): string {
  if (!stage) return "Starting";
  const current = [...(run?.stages ?? [])]
    .reverse()
    .find((entry) => entry.kind === stage);
  return stageLabel(stage, {
    executorLabel: run?.stageLabel,
    stepIds: current?.stepIds,
    stepLabels: current?.stepIds.map((id, index) =>
      reviewStepLabel(id, current.stepLabels?.[index] || id),
    ),
  });
}

/** The review's state in the shared workStatus vocabulary. */
export function reviewRunState(
  run: Pick<QueuedRun, "status" | "paddlePaused" | "partial" | "startedAt">,
): string {
  switch (run.status) {
    case "running":
      return run.paddlePaused ? "paused" : "running";
    case "done":
      return run.partial ? "partial" : "done";
    case "cancelled":
      return run.startedAt === null ? "removed" : "cancelled";
    default:
      return run.status;
  }
}

/** "4:07" or "1:02:09". */
export function formatElapsed(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const seconds = String(total % 60).padStart(2, "0");
  return hours > 0
    ? `${hours}:${String(minutes).padStart(2, "0")}:${seconds}`
    : `${minutes}:${seconds}`;
}

/** "just now", "5m ago", "3h ago", "2d ago". */
export function formatAgo(ms: number): string {
  const minutes = Math.floor(Math.max(0, ms) / 60000);
  if (minutes < 1) return "just now";
  if (minutes < 60) return `${minutes}m ago`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours}h ago`;
  return `${Math.floor(hours / 24)}d ago`;
}

function ordinal(position: number): string {
  return position === 1 ? "next" : `#${position} in line`;
}

/** One short line saying where a review stands: the shared status word and
 *  a detail. A running review shows its stage and clock instead, beside a
 *  spinner. */
export function runStatusLine(
  run: QueuedRun,
  runs: QueuedRun[],
  now: number,
): string {
  const label = workStatus(reviewRunState(run)).label;
  switch (run.status) {
    case "running":
      // Only PaddleOCR reading a PDF pauses, so the stage is always reading.
      if (run.paddlePaused) return `${label} · ${STAGE_LABELS.extracting}`;
      return `${stageWord(run.stage, run)} · ${formatElapsed(now - (run.startedAt ?? now))}`;
    case "queued": {
      if (run.waiting) return `${label} · waiting for other work`;
      const position = queuePosition(runs, run.key) ?? 1;
      return `${label} · ${ordinal(position)}`;
    }
    case "done":
      return `${label} · ${formatAgo(now - (run.finishedAt ?? now))}`;
    case "failed":
    case "cancelled":
      return label;
  }
}

/** Why a queued review has not started, in a full sentence. */
export function queuedExplanation(
  run: QueuedRun,
  runs: QueuedRun[],
  limit: number,
): string {
  if (run.waiting)
    return `${run.waiting.replace(/\.$/, "")}. This review starts once that finishes.`;
  const running = runs.filter(
    (candidate) => candidate.status === "running",
  ).length;
  const position = queuePosition(runs, run.key) ?? 1;
  if (position > 1)
    return `It is #${position} in line and starts after the ${position - 1} ahead of it.`;
  if (running < limit) return "It is about to start.";
  return running === 1
    ? "It starts as soon as the running review finishes."
    : `It starts as soon as one of the ${running} running reviews finishes.`;
}
