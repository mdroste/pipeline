// The review's progress as display rows: the planned schedule matched to the
// stages the executor has reported, one row per stage, or per run of stages
// that do one job. Shared by the step list and the Now view of the in-progress
// review page; Preview folds preparation into one numbered row with
// `numberedStages`. Stage names come from stageLabels; the executor's
// scheduling labels are never displayed.

import { isCancellationMessage } from "./runViews";
import { reviewStepLabel } from "./autoReview";
import type {
  PipelineState,
  PassStatus,
  RuntimeStage,
  ReviewRoutingSummary,
} from "./reviewRuntimeTypes";
import type { ExecutionPlanStage } from "./pipelineHelpers";
import { STAGE_LABELS, sharedPrefix, stageLabel } from "./stageLabels";

/** Human elapsed time from a millisecond span: 5 → "5s", 125 → "2m 5s". */
export function fmtElapsed(ms: number): string {
  const total = Math.max(0, Math.round(ms / 1000));
  const m = Math.floor(total / 60);
  const s = total % 60;
  return m > 0 ? `${m}m ${s}s` : `${s}s`;
}

const BASE_STAGES = (
  [
    "extracting",
    "orienting",
    "dispatching",
    "merging",
    "synthesizing",
    "done",
  ] as const
).map((key) => ({ key, label: STAGE_LABELS[key] }));

function titleize(key: string): string {
  return key.charAt(0).toUpperCase() + key.slice(1).replace(/_/g, " ");
}

function passStepId(key: string): string {
  if (key.startsWith("merge/")) return key.slice(6).split("/")[0];
  return key.split("/")[0];
}

/** A merge pass, named for the step whose reviewers' comments it combines. */
function combinedLabel(stepLabel: string): string {
  return `Combined comments: ${stepLabel}`;
}

/** `items` says what each run of a repeated step works on. `alone` is a step
 *  with its stage to itself, whose name the stage already has. */
function formatPassName(
  key: string,
  stepLabels = new Map<string, string>(),
  items: Record<string, string> = {},
  alone = false,
): string {
  // Handle "merge/stepId" keys
  if (key.startsWith("merge/")) {
    const base = key.slice(6);
    const stepId = base.split("/")[0];
    return combinedLabel(stepLabels.get(stepId) || titleize(base));
  }
  // Handle "stepId/agentName" keys
  const slash = key.indexOf("/");
  if (slash === -1) {
    return stepLabels.get(key) || titleize(key);
  }
  const base = key.slice(0, slash);
  const agent = key.slice(slash + 1);
  const label = stepLabels.get(base) || titleize(base);
  const item = items[key];
  if (item) {
    // "item_003/claude" is one of several models on the same item.
    const model = agent.split("/")[1];
    const name = model ? `${item} (${titleize(model)})` : item;
    if (alone) return name;
    const repeats = Object.keys(items).some(
      (other) => other !== key && other.startsWith(`${base}/`),
    );
    return repeats ? `${label}: ${name}` : label;
  }
  return `${label} (${titleize(agent)})`;
}

function stageIndex(kind: string, stages: typeof BASE_STAGES): number {
  const idx = stages.findIndex((s) => s.key === kind);
  return idx === -1 ? -1 : idx;
}

export type DisplayStatus =
  "done" | "active" | "pending" | "failed" | "skipped";

/** A row's state in the shared workStatus vocabulary. A failed row the
 *  researcher stopped reads Stopped, not Failed. */
export function displayStatusState(
  status: DisplayStatus,
  cancelled?: boolean,
): string {
  if (status === "failed") return cancelled ? "cancelled" : "failed";
  if (status === "active") return "running";
  if (status === "pending") return "notStarted";
  return status;
}

/** A pass as a row shows it. "stopped" is a pass the researcher's stop cut
 *  off, or one it kept from starting: neutral, never an error. */
export type DisplayPassStatus = PassStatus | "stopped";

/** A single pass's state in the shared workStatus vocabulary. */
export function passStatusState(status: DisplayPassStatus): string {
  if (status === "error") return "failed";
  if (status === "pending") return "notStarted";
  if (status === "stopped") return "cancelled";
  return status;
}

export interface DisplayStage {
  id: string;
  /** The executor's id for this stage once it started; log lines carry it. */
  runtimeId?: string;
  kind: string;
  label: string;
  status: DisplayStatus;
  /** A failed stage that only stopped because the researcher stopped the run. */
  cancelled?: boolean;
  subitems: DisplaySubitem[];
  startedAt?: number;
  endedAt?: number;
}

