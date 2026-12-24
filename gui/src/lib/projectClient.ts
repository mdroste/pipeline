import { invoke } from "@tauri-apps/api/core";
import type { WorkbenchSession } from "./workbench/sessionTypes";
import type {
  EarlierRecords,
  EarlierRecordsExport,
  TaskCursor,
  TaskPage,
  ProjectCapabilities,
  SnapshotPreview,
  ProjectHome,
  OverviewLayout,
  ProjectAction,
  ProjectRecord,
  DocumentView,
  AnchorMapping,
  HostExecutionPreview,
} from "./projectTypes";
export type * from "./projectTypes";
export { changedPaths, textSelection } from "./projectSelection";

export const projectClient = {
  agentLocks: (workspaceId: string) =>
    invoke<string[]>("workbench_agent_locks", { workspaceId }),
  setOutputLocks: (
    workspaceId: string,
    root: string,
    paths: string[],
    locked: boolean,
  ) =>
    invoke<string[]>("workbench_set_agent_lock", {
      workspaceId,
      output: { root, paths },
      locked,
    }),
  setSelectedLocks: (
    workspaceId: string,
    root: string,
    paths: string[],
    locked: boolean,
  ) =>
    invoke<string[]>("workbench_set_agent_lock", {
      workspaceId,
      selection: { root, paths },
      locked,
    }),
  setAgentLock: (workspaceId: string, path: string, locked: boolean) =>
    invoke<string[]>("workbench_set_agent_lock", { workspaceId, path, locked }),
  earlierRecords: (workspaceId: string) =>
    invoke<EarlierRecords>("workbench_earlier_records", { workspaceId }),
  exportEarlierRecords: (workspaceId: string, destination: string) =>
    invoke<EarlierRecordsExport>("workbench_export_earlier_records", {
      workspaceId,
      destination,
    }),
  taskPage: (
    workspaceId: string,
    before: TaskCursor | null,
    query = "",
    status = "all",
  ) =>
    invoke<TaskPage>("workbench_project_tasks", {
      workspaceId,
      before,
      query,
      status,
    }),
  capabilities: () =>
    invoke<ProjectCapabilities>("workbench_project_capabilities"),
  workingFile: (workspaceId: string, path: string) =>
    invoke<SnapshotPreview>("workbench_working_file_preview", {
      workspaceId,
      path,
    }),
  chatBrief: (workspaceId: string) =>
    invoke<string | null>("workbench_chat_brief", { workspaceId }),
  home: (workspaceId: string) =>
    invoke<ProjectHome>("workbench_project_home", { workspaceId }),
  setOverviewLayout: (workspaceId: string, layout: OverviewLayout) =>
    invoke<void>("workbench_set_overview_layout", { workspaceId, layout }),
  mutate: async <T = unknown>(
    workspaceId: string,
    action: ProjectAction,
  ): Promise<ProjectRecord<T>> => {
    const result = await invoke<ProjectRecord<T> | { outcome: string }>(
      "workbench_project_mutate",
      {
        request: {
          workspaceId,
          operationId: `project-${crypto.randomUUID()}`,
          ...action,
        },
      },
    );
    if ("outcome" in result)
      throw new Error(
        "Pipeline could not confirm whether this finished. Refresh the project and check its task history and recovery records before trying again.",
      );
    return result;
  },
  /** A background check for changes; resolves to the inventory's revision. */
  checkForChanges: (workspaceId: string) =>
    invoke<number>("workbench_project_check_for_changes", {
      workspaceId,
      operationId: `project-${crypto.randomUUID()}`,
    }),
  read: (
    workspaceId: string,
    revisionId: string,
    start = 0,
    page: number | null = null,
  ) =>
    invoke<DocumentView>("workbench_document_read", {
      workspaceId,
      revisionId,
      start,
      page,
    }),
  map: (workspaceId: string, anchorId: string, revisionId: string) =>
    invoke<AnchorMapping>("workbench_anchor_mapping", {
      workspaceId,
      anchorId,
      revisionId,
    }),
  preview: (workspaceId: string, hash: string) =>
    invoke<SnapshotPreview>("workbench_snapshot_preview", {
      workspaceId,
      hash,
    }),
  taskSession: (workspaceId: string, checkpointId: string) =>
    invoke<WorkbenchSession>("workbench_task_session", {
      workspaceId,
      checkpointId,
    }),
  /** `writtenFirst` names inputs that an earlier run in a plan writes, which
   * may not exist yet. */
  previewExecution: (profileId: string, writtenFirst?: string[]) =>
    invoke<HostExecutionPreview>("workbench_preview_host_execution", {
      profileId,
      ...(writtenFirst && { writtenFirst }),
    }),
  /** Authorizes a step of a plan as `reviewed`, whose inputs may have changed
   * since only where the plan's own runs wrote them. */
  authorizePlannedExecution: (
    reviewed: HostExecutionPreview,
    writtenFirst: { path: string; writtenBy: string[] }[],
  ) =>
    invoke<HostExecutionPreview>("workbench_authorize_planned_execution", {
      request: {
        profileId: reviewed.profileId,
        fingerprint: reviewed.fingerprint,
        inputs: reviewed.inputs,
        writtenFirst,
      },
    }),
  authorizeExecution: (profileId: string, fingerprint: string) =>
    invoke<HostExecutionPreview>("workbench_authorize_host_execution", {
      profileId,
      fingerprint,
    }),
};
