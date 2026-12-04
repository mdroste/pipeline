import type { StatusTone } from "../ui/Badge";

export type WorkGroup = "attention" | "running" | "waiting" | "finished";
/** Presentation only; runtime state and recovery remain owned by each feature. */
export function workStatus(state: string): {
  label: string;
  tone: StatusTone;
  group: WorkGroup;
} {
  const key = state.replace(/[_ -]/g, "").toLowerCase();
  const labels: Record<string, string> = {
    attention: "Needs attention",
    awaitingselection: "Needs selection",
    awaitingapproval: "Needs approval",
    waitingforapproval: "Needs approval",
    blocked: "Blocked",
    interrupted: "Interrupted",
    failed: "Failed",
    error: "Failed",
    unknown: "Unknown",
    partial: "Partial result",
    exhausted: "Limit reached",
    // Legacy review status alone cannot establish a quality problem.
    degraded: "Finished",
    running: "Running",
    active: "Running",
    starting: "Starting",
    stopping: "Stopping",
    cancelling: "Stopping",
    queued: "Queued",
    scheduled: "Scheduled",
    paused: "Paused",
    waiting: "Waiting",
    draft: "Ready to start",
    ready: "Ready to start",
    pending: "Pending",
    finished: "Finished",
    completed: "Finished",
    done: "Finished",
    cancelled: "Stopped",
    canceled: "Stopped",
    stopped: "Stopped",
  };
  const attention = [
    "attention",
    "awaitingselection",
    "awaitingapproval",
    "waitingforapproval",
    "blocked",
    "interrupted",
    "failed",
    "error",
    "unknown",
    "partial",
    "exhausted",
  ].includes(key);
  const running = [
    "running",
    "active",
    "starting",
    "stopping",
    "cancelling",
  ].includes(key);
  const finished = [
    "degraded",
    "finished",
    "completed",
    "done",
    "cancelled",
    "canceled",
    "stopped",
  ].includes(key);
  return {
    label:
      labels[key] ??
      state
        .replace(/([a-z])([A-Z])/g, "$1 $2")
        .replace(/[_-]/g, " ")
        .replace(/^./, (c) => c.toUpperCase()),
    tone: ["failed", "error"].includes(key)
      ? "error"
      : attention
        ? "attention"
        : running
          ? "running"
          : ["finished", "completed", "done", "degraded"].includes(key)
            ? "ok"
            : "idle",
    group: attention
      ? "attention"
      : running
        ? "running"
        : finished
          ? "finished"
          : "waiting",
  };
}