/** A row of the workflow overview: preparation is 1, then one number per
 *  execution wave. Merge and completion rows are unnumbered. */
export interface NumberedStage extends DisplayStage {
  number: number | null;
}

export interface DisplaySubitem {
  key: string;
  label: string;
  status: DisplayPassStatus;
  /** Set for a pass the executor announced; its key in `passTimes`. */
  passKey?: string;
  /** Set for a preparation row: the runtime stage it stands for. */
  stageId?: string;
}

function historyPlan(history: RuntimeStage[]): ExecutionPlanStage[] {
  const stages: ExecutionPlanStage[] = history.map((entry) => ({
    id: entry.id,
    kind: entry.kind,
    // The executor's label; stageLabel decides what is shown.
    label: entry.label,
    stepIds: entry.stepIds,
    stepLabels: entry.stepLabels,
  }));
  if (!stages.some((stage) => stage.kind === "done")) {
    stages.push({
      id: "done",
      kind: "done",
      label: STAGE_LABELS.done,
      stepIds: [],
    });
  }
  return stages;
}

function statusForPlannedSubitem(status: DisplayStatus): PassStatus {
  if (status === "done") return "done";
  if (status === "failed") return "error";
  if (status === "skipped") return "skipped";
  return "pending";
}

function statusForProcessingSubitem(stage: DisplayStage): DisplayPassStatus {
  if (stage.cancelled) return "stopped";
  if (stage.status === "active") return "running";
  return statusForPlannedSubitem(stage.status);
}

function routedAdaptiveSpecialists(routing: ReviewRoutingSummary): Array<{
  id: string;
  label: string;
}> {
  const grouped = [
    {
      kind: "subject",
      ids: routing.subjectIds ?? [],
      labels: routing.subjectLabels ?? [],
    },
    {
      kind: "method",
      ids: routing.methodIds ?? [],
      labels: routing.methodLabels ?? [],
    },
  ];
  if (grouped.some(({ ids, labels }) => ids.length > 0 || labels.length > 0)) {
    return grouped.flatMap(({ kind, ids, labels }) =>
      Array.from(
        { length: Math.max(ids.length, labels.length) },
        (_, index) => {
          const id = ids[index] || `${kind}-${index}`;
          return { id, label: labels[index] || titleize(id) };
        },
      ),
    );
  }
  return Array.from(
    {
      length: Math.max(
        routing.specialistIds.length,
        routing.specialistLabels.length,
      ),
    },
    (_, index) => {
      const id = routing.specialistIds[index] || `specialist-${index}`;
      return { id, label: routing.specialistLabels[index] || titleize(id) };
    },
  );
}

/** One row covering several stages reads "cancelled" only if no real failure is among them. */
function allCancelled(stages: DisplayStage[]): boolean {
  const failed = stages.filter((stage) => stage.status === "failed");
  return failed.length > 0 && failed.every((stage) => stage.cancelled);
}

/** Title of the combined extract + orient row: the stage under way (or the
 *  one that failed), so the row agrees with the sidebar and the Now view. */
function preparationStageTitle(stages: DisplayStage[]): string {
  const current =
    stages.find((stage) => stage.status === "failed") ??
    stages.find((stage) => stage.status === "active") ??
    stages[0];
  return current.label;
}

function isPreparation(stage: DisplayStage): boolean {
  return stage.kind === "extracting" || stage.kind === "orienting";
}

function combinedProcessingStatus(stages: DisplayStage[]): DisplayStatus {
  if (stages.some((stage) => stage.status === "failed")) return "failed";
  if (stages.some((stage) => stage.status === "active")) return "active";
  if (
    stages.every(
      (stage) => stage.status === "done" || stage.status === "skipped",
    )
  ) {
    return "done";
  }
  if (
    stages.some(
      (stage) => stage.status === "done" || stage.status === "skipped",
    )
  ) {
    return "active";
  }
  return "pending";
}

/** The status of stages that share a row. A part that failed doesn't end the
 *  row's work while a later stage runs, or while one is about to. */
function joinedStatus(stages: DisplayStage[], live: boolean): DisplayStatus {
  const has = (status: DisplayStatus) =>
    stages.some((stage) => stage.status === status);
  const begun = has("done") || has("failed");
  if (has("active") || (live && begun && has("pending"))) return "active";
  if (has("failed")) return "failed";
  if (has("done")) return "done";
  return has("pending") ? "pending" : "skipped";
}

