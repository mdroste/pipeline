// Pure per-run view state for the review run queue. Each queued review owns a
// RunView built from its tagged `pipeline:*` events; the queue entry fills in
// what events cannot (status after a window reload, failure, cancellation).

import type {
  LogEntry,
  PassStatus,
  PassTiming,
  PipelineState,
  ProviderLimitNotice,
  ReviewRoutingSummary,
  RuntimeStage,
  RuntimeStageKind,
  SessionResponse,
  TokenTotals,
  UsageState,
} from "./reviewRuntimeTypes";
import type { PipelineResult, QueuedRun, ToolCallCounts } from "./reviewTypes";

export interface RunView {
  state: PipelineState;
  /** A report read failed; the review itself still finished successfully. */
  resultError: string | null;
  logs: LogEntry[];
  usage: UsageState;
  runStartedAt: number | null;
  passTimes: Record<string, PassTiming>;
  stageHistory: RuntimeStage[];
  reviewRouting: ReviewRoutingSummary | null;
  providerLimitNotices: ProviderLimitNotice[];
  /** Set once the run reached a terminal state. Tauri events and command
   *  responses travel separately, so a stage event still queued for delivery
   *  must not regress the finished view. */
  terminal: boolean;
  stageSequence: number;
}

/** Maximum log entries kept per run. */
export const LOG_MAX = 10000;
/** When truncating, keep this many entries. */
const LOG_KEEP = 8000;

// A batch can retain its rows for much longer than the native report cache.
// Count UTF-16 text in the live console independently of each run's line cap.
const logSizes = new WeakMap<LogEntry[], number>();
function lineBytes({ line, request, response }: LogEntry) {
  return (
    2 *
    (line.length +
      (response?.text.length ?? 0) +
      (request?.prompt?.length ?? 0) +
      (request?.system_prompt?.length ?? 0) +
      (request?.shared_context?.length ?? 0))
  );
}

/** Keep the open and running reviews first, then the newest finished reviews. */
export function limitRunLogs(
  views: Record<string, RunView>,
  selected: string | null,
  bytes = 64 * 1024 * 1024,
  entries = 100_000,
) {
  const keys = Object.keys(views).reverse();
  const order = [
    ...(selected && keys.includes(selected) ? [selected] : []),
    ...keys.filter((key) => key !== selected && !views[key].terminal),
    ...keys.filter((key) => key !== selected && views[key].terminal),
  ];
  let next = views;
  for (const key of order) {
    const view = views[key];
    const logs = view.logs;
    if (!logs.length) continue;
    let size = logSizes.get(logs);
    if (size === undefined) {
      size = logs.reduce((sum, entry) => sum + lineBytes(entry), 0);
      logSizes.set(logs, size);
    }
    if (size <= bytes && logs.length <= entries) {
      bytes -= size;
      entries -= logs.length;
      continue;
    }
    let start = logs.length;
    while (entries && start > 0) {
      const cost = lineBytes(logs[start - 1]);
      if (cost > bytes) break;
      bytes -= cost;
      entries--;
      start--;
    }
    if (next === views) next = { ...views };
    next[key] = { ...view, logs: logs.slice(start) };
  }
  return next;
}

function emptyTotals(): TokenTotals {
  return {
    input: 0,
    output: 0,
    cached: 0,
    cacheWrite: 0,
    modelRoundTrips: 0,
    toolCalls: {
      text_file: 0,
      image: 0,
      web: 0,
      shell_or_other: 0,
      unknown: 0,
    },
  };
}

export const EMPTY_USAGE: UsageState = { total: emptyTotals(), bySession: {} };

export function emptyRunView(startedAt: number | null = null): RunView {
  return {
    state: { kind: "idle" },
    resultError: null,
    logs: [],
    usage: EMPTY_USAGE,
    runStartedAt: startedAt,
    passTimes: {},
    stageHistory: [],
    reviewRouting: null,
    providerLimitNotices: [],
    terminal: false,
    stageSequence: 0,
  };
}

const STAGE_KINDS: readonly RuntimeStageKind[] = [
  "extracting",
  "orienting",
  "dispatching",
  "merging",
  "synthesizing",
  "done",
];

function isStageKind(value: unknown): value is RuntimeStageKind {
  return STAGE_KINDS.includes(value as RuntimeStageKind);
}

