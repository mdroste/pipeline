import { invoke } from "@tauri-apps/api/core";
import { allowAutomations, allowBefore } from "./chatgptNotes";
import {
  withPlainDetails,
  withPlainReason,
  withPlainReasons,
} from "./workbenchError";
import type { UsageEstimate } from "./usageEstimate";
import type { FileListing } from "./fileWorkspaceClient";
import type {
  TaskSummary,
  TaskRun,
  TaskEvent,
  Chain,
  Json,
  Trigger,
  Schedule,
  ScheduleEdit,
  AfterFailure,
  SessionChoice,
  TaskProposal,
} from "./taskTypes";

export interface DeliveredFile {
  exchangeId: string;
  ordinal: number;
  filename: string;
  createdAt: string;
}

export interface AutomationUsage {
  pricedCalls: number;
  unpricedCalls: number;
  subscriptionUnits: number;
  localCalls: number;
  chargedMicroUsd: number;
  heldMicroUsd: number;
  inputTokens: number;
  outputTokens: number;
}

export const taskClient = {
  reviewEstimate: (profileId: string, taskId: string | null = null) =>
    invoke<UsageEstimate>("automation_review_estimate", { profileId, taskId }),
  usage: (id: string) => invoke<AutomationUsage>("automation_usage", { id }),
  deliveredFiles: (sessionId: string, offset: number) =>
    invoke<{ files: DeliveredFile[]; warning: string | null }>(
      "task_delivered_files",
      { sessionId, offset },
    ),
  saveDeliveredFile: (sessionId: string, file: DeliveredFile) =>
    invoke<string | null>("task_save_delivered_file", {
      sessionId,
      exchangeId: file.exchangeId,
      ordinal: file.ordinal,
    }),
  issues: () =>
    invoke<{ kind: string; id: string; diagnostic: string }[]>(
      "task_storage_issues",
    ),
  list: (
    view = "active",
    sessionId: string | null = null,
    offset = 0,
    lookahead = false,
  ) =>
    invoke<TaskSummary[]>("task_list", {
      view,
      sessionId,
      offset,
      ...(lookahead ? { lookahead } : {}),
    }).then(withPlainReasons),
  projectActivity: (sessionIds: string[], offset = 0) =>
    invoke<TaskSummary[]>("task_list", {
      view: "projectActivity",
      sessionIds,
      offset,
    }).then(withPlainReasons),
  get: (id: string) =>
    invoke<TaskRun>("task_get", { id }).then(withPlainReason),
  events: (id: string, after = 0) =>
    invoke<TaskEvent[]>("task_events", { id, after }).then(withPlainDetails),
  prepare: (
    chain: Chain,
    sessionId: string | null,
    inputs: Record<string, Json>,
    trigger: Trigger,
    operationId: string,
    /** Only a trigger that repeats keeps it. */
    afterFailure: AfterFailure = "wait",
  ) =>
    allowAutomations().then(() =>
      invoke<TaskRun>("task_prepare", {
        request: {
          chain,
          sessionId,
          inputs,
          trigger,
          operationId,
          ...(afterFailure === "wait" ? {} : { afterFailure }),
        },
      }),
    ),
  control: (
    run: TaskRun,
    action: string,
    correctedPapers?: Record<string, string>,
  ) =>
    allowBefore(action).then(() =>
      invoke<TaskRun>("task_control", {
        id: run.id,
        revision: run.revision,
        action,
        ...(correctedPapers === undefined ? {} : { correctedPapers }),
      }),
    ),
  input: (id: string, address: string, value: Json, operationId: string) =>
    invoke<TaskRun>("task_input", { id, address, value, operationId }),
  schedules: () => invoke<Schedule[]>("task_schedules"),
  /** What one step left in a schedule's newest finished run. */
  result: (scheduleId: string, stepId: string) =>
    invoke<{ output: Json; updatedAt: number } | null>("automation_result", {
      scheduleId,
      stepId,
    }),
  updateSchedule: (
    schedule: Schedule,
    enabled: boolean,
    trigger: Trigger | null = null,
    refresh = false,
    edit?: ScheduleEdit,
  ) =>
    invoke<Schedule>("task_update_schedule", {
      id: schedule.id,
      revision: schedule.revision,
      enabled,
      trigger,
      refresh,
      ...(edit ? { edit } : {}),
    }),
  /** Starts a run now; the schedule's own times stay. */
  runSchedule: (schedule: Pick<Schedule, "id" | "revision">) =>
    allowAutomations().then(() =>
      invoke<TaskRun>("task_run_schedule", {
        id: schedule.id,
        revision: schedule.revision,
      }),
    ),
  /** A schedule's runs, newest first, 20 at a time. */
  scheduleRuns: (id: string, offset = 0) =>
    invoke<TaskSummary[]>("task_schedule_runs", { id, offset }).then(
      withPlainReasons,
    ),
  deleteSchedule: (schedule: Schedule) =>
    invoke<void>("task_delete_schedule", {
      id: schedule.id,
      revision: schedule.revision,
    }),
  markSeen: (id: string) => invoke<void>("task_mark_seen", { id }),
  noticesReady: () => invoke<void>("task_notices_ready"),
  times: (trigger: Trigger) =>
    invoke<number[]>("task_preview_times", {
      trigger,
      after: Math.floor(Date.now() / 1000) - 1,
    }),
  sessions: () => invoke<SessionChoice[]>("task_sessions"),
  inputFiles: (sessionId: string, directory: string) =>
    invoke<FileListing>("task_input_files", { sessionId, directory }),
  validateInputFile: (sessionId: string, path: string) =>
    invoke<{
      root: string;
      path: string;
      name: string;
      textTooLong?: boolean;
    }>("task_validate_input_file", { sessionId, path }),
  proposals: (sessionId: string) =>
    invoke<TaskProposal[]>("task_proposals", { sessionId }),
  prepareProposal: (sessionId: string, proposalId: string) =>
    allowAutomations().then(() =>
      invoke<{ id: string }>("task_prepare_proposal", {
        sessionId,
        proposalId,
      }),
    ),
  chains: () => invoke<{ id: string; chain: Chain }[]>("task_saved_chains"),
  saveChain: (chain: Chain) => invoke<string>("task_save_chain", { chain }),
  validate: (json: string) => invoke<Chain>("task_validate_chain", { json }),
  background: (enabled: boolean | null = null) =>
    invoke<boolean>("task_background", { enabled }),
  artifact: (id: string, address: string, operation: string | null = null) =>
    invoke<string | null>("task_export_artifact", { id, address, operation }),
  stepOutput: (id: string, address: string, operation: string) =>
    invoke<Json>("task_step_output", { id, address, operation }),
  exportChain: (chain: Chain) =>
    invoke<string | null>("task_export_chain", { chain }),
};
