import { invoke } from "@tauri-apps/api/core";
import type {
  ExecutionProfile,
  ResearchExecution,
  ResearchResultV1,
} from "./executionTypes";
import type { ToolchainReport } from "./toolchains";

/** A run without its output, for the Dashboard's Code runs section. */
export interface RecentExecution {
  id: string;
  workspaceId: string;
  /** The project's further folder it ran in; null for the main one. */
  folderId?: string | null;
  folderName?: string | null;
  adapter: string;
  command: string[];
  outcome: string;
  startedAt: string | null;
  endedAt: string | null;
  exitStatus: number | null;
  createdAt: string;
}

export const executionClient = {
  recentExecutions: (workspaceIds: string[], limit: number) =>
    invoke<RecentExecution[]>("workbench_recent_executions", {
      workspaceIds,
      limit,
    }),
  listStructuredResults: (workspaceId: string) =>
    invoke<ResearchResultV1[]>("workbench_list_structured_results", {
      workspaceId,
    }),
  saveExecutionProfile(request: {
    profileId: string | null;
    workspaceId: string;
    name: string;
    adapter: ExecutionProfile["adapter"];
    argv: string[];
    cwd: string;
    environment: Record<string, string>;
    inputs: string[];
    timeoutSeconds: number;
    outputs: string[];
    expectedRevision: number | null;
    operationId: string;
  }) {
    return invoke<ExecutionProfile>("workbench_save_execution_profile", {
      request,
    });
  },
  deleteExecutionProfile(request: {
    workspaceId: string;
    profileId: string;
    operationId: string;
  }) {
    return invoke<void>("workbench_delete_execution_profile", { request });
  },
  listExecutionProfiles(workspaceId: string) {
    return invoke<ExecutionProfile[]>("workbench_list_execution_profiles", {
      workspaceId,
    });
  },
  /** Read-only: standard install folders, PATH and the project folder. */
  detectToolchains(workspaceId: string | null) {
    return invoke<ToolchainReport>("workbench_detect_toolchains", {
      workspaceId,
    });
  },
  runExecution(request: {
    planId?: string;
    profileId: string;
    sessionId: string | null;
    testOnly: boolean;
    operationId: string;
  }) {
    return invoke<ResearchExecution>("workbench_run_execution", { request });
  },
  listExecutions(workspaceId: string) {
    return invoke<ResearchExecution[]>("workbench_list_executions", {
      workspaceId,
    });
  },
  /** One of the project's runs as the list shows it, or null if it has none. */
  executionSummary(workspaceId: string, executionId: string) {
    return invoke<ResearchExecution | null>("workbench_execution_summary", {
      workspaceId,
      executionId,
    });
  },
  executionOutput(workspaceId: string, executionId: string) {
    return invoke<Pick<ResearchExecution, "stdout" | "stderr">>(
      "workbench_execution_output",
      { workspaceId, executionId },
    );
  },
  cancelExecution(executionId: string) {
    return invoke<void>("workbench_cancel_execution", {
      request: { executionId },
    });
  },
};