/** The progress state for a stage kind, with no pass results yet. */
function stateForStage(kind: RuntimeStageKind): PipelineState | null {
  switch (kind) {
    case "extracting":
    case "orienting":
      return { kind };
    case "dispatching":
    case "merging":
    case "synthesizing":
      return { kind, passes: {} };
    default:
      return null;
  }
}

export interface StagePayload {
  stage: string;
  id: string;
  label: string;
  stepIds: string[];
  stepLabels?: string[];
  mergeStepIds?: string[];
  mergeStepLabels?: string[];
  skipped?: boolean;
}

export function applyStage(
  view: RunView,
  payload: StagePayload,
  now?: number,
): RunView {
  if (view.terminal || !isStageKind(payload.stage)) return view;
  const {
    stage,
    id,
    label,
    stepIds,
    stepLabels = [],
    mergeStepIds = [],
    mergeStepLabels = [],
    skipped = false,
  } = payload;
  const sequence = view.stageSequence + 1;
  const stageHistory = view.stageHistory.map((entry, index) =>
    index === view.stageHistory.length - 1 && entry.status === "active"
      ? {
          ...entry,
          status: "done" as const,
          ...(now !== undefined && { endedAt: now }),
        }
      : entry,
  );
  stageHistory.push({
    id: id || `runtime-${sequence}`,
    kind: stage,
    label,
    stepIds,
    stepLabels,
    mergeStepIds,
    mergeStepLabels,
    passes: {},
    status: skipped ? "skipped" : "active",
    ...(now !== undefined && { startedAt: now }),
  });
  const next = skipped || stage === "done" ? null : stateForStage(stage);
  return {
    ...view,
    stageSequence: sequence,
    stageHistory,
    state: next ?? view.state,
  };
}

export function applyPass(
  view: RunView,
  payload: { name: string; status: string; item?: string | null },
  now: number,
): RunView {
  const { name } = payload;
  const status = payload.status as PassStatus;
  let passTimes = view.passTimes;
  if (status !== "pending") {
    const current = passTimes[name];
    if (status === "running") {
      // First "running" marks the start; retries keep the original start.
      if (!current || current.end !== undefined)
        passTimes = { ...passTimes, [name]: { start: now } };
    } else {
      // done / error close out the pass.
      passTimes = {
        ...passTimes,
        [name]: { start: current?.start ?? now, end: now },
      };
    }
  }
  const state =
    view.state.kind === "dispatching" ||
    view.state.kind === "merging" ||
    view.state.kind === "synthesizing"
      ? { ...view.state, passes: { ...view.state.passes, [name]: status } }
      : view.state;
  const stageHistory = view.stageHistory.map((entry, index) =>
    index === view.stageHistory.length - 1 && entry.status === "active"
      ? {
          ...entry,
          passes: { ...entry.passes, [name]: status },
          ...(payload.item && {
            items: { ...entry.items, [name]: payload.item },
          }),
        }
      : entry,
  );
  return { ...view, passTimes, state, stageHistory };
}

export interface UsagePayload {
  session: number | null;
  input_tokens: number;
  output_tokens: number;
  cached_input_tokens?: number;
  cache_write_input_tokens?: number;
  model_round_trips?: number;
  tool_calls?: Partial<ToolCallCounts>;
}

function addTotals(current: TokenTotals, payload: UsagePayload): TokenTotals {
  const tools = payload.tool_calls ?? {};
  return {
    input: current.input + payload.input_tokens,
    output: current.output + payload.output_tokens,
    cached: current.cached + (payload.cached_input_tokens ?? 0),
    cacheWrite: current.cacheWrite + (payload.cache_write_input_tokens ?? 0),
    modelRoundTrips: current.modelRoundTrips + (payload.model_round_trips ?? 0),
    toolCalls: {
      text_file: current.toolCalls.text_file + (tools.text_file ?? 0),
      image: current.toolCalls.image + (tools.image ?? 0),
      web: current.toolCalls.web + (tools.web ?? 0),
      shell_or_other:
        current.toolCalls.shell_or_other + (tools.shell_or_other ?? 0),
      unknown: current.toolCalls.unknown + (tools.unknown ?? 0),
    },
  };
}

