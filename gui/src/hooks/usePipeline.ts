import { useState, useEffect, useCallback, useRef } from "react";
import { listen, UnlistenFn } from "@tauri-apps/api/event";
import { router } from "../lib/router";
import type { QueuedRun, RunQueueSnapshot } from "../lib/reviewTypes";
import type {
  LlmRequestDetails,
  LogEntry,
  ProviderLimitNotice,
  ReviewRoutingSummary,
  ReviewUpdatesError,
  SessionResponse,
} from "../lib/reviewRuntimeTypes";
import {
  appendLogs,
  applyPass,
  applyProviderLimit,
  applyStage,
  applyUsage,
  completeRun,
  emptyRunView,
  syncWithQueue,
  type RunView,
  type StagePayload,
  type UsagePayload,
} from "../lib/runViews";
import {
  appClient,
  type EnqueueRunRequest,
  type StartBatchRequest,
} from "../lib/appClient";
import { workbenchErrorMessage } from "../lib/workbenchError";

/** How long (ms) log lines wait before they are flushed to state. */
const LOG_FLUSH_DELAY = 200;
/** Only the review page shows logs. Elsewhere a flush re-renders for nothing. */
const BACKGROUND_LOG_FLUSH_DELAY = 2000;

export type { RunView };

/** Events from one run carry its queue key; untagged events are ignored. */
type Tagged<T> = T & { runKey?: string };

/** Follow every review in the run queue: its queue entry plus a live view
 *  (progress, console, usage, result) built from its tagged events. */
