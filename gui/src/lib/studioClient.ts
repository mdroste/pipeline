import { invoke } from "@tauri-apps/api/core";
import type { ProjectRecord } from "./projectTypes";
import type { EditChoice } from "./reviewTypes";
import type { ResearchExecution } from "./workbench/executionTypes";
import type { ReviewHandoff } from "./workbench/releaseTypes";
import type {
  StudioAction,
  StudioKind,
  StudioResult,
  StudioRecords,
  EditorFile,
  SyncResult,
  JobStatus,
  FindingPreview,
  FindingPackage,
  ParagraphSource,
  ReportPreview,
  ResponseExport,
  ReviewEditPlan,
} from "./studioTypes";
export type * from "./studioTypes";

export const studioClient = {
  /** Opens a save dialog in the app and writes there; resolves to the saved
   * path, or null when the dialog is cancelled. */
  exportFile: (args: { suggestedName: string; content: string }) =>
    invoke<string | null>("workbench_studio_export_file", args),
  mutate: async <A extends StudioAction>(
    workspaceId: string,
    action: A,
  ): Promise<StudioResult<A>> => {
    const response = await invoke<StudioResult<A> | { outcome: string }>(
      "workbench_studio_mutate",
      {
        request: {
          workspaceId,
          operationId: `studio-${crypto.randomUUID()}`,
          ...action,
        },
      },
    );
    if (
      response &&
      typeof response === "object" &&
      "outcome" in response &&
      response.outcome === "unknown"
    )
      throw new Error(
        "Pipeline could not confirm whether this finished. Refresh and check the saved records before trying again.",
      );
    return response as StudioResult<A>;
  },
  records: <K extends StudioKind>(workspaceId: string, kind: K) =>
    invoke<ProjectRecord<StudioRecords[K]>[]>("workbench_studio_records", {
      workspaceId,
      kind,
    }),
  history: (workspaceId: string, objectId: string) =>
    invoke<unknown[]>("workbench_studio_history", { workspaceId, objectId }),
  editor: (workspaceId: string, path: string, checkpointId: string | null) =>
    invoke<EditorFile>("workbench_editor_file", {
      workspaceId,
      path,
      checkpointId,
    }),
  externalEditor: (
    workspaceId: string,
    path: string,
    checkpointId: string | null,
  ) =>
    invoke<void>("workbench_editor_external", {
      workspaceId,
      path,
      checkpointId,
    }),
  sync: (
    workspaceId: string,
    executionId: string,
    request: {
      sourcePath?: string;
      line?: number;
      page?: number;
      x?: number;
      y?: number;
    },
  ) =>
    invoke<SyncResult>("workbench_build_sync", {
      request: { workspaceId, executionId, ...request },
    }),
  jobs: (workspaceId: string) =>
    invoke<JobStatus[]>("workbench_list_jobs", { workspaceId }),
  log: (workspaceId: string, executionId: string, stream: string, offset = 0) =>
    invoke<{ text: string; nextOffset: number; truncated: boolean }>(
      "workbench_job_log",
      { workspaceId, executionId, stream, offset },
    ),
  reconcile: (workspaceId: string, executionId: string) =>
    invoke<ResearchExecution>("workbench_reconcile_job", {
      workspaceId,
      executionId,
    }),
  /** Stops an unknown outcome from asking for attention; it stays unknown. */
  dismiss: (workspaceId: string, executionId: string) =>
    invoke<ResearchExecution>("workbench_dismiss_job", {
      workspaceId,
      executionId,
    }),
  /** What a Review's accepted edits would change in a project's LaTeX.
   * Nothing is written. `root` picks the main file; null picks the likeliest. */
  reviewEditPlan: (
    workspaceId: string,
    runId: string,
    accepted: EditChoice[],
    root: string | null,
  ) =>
    invoke<ReviewEditPlan>("workbench_review_edit_plan", {
      workspaceId,
      runId,
      accepted,
      root,
    }),
  /** The LaTeX that the paragraph of one edit has in a project's paper. */
  reviewEditSource: (
    workspaceId: string,
    runId: string,
    edit: string,
    root: string | null,
  ) =>
    invoke<ParagraphSource>("workbench_review_edit_source", {
      workspaceId,
      runId,
      edit,
      root,
    }),
  workflowFindings: (runId: string) =>
    invoke<FindingPreview>("workbench_workflow_finding_preview", { runId }),
  findingPackage: (packageValue: FindingPackage) =>
    invoke<FindingPreview>("workbench_finding_package_preview", {
      package: packageValue,
    }),
  report: (workspaceId: string, revisionId: string) =>
    invoke<ReportPreview>("workbench_report_preview", {
      workspaceId,
      revisionId,
    }),
  exportResponses: (workspaceId: string, selected: string[], format: string) =>
    invoke<ResponseExport>("workbench_response_export", {
      workspaceId,
      selected,
      format,
    }),
  focusReview: (
    workspaceId: string,
    anchorIds: string[],
    dependencyAnchorIds: string[],
    responseIds: string[],
  ) =>
    invoke<ReviewHandoff>("workbench_focus_review", {
      request: { workspaceId, anchorIds, dependencyAnchorIds, responseIds },
    }),
};