export function applyUsage(view: RunView, payload: UsagePayload): RunView {
  const bySession = { ...view.usage.bySession };
  if (payload.session != null) {
    bySession[payload.session] = addTotals(
      bySession[payload.session] ?? emptyTotals(),
      payload,
    );
  }
  return {
    ...view,
    usage: { total: addTotals(view.usage.total, payload), bySession },
  };
}

export function applyProviderLimit(
  view: RunView,
  notice: ProviderLimitNotice,
): RunView {
  const notices = view.providerLimitNotices.filter(
    (existing) => existing.pass_key !== notice.pass_key,
  );
  notices.push(notice);
  return { ...view, providerLimitNotices: notices.slice(-20) };
}

/** The text a window holds once `piece` arrives, or null to keep what it has:
 *  a finished answer stays, and a piece whose start was missed waits for the
 *  whole text, which is sent again every few seconds. */
function joinResponse(
  held: SessionResponse | undefined,
  piece: SessionResponse,
): SessionResponse | null {
  if (piece.state === "streaming" && held && held.state !== "streaming")
    return null;
  if (!piece.offset) return piece;
  if (held?.stream !== piece.stream || held?.text.length !== piece.offset)
    return null;
  return { ...piece, text: held.text + piece.text, offset: 0 };
}

/** Append flushed log lines, dropping the oldest beyond the cap while keeping
 *  every LLM request summary whose session would otherwise vanish. */
export function appendLogs(
  logs: LogEntry[],
  pending: LogEntry[],
  now = Date.now(),
): LogEntry[] {
  // A session has one response entry. Its live text arrives in pieces and is
  // joined here; a whole answer replaces whatever was held.
  const held = new Map<number, SessionResponse>();
  for (const entry of logs)
    if (entry.response && entry.session != null)
      held.set(entry.session, entry.response);
  const replacements = new Map<number, LogEntry>();
  for (const entry of pending) {
    if (!entry.response || entry.session == null) continue;
    const response = joinResponse(held.get(entry.session), entry.response);
    if (!response) continue;
    held.set(entry.session, response);
    replacements.set(entry.session, entry);
  }
  let next = logs.filter(
    (entry) =>
      !entry.response ||
      entry.session == null ||
      !replacements.has(entry.session),
  );
  for (const entry of pending) {
    if (!entry.response || entry.session == null) next.push(entry);
    else if (replacements.get(entry.session) === entry)
      next.push({ ...entry, response: held.get(entry.session) });
  }
  // At most 128 previews (8 MiB from the backend) per run. Older complete
  // responses remain available through the lazy saved-artifact reader.
  const responseEntries = next.filter((entry) => entry.response);
  if (responseEntries.length > 128) {
    const retained = new Set(responseEntries.slice(-128));
    next = next.map((entry) => {
      if (!entry.response || retained.has(entry)) return entry;
      const { response: _response, ...summary } = entry;
      return {
        ...summary,
        line: "Earlier response preview released; open Saved responses after the review.",
      };
    });
  }
  if (next.length <= LOG_MAX) return next;
  // Reserve session records before choosing recent activity, including records
  // at the tail boundary. Slicing the tail again could silently lose those.
  const records = new Map<string, LogEntry>();
  for (const entry of next) {
    if ((entry.request || entry.response) && entry.session != null)
      records.set(
        `${entry.session}:${entry.response ? "response" : "request"}`,
        entry,
      );
  }
  const protectedEntries = new Set(
    Array.from(records.values()).slice(-LOG_KEEP),
  );
  let activityRoom = LOG_KEEP - protectedEntries.size;
  const retained: LogEntry[] = [];
  for (let index = next.length - 1; index >= 0; index--) {
    const entry = next[index];
    if (protectedEntries.has(entry)) retained.push(entry);
    else if (activityRoom > 0) {
      retained.push(entry);
      activityRoom--;
    }
  }
  retained.reverse();
  return [
    {
      line: `… earlier log lines dropped (${LOG_KEEP} recent lines kept; request summaries retained) …`,
      session: null,
      label: null,
      level: "info",
      t: now,
    },
    ...retained,
  ];
}

function settleStages(
  stages: RuntimeStage[],
  status: "done" | "failed",
): RuntimeStage[] {
  return stages.map((entry) =>
    entry.status === "active" ? { ...entry, status } : entry,
  );
}

