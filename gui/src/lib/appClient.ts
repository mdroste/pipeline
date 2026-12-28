import { invoke } from "@tauri-apps/api/core";
import type {
  ExecutionPlanEnvelope,
  RunProfileSnapshot,
} from "./appRunPreparation";
import type {
  LeftReview,
  PipelineResult,
  QueuedRun,
  RunQueueSnapshot,
} from "./reviewTypes";
import type {
  RosterEntry,
  RunModelOverrides,
  RunParallelOverrides,
} from "./reviewModelTypes";

export interface RerunSecret {
  key: string;
  label: string;
}

export interface RerunRequirements {
  fingerprint: string;
  secrets: RerunSecret[];
  notice: string | null;
  /** Which finished steps will run again, and why. */
  repeats?: string | null;
  agent_notice?: string | null;
}

export interface ExecutionPlanRequest {
  attachments?: string[];
  authorNote?: string | null;
  matchWriting?: boolean;
  variables: Record<string, string> | null;
  extraInputs: Record<string, string> | null;
  expectedProfileConfigSnapshotId: string | null;
  diff: boolean;
  paperPath: string | null;
  inputInterpretation?: string | null;
  runParallelOverrides?: RunParallelOverrides;
}

export interface StartBatchRequest {
  attachments?: string[];
  reviewHandoffId?: string;
  expectedProfileSnapshotId?: string;
  authorNote?: string | null;
  matchWriting?: boolean;
  paths: string[];
  variables: Record<string, string> | null;
  extraInputs: Record<string, string> | null;
  expectedProfileConfigSnapshotId: string;
  runParallelOverrides?: RunParallelOverrides;
}

export interface EnqueueRunRequest {
  attachments?: string[];
  reviewHandoffId?: string;
  authorNote?: string | null;
  matchWriting?: boolean;
  paperPath: string;
  inputInterpretation: string | null;
  diff: boolean;
  variables: Record<string, string> | null;
  extraInputs: Record<string, string> | null;
  expectedProfileSnapshotId: string;
  runParallelOverrides?: RunParallelOverrides;
}

/** Typed boundary for application-shell commands owned by the pipeline runtime. */
export const appClient = {
  markSmokeReady: () => invoke<boolean>("mark_smoke_ready"),
  trafficLightCenter: () => invoke<number | null>("traffic_light_center"),
  setSidebarMenuCollapsed: (collapsed: boolean) =>
    invoke<void>("set_sidebar_menu_collapsed", { collapsed }),
  closeHides: () => invoke<boolean>("app_close_hides"),
  completeClose: (args: { action: "hide" | "quit" }) =>
    invoke<void>("complete_app_close", args),
  setCloseGuard: (args: { id: string; active: boolean }) =>
    invoke<void>("set_app_close_guard", args),
  acknowledgeQuit: () => invoke<void>("acknowledge_quit_request"),
  modelRoster: (args: { runParallelOverrides: RunModelOverrides | null }) =>
    invoke<RosterEntry[]>("get_model_roster", args),
  reviewPdfOptions: (args: {
    runParallelOverrides: RunModelOverrides | null;
  }) => invoke<{ method: string }>("review_pdf_options", args),
  cancelPass: (args: { passKey: string | undefined; runKey: string | null }) =>
    invoke<void>("cancel_pass", args),
  runSetup: () => invoke<RunProfileSnapshot>("get_run_setup"),
  executionPlan: <T extends ExecutionPlanRequest & { readinessOnly?: true }>(
    request: T,
  ) =>
    invoke<
      T extends { readinessOnly: true }
        ? Pick<ExecutionPlanEnvelope, "readiness">
        : ExecutionPlanEnvelope
    >("get_execution_plan", { ...request } as Record<string, unknown>),
  inputFiles: (dir: string, attachments?: string[]) =>
    invoke<string[]>("list_input_files", {
      dir,
      ...(attachments?.length ? { attachments } : {}),
    }),
  runQueue: () => invoke<RunQueueSnapshot>("list_run_queue"),
  enqueueRun: (request: EnqueueRunRequest) =>
    invoke<QueuedRun>("enqueue_run", { ...request }),
  enqueueBatch: (request: StartBatchRequest) =>
    invoke<QueuedRun[]>("enqueue_batch", { ...request }),
  enqueueRerun: (
    runId: string,
    onlyFailed: boolean,
    fromStep?: string,
    variables?: Record<string, string>,
    expectedFingerprint?: string,
  ) =>
    invoke<QueuedRun>("enqueue_rerun", {
      runId,
      fromStep: fromStep ?? null,
      onlyFailed,
      variables: variables ?? null,
      expectedFingerprint: expectedFingerprint ?? null,
    }),
  rerunRequirements: (runId: string, onlyFailed: boolean) =>
    invoke<RerunRequirements>("rerun_requirements", { runId, onlyFailed }),
  queuedRunResult: (key: string) =>
    invoke<PipelineResult | null>("get_queued_run_result", { key }),
  setPaddlePaused: (runKey: string, paused: boolean) =>
    invoke<void>("set_paddle_paused", { runKey, paused }),
  cancelRun: (runKey: string) => invoke<void>("cancel_pipeline", { runKey }),
  cancelBatch: (batchId: string) =>
    invoke<void>("cancel_review_batch", { batchId }),
  dismissRuns: (key?: string) =>
    invoke<void>("dismiss_queued_runs", { key: key ?? null }),
  leftReviews: () => invoke<LeftReview[]>("list_left_reviews"),
  dismissLeftReviews: (keys: string[]) =>
    invoke<void>("dismiss_left_reviews", { keys }),
};
