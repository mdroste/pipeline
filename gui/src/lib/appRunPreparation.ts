import type { DepsReport } from "./settingsTypes";
import type { RosterEntry, RunParallelOverrides } from "./reviewModelTypes";
import type {
  InputSlot,
  PipelineConfig,
  PrimaryInputSelection,
  VarSpec,
} from "./workflowTypes";
import type { BatchJob } from "./reviewTypes";
import type { ExecutionPlanStage } from "./pipelineHelpers";
import type { UsageEstimate } from "./usageEstimate";
import type { HostCheck } from "./analyzers";

export interface RunProfileSnapshot {
  profileId: string;
  profileConfigSnapshotId: string;
  inputMode: string;
  variables: VarSpec[];
  inputSlots: InputSlot[];
  /** The workflow suggests replacement prose. */
  editsProse?: boolean;
  /** The workflow's editors use style examples and About you has some. */
  matchWritingAvailable?: boolean;
}

export interface PendingRun extends RunProfileSnapshot {
  authorNote?: string | null;
  /** Send the author's style examples from About you to the editors. */
  matchWriting?: boolean;
  paperPath: string;
  inputSelection: PrimaryInputSelection | null;
}

export interface ExecutionPlanEnvelope {
  profileId: string;
  profileConfigSnapshotId: string;
  profileSnapshotId: string;
  configuredInputMode?: string;
  inputMode: string;
  inputInterpretation: string;
  variables: VarSpec[];
  inputSlots: InputSlot[];
  readiness: DepsReport;
  stages: ExecutionPlanStage[];
  /** Every provider the run may call, from the readiness check's own set. */
  providers?: string[];
  orientationAgent?: string;
  parallelAgents?: string[];
  sequentialAgent?: string;
  mergeAgent?: string | null;
  /** The usage-limit backup, when it couldn't run right now. */
  backupUnavailable?: string | null;
  usageEstimate?: UsageEstimate;
  modelRoster?: RosterEntry[];
  hostChecks?: HostCheck[];
  /** Files in the selected folders that won’t fit in the Review’s copy. */
  inputNotices?: string[];
  matchWritingAvailable?: boolean;
}

export interface PreparedLaunch {
  snapshot: PendingRun;
  variables?: Record<string, string>;
  extraInputs?: Record<string, string>;
  plan: ExecutionPlanEnvelope;
  config: PipelineConfig;
  parallelOverrides: RunParallelOverrides | null;
  batchDocuments?: import("./batchReview").BatchDocument[];
}

export function configForRunPreview(
  config: PipelineConfig,
  agents: string[],
  overrides: RunParallelOverrides | null,
  mergeAgent?: string | null,
  sequentialAgent?: string,
  roster?: RosterEntry[],
): PipelineConfig {
  // Added models are assigned by stage and step, which the plan's own list
  // of calls already resolves.
  if (overrides?.added_models?.length && roster) {
    const merge = roster.find((entry) => entry.stage === "merge");
    return {
      ...config,
      merge: merge
        ? { ...config.merge, agents: [merge.provider] }
        : config.merge,
      steps: config.steps.map((step) => {
        const calls = roster.filter((entry) =>
          entry.step_ids.includes(step.id),
        );
        return calls.length
          ? {
              ...step,
              agents: calls.map((entry) => entry.provider),
              model: "",
              model_overrides: Object.fromEntries(
                calls.map((entry) => [entry.provider, entry.model]),
              ),
              effort: "",
              effort_overrides: Object.fromEntries(
                calls
                  .filter((entry) => entry.effort)
                  .map((entry) => [entry.provider, entry.effort]),
              ),
            }
          : step;
      }),
    };
  }
  return {
    ...config,
    merge: mergeAgent
      ? { ...config.merge, agents: [mergeAgent] }
      : config.merge,
    steps: config.steps.map((step) => {
      const clearPins = !!overrides?.override_workflow_pins;
      const replaceParallel =
        !!overrides?.agents.length &&
        (!overrides.review || clearPins || step.agents.length === 0);
      if (
        step.phase === "parallel" &&
        (step.agents.length === 0 || clearPins || replaceParallel)
      ) {
        return {
          ...step,
          agents,
          model: clearPins || replaceParallel ? "" : step.model,
          model_overrides: replaceParallel
            ? overrides!.model_overrides
            : clearPins
              ? {}
              : step.model_overrides,
          effort: clearPins || replaceParallel ? "" : step.effort,
          effort_overrides: replaceParallel
            ? overrides!.effort_overrides
            : clearPins
              ? {}
              : step.effort_overrides,
        };
      }
      if (
        step.phase === "sequential" &&
        (step.agents.length === 0 || clearPins) &&
        sequentialAgent
      ) {
        return {
          ...step,
          agents: [sequentialAgent],
          ...(clearPins
            ? {
                model: "",
                model_overrides: {},
                effort: "",
                effort_overrides: {},
              }
            : {}),
        };
      }
      return step;
    }),
  };
}

export function plannedInterpretation(
  selection: PrimaryInputSelection | null,
): string | null {
  if (!selection) return null;
  if (selection.interpretation !== "batch") {
    return selection.interpretation;
  }
  return selection.selectionKind === "folder" ? "source_tree" : "document";
}

export function hasActiveBatch(jobs: BatchJob[]): boolean {
  return jobs.some(
    (job) => job.status === "pending" || job.status === "running",
  );
}
