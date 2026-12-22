// Pure helpers for the in-progress review page: which log lines, model calls
// and token usage belong to one step, and when the page shows the step
// navigator instead of the plain queue or failure message.

import { summarizeLogs } from "./consolePresentation";
import type { DisplayStage, DisplaySubitem } from "./progressStages";
import type {
  LlmRequestDetails,
  LogEntry,
  PipelineState,
  RuntimeStage,
  SessionResponse,
  TokenTotals,
  UsageState,
} from "./reviewRuntimeTypes";
import type { QueuedRun } from "./reviewTypes";

/** What the right side of the run page shows. */
export type RunSelection =
  | { kind: "now" }
  /** One pass of a step, by its pass key ("technical/claude", "merge/x"). */
  | { kind: "pass"; key: string }
  /** A stage with no passes of its own (reading the paper, choosing reviewers). */
  | { kind: "stage"; id: string }
  | { kind: "activity" };

export const NOW: RunSelection = { kind: "now" };

export function sameSelection(a: RunSelection, b: RunSelection): boolean {
  if (a.kind !== b.kind) return false;
  if (a.kind === "pass" && b.kind === "pass") return a.key === b.key;
  if (a.kind === "stage" && b.kind === "stage") return a.id === b.id;
  return true;
}

/** Running, failed and cancelled reviews get the step navigator. A failed
 *  run known only from its queue entry has no stages to show, and a queued
 *  or finished one has nothing to inspect yet. */
export function showsRunWorkspace(
  run: QueuedRun | null,
  state: PipelineState,
  stageHistory: RuntimeStage[],
): boolean {
  if (!run) return false;
  if (run.status === "running") return true;
  if (run.status !== "failed" && run.status !== "cancelled") return false;
  return !(
    state.kind === "error" &&
    stageHistory.length === 0 &&
    state.failedAt === undefined
  );
}

/** Lines written while a session runs carry that session's id; the session's
 *  request line carries its pass. Lines from helper tasks can lack the pass,
 *  so they inherit it through their session. */
function sessionPasses(logs: LogEntry[]): Map<number, string> {
  const passes = new Map<number, string>();
  for (const entry of logs)
    if (entry.pass && entry.session != null && !passes.has(entry.session))
      passes.set(entry.session, entry.pass);
  return passes;
}

/** Every line that belongs to the selected step, in arrival order. */
export function selectionLines(
  logs: LogEntry[],
  selection: RunSelection,
): LogEntry[] {
  if (selection.kind === "activity") return logs;
  if (selection.kind === "now") return [];
  if (selection.kind === "stage")
    return logs.filter((entry) => entry.stage === selection.id);
  const passes = sessionPasses(logs);
  return logs.filter(
    (entry) =>
      entry.pass === selection.key ||
      (!entry.pass &&
        entry.session != null &&
        passes.get(entry.session) === selection.key),
  );
}

function addTotals(a: TokenTotals, b: TokenTotals): TokenTotals {
  return {
    input: a.input + b.input,
    output: a.output + b.output,
    cached: a.cached + b.cached,
    cacheWrite: a.cacheWrite + b.cacheWrite,
    modelRoundTrips: a.modelRoundTrips + b.modelRoundTrips,
    toolCalls: {
      text_file: a.toolCalls.text_file + b.toolCalls.text_file,
      image: a.toolCalls.image + b.toolCalls.image,
      web: a.toolCalls.web + b.toolCalls.web,
      shell_or_other: a.toolCalls.shell_or_other + b.toolCalls.shell_or_other,
      unknown: a.toolCalls.unknown + b.toolCalls.unknown,
    },
  };
}

export interface StepCall {
  id: number;
  label: string;
  request?: LlmRequestDetails;
  response?: SessionResponse;
  hasError: boolean;
  usage?: TokenTotals;
}

export interface StepActivity {
  lines: LogEntry[];
  /** Model calls this step made, oldest first (retries and fallbacks add more). */
  calls: StepCall[];
  /** Tokens across all of the step's calls; undefined when none reported. */
  usage?: TokenTotals;
}

