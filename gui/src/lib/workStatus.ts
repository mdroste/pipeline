// The one status vocabulary for work the researcher waits on: reviews, review
// steps, batches, automations of every kind, and their children. Every
// surface that names a state (History, the run page, the sidebar, Batch,
// Automations, Dashboard, Activity) asks here, so the same state reads
// the same everywhere. Presentation only; runtime state and recovery remain
// owned by each feature.

import type { StatusTone } from "../ui/Badge";

export type WorkGroup = "attention" | "running" | "waiting" | "finished";

/** What each group is called in a list, a filter and All activity. Automations
 *  lists those that only need starting apart from those that wait. */
export const GROUP_LABELS: Record<WorkGroup | "ready", string> = {
  attention: "Needs you",
  running: "Running",
  waiting: "Waiting",
  ready: "Ready to start",
  finished: "Recently finished",
};

/** The owner of a state, for the few states whose detail differs by kind. */
export type WorkKind = "task" | "research" | "discovery";

export interface WorkStatusView {
  /** Short label: the same word for the same state on every surface. */
  label: string;
  tone: StatusTone;
  group: WorkGroup;
  /** Optional second line with what the short label leaves out. */
  detail?: string;
}

type Entry = Omit<WorkStatusView, "detail"> & { detail?: string };

const needsYou = (detail?: string): Entry => ({
  label: "Needs you",
  tone: "attention",
  group: "attention",
  ...(detail ? { detail } : {}),
});
const running = (label = "Running", detail?: string): Entry => ({
  label,
  tone: "running",
  group: "running",
  ...(detail ? { detail } : {}),
});
const waiting = (label: string): Entry => ({
  label,
  tone: "idle",
  group: "waiting",
});
const FINISHED: Entry = { label: "Finished", tone: "ok", group: "finished" };
const STOPPED: Entry = { label: "Stopped", tone: "idle", group: "finished" };
const FAILED: Entry = { label: "Failed", tone: "error", group: "attention" };
const UNKNOWN: Entry = {
  label: "Outcome unknown",
  tone: "attention",
  group: "attention",
};

/** Keys are states with separators removed and lowercased. */
const STATES: Record<string, Entry> = {
  attention: needsYou(),
  awaitinginput: needsYou("Waiting for your answer"),
  awaitingselection: needsYou("Choose which ideas to develop"),
  awaitingapproval: needsYou("Waiting for your approval"),
  waitingforapproval: needsYou("Waiting for your approval"),
  // A discovery that stopped after an error while work was still running.
  blocked: {
    label: "Stopped",
    tone: "attention",
    group: "attention",
    detail: "Needs review",
  },
  interrupted: {
    label: "Interrupted",
    tone: "attention",
    group: "attention",
  },
  failed: FAILED,
  error: FAILED,
  unknown: UNKNOWN,
  outcomeunknown: UNKNOWN,
  timedout: { label: "Timed out", tone: "error", group: "attention" },
  partial: { label: "Partial result", tone: "attention", group: "attention" },
  exhausted: { label: "Limit reached", tone: "attention", group: "attention" },
  // Legacy review status alone cannot establish a quality problem.
  degraded: FINISHED,
  running: running(),
  active: running(),
  inprogress: running(),
  starting: running("Running", "Starting"),
  stopping: running("Stopping"),
  cancelling: running("Stopping"),
  queued: waiting("Queued"),
  scheduled: waiting("Scheduled"),
  paused: waiting("Paused"),
  waiting: waiting("Waiting"),
  retrying: waiting("Trying again"),
  draft: waiting("Ready to start"),
  ready: waiting("Ready to start"),
  pending: waiting("Not started"),
  notstarted: waiting("Not started"),
  finished: FINISHED,
  completed: FINISHED,
  complete: FINISHED,
  done: FINISHED,
  recorded: FINISHED,
  cancelled: STOPPED,
  canceled: STOPPED,
  stopped: STOPPED,
  // A queued review the researcher removed before it started.
  removed: { label: "Removed from queue", tone: "idle", group: "finished" },
  skipped: { label: "Skipped", tone: "idle", group: "finished" },
};

/** Details only one kind can state; the short label never changes by kind. */
const KIND_DETAILS: Partial<Record<WorkKind, Record<string, string>>> = {
  research: { completed: "Criteria assessed as met" },
  discovery: { partial: "Some planned work finished" },
};

const key = (state: string) => state.replace(/[_ -]/g, "").toLowerCase();

export function workStatus(state: string, kind?: string): WorkStatusView {
  const entry = STATES[key(state)];
  const detail =
    (kind && KIND_DETAILS[kind as WorkKind]?.[state]) ?? entry?.detail;
  if (entry) {
    const { detail: _ignored, ...rest } = entry;
    return detail ? { ...rest, detail } : rest;
  }
  return {
    label: state
      .replace(/([a-z])([A-Z])/g, "$1 $2")
      .replace(/[_-]/g, " ")
      .replace(/^./, (c) => c.toUpperCase()),
    tone: "idle",
    group: "waiting",
  };
}

/**
 * How a script run stands or ended, in the words above. A run the researcher
 * stopped is stored as interrupted.
 */
export const runOutcomeLabel = (outcome: string) =>
  workStatus(outcome === "interrupted" ? "stopped" : outcome).label;