export function completeRun(view: RunView, result: PipelineResult): RunView {
  return {
    ...view,
    terminal: true,
    state: {
      kind: "done",
      markdown: result.markdown,
      report: result.report,
      extractedText: result.extracted_text,
      runId: result.run_id ?? null,
    },
    stageHistory: settleStages(view.stageHistory, "done"),
  };
}

/** The stop messages Pipeline itself writes (see cancellation.rs and
 *  syncWithQueue). A provider error that merely mentions "cancelled" is a
 *  failure, not a stop. */
export function isCancellationMessage(message: string | undefined): boolean {
  if (!message) return false;
  return (
    message === "Pipeline cancelled" ||
    message === "Pipeline cancelled by interrupt" ||
    message.startsWith("Pipeline cancelled during ") ||
    message === "Review stopped." ||
    message === "Stopped before it started." ||
    // Written by earlier versions.
    message === "Review cancelled." ||
    message === "Cancelled before it started."
  );
}

/** `lastStage` stands in for the failing stage when no events were seen. */
function failRun(
  view: RunView,
  message: string,
  lastStage?: string | null,
  cancelled = false,
): RunView {
  if (view.state.kind === "error") return view;
  const fallback =
    isStageKind(lastStage) && lastStage !== "done" ? lastStage : undefined;
  return {
    ...view,
    terminal: true,
    state: {
      kind: "error",
      message,
      failedAt: view.state.kind === "idle" ? fallback : view.state.kind,
      ...(cancelled ? { cancelled: true } : {}),
    },
    stageHistory: settleStages(view.stageHistory, "failed"),
  };
}

/** The run's usage as the queue counted it. A window that was open throughout
 *  has counted at least as much. */
function restoreUsage(view: RunView, run: QueuedRun): UsageState {
  const { usage } = view;
  if (!run.usage) return usage;
  const total = addTotals(emptyTotals(), { session: null, ...run.usage });
  const counted = ({ input, output }: TokenTotals) => input + output;
  return counted(total) > counted(usage.total) ? { ...usage, total } : usage;
}

/** What the queue kept of a run whose earlier events this window missed:
 *  every stage it reported with each reviewer's status and timing, the
 *  reviewers it chose, and the tokens it used. The queue records them by the
 *  rules above. */
function restoreFromQueue(view: RunView, run: QueuedRun): RunView {
  const usage = restoreUsage(view, run);
  const stages = view.stageHistory.length === 0 ? (run.stages ?? []) : [];
  const reviewRouting = view.reviewRouting ?? run.reviewRouting ?? null;
  if (
    stages.length === 0 &&
    reviewRouting === view.reviewRouting &&
    usage === view.usage
  )
    return view;
  if (stages.length === 0) return { ...view, reviewRouting, usage };
  return {
    ...view,
    reviewRouting,
    usage,
    stageHistory: stages,
    stageSequence: stages.length,
    passTimes: { ...run.passTimes, ...view.passTimes },
  };
}

/** Bring a view in line with its queue entry. Covers runs first seen through
 *  the queue (after a window reload, events from before it are gone) and the
 *  terminal transitions that arrive only as queue status. */
export function syncWithQueue(
  view: RunView | undefined,
  run: QueuedRun,
): RunView {
  const current = view ?? emptyRunView(run.startedAt);
  switch (run.status) {
    case "queued":
      return current;
    case "running": {
      if (current.state.kind !== "idle") {
        return current.runStartedAt === null && run.startedAt !== null
          ? { ...current, runStartedAt: run.startedAt }
          : current;
      }
      const stage = isStageKind(run.stage) ? stateForStage(run.stage) : null;
      return {
        ...restoreFromQueue(current, run),
        runStartedAt: current.runStartedAt ?? run.startedAt,
        state: stage ?? { kind: "extracting" },
      };
    }
    case "done":
      return current.terminal
        ? current
        : {
            ...current,
            terminal: true,
            stageHistory: settleStages(current.stageHistory, "done"),
          };
    case "failed":
      return failRun(
        restoreFromQueue(current, run),
        run.error ?? "The review failed.",
        run.stage,
      );
    case "cancelled":
      return failRun(
        restoreFromQueue(current, run),
        run.startedAt === null
          ? "Stopped before it started."
          : "Review stopped.",
        run.stage,
        true,
      );
  }
}