/** Stages that share a row, with the rows of each below it. */
function joined(stages: DisplayStage[], live: boolean): DisplayStage {
  const [first] = stages;
  if (stages.length === 1) return first;
  const status = joinedStatus(stages, live);
  const started = stages.filter((stage) => stage.startedAt !== undefined);
  return {
    ...first,
    status,
    cancelled: status === "failed" && allCancelled(stages),
    subitems: stages.flatMap((stage) => stage.subitems),
    startedAt: started[0]?.startedAt,
    endedAt: status === "active" ? undefined : started.at(-1)?.endedAt,
  };
}

/** The stages as rows. Steps that only prepare or tidy what the next one uses
 *  take no time, so they show only when they fail. Neighbors that share a
 *  prefix share a row, with a failed step between them. */
function rowsOf(
  stages: DisplayStage[],
  plan: ExecutionPlanStage[],
  live: boolean,
): DisplayStage[] {
  const rows: { prefix?: string; stages: DisplayStage[] }[] = [];
  let failed: DisplayStage[] = [];
  const addFailed = () => {
    rows.push(...failed.map((stage) => ({ stages: [stage] })));
    failed = [];
  };
  stages.forEach((stage, index) => {
    if (plan[index].bookkeeping) {
      if (stage.status === "failed") failed.push(stage);
      return;
    }
    const prefix = sharedPrefix(stage.kind, plan[index].stepIds);
    const last = rows.at(-1);
    if (prefix && last?.prefix === prefix) {
      last.stages.push(...failed, stage);
      failed = [];
    } else {
      addFailed();
      rows.push({ prefix, stages: [stage] });
    }
  });
  addFailed();
  return rows.map((row) => joined(row.stages, live));
}

export interface ProgressInput {
  state: PipelineState;
  plan?: ExecutionPlanStage[];
  stageHistory?: RuntimeStage[];
  reviewRouting?: ReviewRoutingSummary | null;
}

export interface ProgressStages {
  stages: DisplayStage[];
  /** The researcher stopped the run (a failure that mentions cancelling is still a failure). */
  isCancelled: boolean;
  /** Screen-reader text for stage transitions; never the ticking clocks. */
  announcement: string;
}

