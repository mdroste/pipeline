import { listenConversationEvents } from "../lib/workbench/events";
import { useEffect, useRef } from "react";
import { emit, listen } from "@tauri-apps/api/event";
import type { BatchJob, QueuedRun } from "../lib/reviewTypes";
import type { DepsReport } from "../lib/settingsTypes";
import { claudeSignInEnding, claudeSignInNotice } from "../lib/claudeSignIn";
import { readAppPreferences } from "../lib/appPreferences";
import {
  automationNotice,
  deliverNotice,
  notificationsAllowed,
  workspaceNotice,
  type AppNotice,
  type AutomationNoticePayload,
} from "../lib/appNotifications";
import { taskClient } from "../lib/taskClient";

// Research-check notices raised as the app started wait for this signal.
const researchNoticesReady = async () => emit("workbench-research-listening");

const SIGN_IN_NOTICE_KEY = "pipeline-claude-sign-in-notice";
/** Pipeline can stay open for days after its last connection check. */
const SIGN_IN_CHECK_MS = 60 * 60 * 1000;

/** Subscribe at the shell, so navigating away from a feature doesn't mute it. */
export function useAppNotifications(
  runs: QueuedRun[],
  dependencies?: DepsReport | null,
) {
  const seen = useRef(new Map<string, number>());
  const previousStatus = useRef(new Map<string, QueuedRun["status"]>());
  const deliver = (notice: AppNotice | null) => {
    if (!notice) return;
    const key = `${notice.kind}:${notice.id}`;
    const now = Date.now();
    const last = seen.current.get(key);
    if (last !== undefined && (notice.uniqueEvent || now - last < 5000)) return;
    seen.current.set(key, now);
    if (seen.current.size > 500)
      seen.current.delete(seen.current.keys().next().value!);
    void deliverNotice(notice);
  };
  // Announce each review that finishes while this window watches it. A
  // review first seen already finished (after a reload) is not announced.
  useEffect(() => {
    const previous = previousStatus.current;
    previousStatus.current = new Map(runs.map((run) => [run.key, run.status]));
    for (const run of runs) {
      const action: NonNullable<AppNotice["action"]> = run.runId
        ? { label: "Open report", route: { page: "history", runId: run.runId } }
        : { label: "Open Reviews", route: { page: "history" } };
      const before = previous.get(run.key);
      if (before !== "queued" && before !== "running") continue;
      if (run.status === "done")
        deliver({
          id: `review:${run.key}`,
          action,
          uniqueEvent: true,
          desktopBody: "Open Reviews to read the report.",
          kind: run.partial ? "failure" : "completion",
          title: run.partial
            ? "Review finished with errors"
            : "Review complete",
          body: run.partial
            ? `${run.label}: open the report to inspect the failed steps.`
            : `${run.label} is ready to read.`,
        });
      if (run.status === "failed")
        deliver({
          id: `review-error:${run.key}`,
          action,
          uniqueEvent: true,
          desktopBody: "Open Reviews to inspect the error.",
          kind: "failure",
          title: "Review failed",
          body: `${run.label}: open it from Reviews to inspect the error.`,
        });
    }
  }, [runs]);
  // Each stage of a sign-in's end is announced once, across restarts.
  useEffect(() => {
    const announce = () => {
      const ending = claudeSignInEnding(dependencies);
      if (!ending) return;
      const notice = claudeSignInNotice(ending);
      const focused =
        document.hasFocus() && document.visibilityState === "visible";
      if (
        localStorage.getItem(SIGN_IN_NOTICE_KEY) === notice.id ||
        !notificationsAllowed(notice.kind, readAppPreferences(), focused)
      )
        return;
      localStorage.setItem(SIGN_IN_NOTICE_KEY, notice.id);
      deliver(notice);
    };
    announce();
    const timer = setInterval(announce, SIGN_IN_CHECK_MS);
    return () => clearInterval(timer);
  }, [dependencies]);
  useEffect(() => {
    let live = true;
    let jobs: BatchJob[] = [];
    const handle = (notice: AppNotice | null) => {
      if (live) deliver(notice);
    };
    const pending = [
      listenConversationEvents(({ payload }) =>
        handle(workspaceNotice(payload)),
      ),
      ...["tasks", "missions", "discovery"].map((source) =>
        listen<AutomationNoticePayload>(`${source}:notice`, ({ payload }) =>
          handle(automationNotice(source, payload)),
        ),
      ),
      listen<{ workspaceId: string; checkId: string }>(
        "workbench-research-attention",
        ({ payload }) =>
          handle({
            id: `research:${payload.workspaceId}:${payload.checkId}`,
            kind: "attention",
            title: "Research check needs attention",
            action: {
              label: "Open project",
              route: {
                page: "workspace",
                projectId: payload.workspaceId,
                surface: "project",
                destination: "overview",
              },
            },
            body: "Open the project’s checks to inspect the change.",
            // The app shows its own notice, which names the project.
            toast: false,
          }),
      ),
      listen<BatchJob[]>("batch:progress", ({ payload }) => {
        jobs = payload;
      }),
      listen("batch:done", () => {
        if (
          jobs.length &&
          jobs.every(
            (job) => job.status === "cancelled" || job.status === "pending",
          )
        )
          return;
        const failed = jobs.some((job) =>
          ["partial", "failed", "interrupted"].includes(job.status),
        );
        const runIds = jobs.flatMap((job) => (job.run_id ? [job.run_id] : []));
        handle({
          id: `batch:${runIds.join(",")}`,
          uniqueEvent: !!runIds.length,
          action: { label: "Open batch", route: { page: "batch" } },
          kind: failed ? "failure" : "completion",
          title: failed ? "Batch finished with errors" : "Batch finished",
          body: "Open Reviews to inspect completed reports and any failures.",
        });
      }),
    ].map((registration) => registration.catch(() => () => {}));
    // Notices raised before this window could hear them wait for this call. The
    // sidebar mark's listeners register first, in useAppAttention.
    void Promise.all(pending).then(() => {
      if (!live) return;
      void taskClient.noticesReady().catch(() => {});
      void researchNoticesReady().catch(() => {});
    });
    return () => {
      live = false;
      pending.forEach((p) => void p.then((off) => off()).catch(() => {}));
    };
  }, []);
}