export function usePipeline(selectedKey: string | null = null) {
  const [queue, setQueue] = useState<RunQueueSnapshot>({ limit: 1, runs: [] });
  const [views, setViews] = useState<Record<string, RunView>>({});
  const [listenersReady, setListenersReady] = useState(false);
  const [setupError, setSetupError] = useState<ReviewUpdatesError | null>(null);
  // Buffer incoming log lines per run to avoid O(n) array copies per event.
  // The first line after a flush arms a timer, which then moves every buffer
  // into state in a single update.
  const logBuffer = useRef(new Map<string, LogEntry[]>());
  const flushTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const requestedResults = useRef(new Map<string, symbol>());
  // The stage each run is in, so log lines can be filed under the step that
  // wrote them even when they carry no pass key (extraction, orientation).
  const activeStages = useRef(new Map<string, string>());
  const queueGeneration = useRef(0);

  const updateView = useCallback(
    (key: string | undefined, update: (view: RunView) => RunView) => {
      if (!key) return;
      setViews((previous) => ({
        ...previous,
        [key]: update(previous[key] ?? emptyRunView()),
      }));
    },
    [],
  );

  const applyQueue = useCallback((snapshot: RunQueueSnapshot) => {
    queueGeneration.current++;
    setQueue(snapshot);
    // The queue is authoritative: views of dismissed or pruned runs go.
    setViews((previous) => {
      const next: Record<string, RunView> = {};
      for (const run of snapshot.runs)
        next[run.key] = syncWithQueue(previous[run.key], run);
      return next;
    });
    const live = new Set(snapshot.runs.map((run) => run.key));
    for (const key of requestedResults.current.keys())
      if (!live.has(key)) requestedResults.current.delete(key);
    for (const key of logBuffer.current.keys())
      if (!live.has(key)) logBuffer.current.delete(key);
  }, []);

  useEffect(() => {
    let mounted = true;

    const flushLogs = () => {
      flushTimer.current = null;
      if (!mounted || logBuffer.current.size === 0) return;
      const pending = logBuffer.current;
      logBuffer.current = new Map();
      setViews((previous) => {
        const next = { ...previous };
        for (const [key, lines] of pending)
          next[key] = {
            ...(next[key] ?? emptyRunView()),
            logs: appendLogs(next[key]?.logs ?? [], lines),
          };
        return next;
      });
    };

    async function setup(): Promise<UnlistenFn[]> {
      // Register all listeners concurrently so there's no window where
      // some events are captured and others aren't.
      const registrations = await Promise.allSettled([
        listen<Tagged<StagePayload>>("pipeline:stage", (event) => {
          if (!mounted) return;
          const { runKey, id, stage, skipped } = event.payload;
          // Skipped events announce the schedule; they do not start a stage.
          if (runKey && id && !skipped && stage !== "done")
            activeStages.current.set(runKey, id);
          updateView(event.payload.runKey, (view) =>
            applyStage(view, event.payload, Date.now()),
          );
        }),
        listen<Tagged<{ name: string; status: string; item?: string | null }>>(
          "pipeline:pass",
          (event) => {
            if (!mounted) return;
            const now = Date.now();
            updateView(event.payload.runKey, (view) =>
              applyPass(view, event.payload, now),
            );
          },
        ),
        listen<Tagged<ReviewRoutingSummary>>("pipeline:routing", (event) => {
          if (!mounted) return;
          const { runKey, ...routing } = event.payload;
          updateView(runKey, (view) => ({ ...view, reviewRouting: routing }));
        }),
        listen<Tagged<ProviderLimitNotice>>(
          "pipeline:provider-limit",
          (event) => {
            if (!mounted) return;
            const { runKey, ...notice } = event.payload;
            updateView(runKey, (view) => applyProviderLimit(view, notice));
          },
        ),
        listen<
          Tagged<{
            line: string;
            session?: number | null;
            label?: string | null;
            level?: string;
            pass?: string | null;
            request?: LlmRequestDetails;
            response?: SessionResponse;
          }>
        >("pipeline:log", (event) => {
          if (!mounted || !event.payload.runKey) return;
          const pending = logBuffer.current.get(event.payload.runKey) ?? [];
          const stage = activeStages.current.get(event.payload.runKey);
          pending.push({
            line: event.payload.line,
            session: event.payload.session ?? null,
            label: event.payload.label ?? null,
            level: event.payload.level ?? "info",
            t: Date.now(),
            ...(event.payload.pass ? { pass: event.payload.pass } : {}),
            ...(stage ? { stage } : {}),
            ...(event.payload.request
              ? { request: event.payload.request }
              : {}),
            ...(event.payload.response
              ? { response: event.payload.response }
              : {}),
          });
          logBuffer.current.set(event.payload.runKey, pending);
          flushTimer.current ??= setTimeout(
            flushLogs,
            router.getSnapshot().route.page === "main"
              ? LOG_FLUSH_DELAY
              : BACKGROUND_LOG_FLUSH_DELAY,
          );
        }),
        // Usage events are infrequent (one per LLM call), so update state
        // directly rather than through the log buffer.
        listen<Tagged<UsagePayload>>("pipeline:usage", (event) => {
          if (!mounted) return;
          updateView(event.payload.runKey, (view) =>
            applyUsage(view, event.payload),
          );
        }),
        listen<RunQueueSnapshot>("runs:queue", (event) => {
          if (mounted) applyQueue(event.payload);
        }),
      ]);
      const unlisteners = registrations.flatMap((registration) =>
        registration.status === "fulfilled" ? [registration.value] : [],
      );
      const failed = registrations.find(
        (registration): registration is PromiseRejectedResult =>
          registration.status === "rejected",
      );
      if (failed) {
        // Promise.all would discard successful registrations when one listener
        // fails. Tear those down before surfacing the fatal setup error.
        unlisteners.forEach((unlisten) => unlisten());
        throw failed.reason;
      }

      if (mounted) setListenersReady(true);
      // Listeners first, then the snapshot, so a run that starts in between
      // is never missed. Reviews survive a window reload; their progress
      // resumes from the queue entry.
      const initialGeneration = queueGeneration.current;
      appClient
        .runQueue()
        .then((snapshot) => {
          if (mounted && queueGeneration.current === initialGeneration)
            applyQueue(snapshot);
        })
        .catch((error: unknown) => {
          console.warn("Unable to load the review queue:", error);
        });
      return unlisteners;
    }

    const setupPromise = setup();
    // If listener registration fails, the start button (gated on
    // listenersReady) would otherwise stay disabled forever with no feedback.
    setupPromise.catch((e: unknown) => {
      if (!mounted) return;
      const message = workbenchErrorMessage(e);
      console.error("Failed to register Tauri event listeners:", e);
      setSetupError({
        message:
          "Could not receive review updates. Reload the window to reconnect.",
        details: message,
      });
    });

    return () => {
      mounted = false;
      requestedResults.current.clear();
      activeStages.current.clear();
      if (flushTimer.current) clearTimeout(flushTimer.current);
      flushTimer.current = null;
      setupPromise.then((fns) => fns.forEach((fn) => fn())).catch(() => {});
    };
  }, [applyQueue, updateView]);

  const loadResult = useCallback((key: string) => {
    if (requestedResults.current.has(key)) return;
    const request = Symbol(key);
    requestedResults.current.set(key, request);
    const update = (change: (view: RunView) => RunView) => {
      if (requestedResults.current.get(key) !== request) return;
      setViews((old) => (old[key] ? { ...old, [key]: change(old[key]) } : old));
    };
    update((view) => ({ ...view, resultError: null }));
    void appClient
      .queuedRunResult(key)
      .then((result) => {
        if (!result)
          throw new Error(
            "This report is no longer in memory. Open it from Review history.",
          );
        update((view) => completeRun(view, result));
      })
      .catch((error: unknown) => {
        update((view) => ({
          ...view,
          resultError: workbenchErrorMessage(error),
        }));
      });
  }, []);

  // Failures remain visible until an explicit retry; unrelated queue events
  // must not repeatedly fetch a report whose read failed.
  useEffect(() => {
    for (const run of queue.runs) {
      if (run.status !== "done" || !run.resultAvailable) continue;
      // Keep eager retrieval for older hosts which can evict the only copy.
      if (!run.resultRetained || run.key === selectedKey) {
        loadResult(run.key);
      } else if (requestedResults.current.delete(run.key)) {
        // Drop only the heavy result. Keep stage history, usage and errors.
        setViews((old) => {
          const view = old[run.key];
          if (view?.state.kind !== "done") return old;
          return { ...old, [run.key]: { ...view, state: { kind: "idle" } } };
        });
      }
    }
  }, [queue, loadResult, selectedKey]);

  const retryResult = useCallback(
    (key: string) => {
      requestedResults.current.delete(key);
      loadResult(key);
    },
    [loadResult],
  );

  /** Record a just-queued run before its first queue event arrives, so the
   *  caller can open it immediately. */
  const adopt = useCallback((runs: QueuedRun[]) => {
    queueGeneration.current++;
    setQueue((previous) => {
      const known = new Set(previous.runs.map((run) => run.key));
      const added = runs.filter((run) => !known.has(run.key));
      return added.length
        ? { ...previous, runs: [...previous.runs, ...added] }
        : previous;
    });
    setViews((previous) => {
      const next = { ...previous };
      for (const run of runs) next[run.key] = syncWithQueue(next[run.key], run);
      return next;
    });
  }, []);

  const enqueue = useCallback(
    async (request: EnqueueRunRequest) => {
      const run = await appClient.enqueueRun(request);
      adopt([run]);
      return run;
    },
    [adopt],
  );

  const enqueueBatch = useCallback(
    async (request: StartBatchRequest) => {
      const runs = await appClient.enqueueBatch(request);
      adopt(runs);
      return runs;
    },
    [adopt],
  );

  const enqueueRerun = useCallback(
    async (
      runId: string,
      opts?: {
        fromStep?: string;
        onlyFailed?: boolean;
        variables?: Record<string, string>;
        expectedFingerprint?: string;
      },
    ) => {
      const run = await appClient.enqueueRerun(
        runId,
        opts?.onlyFailed ?? false,
        opts?.fromStep,
        opts?.variables,
        opts?.expectedFingerprint,
      );
      adopt([run]);
      return run;
    },
    [adopt],
  );

  const cancel = useCallback(async (key: string) => {
    await appClient.cancelRun(key);
  }, []);

  const dismiss = useCallback(async (key?: string) => {
    await appClient.dismissRuns(key);
  }, []);

  return {
    queue,
    views,
    listenersReady,
    setupError,
    retryResult,
    enqueue,
    enqueueBatch,
    enqueueRerun,
    cancel,
    dismiss,
  };
}