export function stepActivity(
  logs: LogEntry[],
  usage: UsageState,
  selection: RunSelection,
): StepActivity {
  const lines = selectionLines(logs, selection);
  const calls: StepCall[] = summarizeLogs(lines).sessions.map((session) => ({
    id: session.id,
    label: session.label,
    request: session.request,
    response: session.response,
    hasError: session.hasError,
    usage: usage.bySession[session.id],
  }));
  let total: TokenTotals | undefined;
  for (const call of calls)
    if (call.usage) total = total ? addTotals(total, call.usage) : call.usage;
  return { lines, calls, usage: total };
}

/** Request summaries say nothing new about progress. Response snapshots do:
 *  their line says the call is writing, has answered or has failed, and a
 *  call that only streams text (a Codex turn without tools) has no other. */
function isProgressLine(entry: LogEntry): boolean {
  return !entry.request && entry.line.trim().length > 0;
}

/** The newest progress line for each pass and each stage, for the Now view. */
export function latestLines(logs: LogEntry[]): {
  byPass: Map<string, string>;
  byStage: Map<string, string>;
} {
  const passes = sessionPasses(logs);
  const byPass = new Map<string, string>();
  const byStage = new Map<string, string>();
  for (let index = logs.length - 1; index >= 0; index--) {
    const entry = logs[index];
    if (!isProgressLine(entry)) continue;
    const pass =
      entry.pass ??
      (entry.session != null ? passes.get(entry.session) : undefined);
    if (pass && !byPass.has(pass)) byPass.set(pass, entry.line);
    if (entry.stage && !byStage.has(entry.stage))
      byStage.set(entry.stage, entry.line);
  }
  return { byPass, byStage };
}

/** What a navigator row opens: a pass, or a preparation stage once it began.
 *  Planned rows that have not been announced yet open nothing. */
export function subitemSelection(subitem: DisplaySubitem): RunSelection | null {
  if (subitem.passKey) return { kind: "pass", key: subitem.passKey };
  if (subitem.stageId && subitem.status !== "pending")
    return { kind: "stage", id: subitem.stageId };
  return null;
}

/** A stage that runs one pass shows that pass on its own row. */
export function inlinePassOf(stage: DisplayStage): DisplaySubitem | null {
  return stage.subitems.length === 1 ? stage.subitems[0] : null;
}

/** The stage the live view describes: the one under way, else the one that
 *  stopped the review. Its row opens that view instead of a step. */
export function liveStage(stages: DisplayStage[]): DisplayStage | undefined {
  return (
    stages.find((stage) => stage.status === "active") ??
    [...stages].reverse().find((stage) => stage.status === "failed")
  );
}

/** A stage row opens its single pass, or itself when it has no rows below. */
export function stageSelection(stage: DisplayStage): RunSelection | null {
  const inline = inlinePassOf(stage);
  if (inline) return subitemSelection(inline);
  if (
    stage.subitems.length === 0 &&
    stage.kind !== "done" &&
    (stage.status === "active" ||
      stage.status === "done" ||
      stage.status === "failed")
  )
    return { kind: "stage", id: stage.runtimeId ?? stage.id };
  return null;
}

/** The navigator row a selection points at, with the stage it sits in. */
export function findSelection(
  stages: DisplayStage[],
  selection: RunSelection,
): { stage: DisplayStage; item: DisplaySubitem | null } | null {
  if (selection.kind === "now" || selection.kind === "activity") return null;
  for (const stage of stages) {
    const own = stageSelection(stage);
    if (own && sameSelection(own, selection))
      return { stage, item: inlinePassOf(stage) };
    for (const item of stage.subitems) {
      const target = subitemSelection(item);
      if (target && sameSelection(target, selection)) return { stage, item };
    }
  }
  return null;
}

/** The provider each pass called last ("Claude", "Codex"), from its request line. */
export function passProviders(logs: LogEntry[]): Map<string, string> {
  const providers = new Map<string, string>();
  for (const entry of logs)
    if (entry.request && entry.pass)
      providers.set(
        entry.pass,
        entry.request.provider_label || entry.request.provider,
      );
  return providers;
}