export function buildProgressStages({
  state,
  plan,
  stageHistory = [],
  reviewRouting,
}: ProgressInput): ProgressStages {
  const isError = state.kind === "error";
  // Only a stop the researcher asked for reads "cancelled"; a failure whose
  // text mentions the word is still a failure.
  const isCancelled =
    isError &&
    (state.cancelled === true || isCancellationMessage(state.message));
  const failedAtKey = isError ? (state.failedAt ?? "done") : state.kind;

  const mergeStageOrder = stageIndex("merging", BASE_STAGES);
  const currentBaseIdx = stageIndex(
    isError ? failedAtKey : state.kind,
    BASE_STAGES,
  );
  const legacyPlan: ExecutionPlanStage[] = BASE_STAGES.filter(
    (stage) =>
      stage.key !== "merging" ||
      state.kind === "merging" ||
      currentBaseIdx > mergeStageOrder,
  ).map((stage) => ({
    id: stage.key,
    kind: stage.key as ExecutionPlanStage["kind"],
    label: stage.label,
    stepIds: [],
  }));
  const effectivePlan = plan?.length
    ? plan
    : stageHistory.length
      ? historyPlan(stageHistory)
      : legacyPlan;
  const adaptiveWaveIndex = effectivePlan.findIndex(
    (stage) => stage.kind === "dispatching",
  );

  // Runtime stage IDs are emitted by the backend from the same scheduler that
  // produced the plan. Match on those IDs first so a guarded/skipped stage
  // cannot shift a later same-kind wave onto the wrong row.
  const runtimeByPlanIndex = new Map<number, RuntimeStage>();
  let legacySearchFrom = 0;
  for (const runtime of stageHistory) {
    let index = effectivePlan.findIndex(
      (candidate) => candidate.id === runtime.id,
    );
    if (index === -1) {
      index = effectivePlan.findIndex(
        (candidate, candidateIndex) =>
          candidateIndex >= legacySearchFrom && candidate.kind === runtime.kind,
      );
    }
    if (index === -1) continue;
    runtimeByPlanIndex.set(index, runtime);
    legacySearchFrom = index + 1;
  }
  const furthestRuntimeIndex = runtimeByPlanIndex.size
    ? Math.max(...runtimeByPlanIndex.keys())
    : -1;

  let fallbackIndex = -1;
  if (
    stageHistory.length === 0 &&
    state.kind !== "idle" &&
    state.kind !== "done"
  ) {
    fallbackIndex = effectivePlan.findIndex(
      (stage) => stage.kind === failedAtKey,
    );
  }

  const plannedStages: DisplayStage[] = effectivePlan.map((stage, index) => {
    const runtime = runtimeByPlanIndex.get(index);
    // The runtime dispatch stage is authoritative about which materialized
    // steps are multi-provider. Its merge metadata is available before the
    // merge stage itself begins, including for adaptive steps unknown at
    // preflight time.
    const dispatchForMerge =
      stage.kind === "merging" && index > 0
        ? runtimeByPlanIndex.get(index - 1)
        : undefined;
    let status: DisplayStatus = "pending";
    if (runtime?.status === "skipped") {
      status = "skipped";
    } else if (state.kind === "done") {
      status = "done";
    } else if (runtime) {
      status =
        runtime.status === "active"
          ? "active"
          : runtime.status === "failed"
            ? "failed"
            : "done";
    } else if (index < furthestRuntimeIndex) {
      // No event means a planned stage did not run here: a guarded step, or
      // preparation and reviewers a re-run reused from the earlier run. A
      // later event proves the review advanced beyond it.
      status = "done";
    } else if (index === fallbackIndex) {
      status = isError ? "failed" : "active";
    } else if (fallbackIndex >= 0 && index < fallbackIndex) {
      status = "done";
    }
    const currentPasses =
      runtime?.passes ??
      (index === fallbackIndex && "passes" in state ? state.passes : {});
    const stepIds = runtime?.stepIds?.length
      ? runtime.stepIds
      : dispatchForMerge?.mergeStepIds?.length
        ? dispatchForMerge.mergeStepIds
        : stage.stepIds;
    const stepLabelValues = runtime?.stepLabels?.length
      ? runtime.stepLabels
      : dispatchForMerge?.mergeStepLabels?.length
        ? dispatchForMerge.mergeStepLabels
        : (stage.stepLabels ?? []);
    const stepLabels = new Map(
      stepIds.map((stepId, stepIndex) => [
        stepId,
        reviewStepLabel(stepId, stepLabelValues[stepIndex] || titleize(stepId)),
      ]),
    );
    // The stage the stop arrived in: what was running or still waiting in
    // it was stopped, not failed. A reviewer that had already failed stays
    // failed.
    const stoppedHere = isCancelled && status === "failed";
    const plannedStatus = (): DisplayPassStatus =>
      stoppedHere ? "stopped" : statusForPlannedSubitem(status);
    const coveredStepIds = new Set<string>();
    const items = runtime?.items ?? {};
    // One step repeated over parts of the work, not several reviewers.
    const repeated =
      stepIds.length === 1 &&
      Object.keys(items).some((key) => key in currentPasses);
    const subitems: DisplaySubitem[] = Object.entries(currentPasses).map(
      ([name, passStatus]) => {
        coveredStepIds.add(passStepId(name));
        return {
          key: name,
          label: formatPassName(name, stepLabels, items, repeated),
          status:
            stoppedHere &&
            (passStatus === "running" || passStatus === "pending")
              ? "stopped"
              : passStatus,
          passKey: name,
        };
      },
    );
    for (const stepId of stepIds) {
      if (coveredStepIds.has(stepId)) continue;
      const label = stepLabels.get(stepId) || titleize(stepId);
      subitems.push({
        key: `planned/${stepId}`,
        label: stage.kind === "merging" ? combinedLabel(label) : label,
        status: plannedStatus(),
      });
    }
    if (index === adaptiveWaveIndex && reviewRouting) {
      const plannedStepIds = new Set(stage.stepIds);
      const routedSpecialists = routedAdaptiveSpecialists(reviewRouting);
      const routedIds = new Set(routedSpecialists.map(({ id }) => id));
      const runtimeHasAdaptiveSpecialists =
        runtime?.stepIds.some(
          (stepId) => routedIds.has(stepId) || !plannedStepIds.has(stepId),
        ) ?? false;
      if (!runtimeHasAdaptiveSpecialists) {
        for (const specialist of routedSpecialists) {
          subitems.push({
            key: `adaptive/${specialist.id}`,
            label: specialist.label,
            status: plannedStatus(),
          });
        }
      }
    }
    // An optional step this document didn't need has nothing to show.
    const skipped = new Set(
      subitems
        .filter((item) => item.status === "skipped")
        .map((item) => passStepId(item.key)),
    );
    // Passes arrive in the order they start; rows keep the workflow's order.
    const position = (item: DisplaySubitem) => {
      const at = stepIds.indexOf(
        passStepId(item.key.replace(/^(?:planned|adaptive)\//, "")),
      );
      return at < 0 ? stepIds.length : at;
    };
    const shown = subitems
      .filter((item) => item.status !== "skipped")
      .sort((a, b) => position(a) - position(b));
    // A stage with nothing to work on keeps its own name.
    const idle = stepIds.length > 0 && stepIds.every((id) => skipped.has(id));
    const shownIds = idle
      ? stepIds
      : stepIds.filter((stepId) => !skipped.has(stepId));
    const routed = !repeated && shown.length > shownIds.length;
    const label = stageLabel(stage.kind, {
      stepIds: shownIds,
      stepLabels: routed
        ? undefined
        : shownIds.map((stepId) => stepLabels.get(stepId) ?? ""),
      executorLabel: stage.label,
    });
    return {
      id: stage.id,
      runtimeId: runtime?.id,
      kind: stage.kind,
      label,
      // A failed reviewer lets the run go on, but its stage did not succeed.
      status:
        status === "done" &&
        Object.values(currentPasses).some((pass) => pass === "error")
          ? "failed"
          : status === "done" && idle
            ? "skipped"
            : status,
      // Only the stage running when the stop arrived was cancelled. An earlier
      // reviewer's failure stays a failure.
      cancelled: stoppedHere,
      subitems: shown,
      startedAt: runtime?.startedAt,
      endedAt: runtime?.endedAt,
    };
  });

  const stages = rowsOf(
    plannedStages,
    effectivePlan,
    !isError && state.kind !== "done",
  );
  // Routing can arrive before preparation finishes. Reveal the whole roster
  // together, including any per-reviewer merges. Keep started work inspectable
  // even if a reconnected run only has partial history.
  const preparation = stages.filter(isPreparation);
  if (
    preparation.length > 0 &&
    combinedProcessingStatus(preparation) !== "done" &&
    stages.every((stage) => isPreparation(stage) || stage.status === "pending")
  ) {
    for (const stage of stages) {
      if (stage.kind === "dispatching" || stage.kind === "merging")
        stage.subitems = [];
    }
  }

  const failedStages = stages.filter((stage) => stage.status === "failed");
  const activeStage = stages.find((stage) => stage.status === "active");
  const announcement = [
    ...failedStages.map(
      (stage) => `${stage.label} ${stage.cancelled ? "stopped" : "failed"}.`,
    ),
    state.kind === "done" && "Review complete.",
    state.kind !== "done" &&
      !isError &&
      activeStage &&
      `${activeStage.label} in progress.`,
  ]
    .filter(Boolean)
    .join(" ");

  return { stages, isCancelled, announcement };
}

/**
 * The rows as the workflow overview numbers them. Extraction and planning are
 * separate stages of the run but one phase of the workflow, so they share the
 * first row and keep their own states below it.
 */
export function numberedStages(stages: DisplayStage[]): NumberedStage[] {
  const preparation = stages.filter(isPreparation);
  const rows = stages.filter((stage) => !isPreparation(stage));
  if (preparation.length > 0) {
    rows.splice(stages.findIndex(isPreparation), 0, {
      id: "processing-inputs",
      kind: "processing",
      label: preparationStageTitle(preparation),
      status: combinedProcessingStatus(preparation),
      cancelled: allCancelled(preparation),
      subitems: preparation.map((stage) => ({
        key: stage.id,
        label: stage.label,
        status: statusForProcessingSubitem(stage),
        stageId: stage.runtimeId ?? stage.id,
      })),
    });
  }
  let number = 0;
  return rows.map((stage) => ({
    ...stage,
    number:
      stage.kind === "processing" ||
      stage.kind === "dispatching" ||
      stage.kind === "synthesizing"
        ? ++number
        : null,
  }));
}
