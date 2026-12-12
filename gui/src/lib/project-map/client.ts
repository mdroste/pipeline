import { invoke } from "@tauri-apps/api/core";
import type {
  EarlierCopy,
  HistoryPage,
  HistorySince,
  ProjectChecks,
  ProjectMap,
} from "./types";

/** Reads of the project folder as it is now. Nothing here runs code. */
export const projectMapClient = {
  read: (workspaceId: string, output?: string) =>
    invoke<ProjectMap>("workbench_project_map", {
      workspaceId,
      ...(output && { output }),
    }),
  checks: (workspaceId: string) =>
    invoke<ProjectChecks>("workbench_project_checks", { workspaceId }),
  /** What changed in the folder since `since`, an ISO time, from Git. */
  since: (workspaceId: string, since: string) =>
    invoke<HistorySince>("workbench_project_since", { workspaceId, since }),
  /** One page of the project's commits, newest first. */
  history: (workspaceId: string, skip: number) =>
    invoke<HistoryPage>("workbench_project_history", { workspaceId, skip }),
  /** A file as it was before its last change, with the copy there now. */
  earlier: (workspaceId: string, path: string) =>
    invoke<EarlierCopy>("workbench_project_earlier", { workspaceId, path }),
  /** Hide one number note, or bring it back. */
  dismiss: (workspaceId: string, key: string, dismissed: boolean) =>
    invoke<void>("workbench_project_map_dismiss", {
      workspaceId,
      key,
      dismissed,
    }),
};
