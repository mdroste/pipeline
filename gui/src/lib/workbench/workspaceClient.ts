import { allProjectPages } from "../projectPages";
import { invoke } from "@tauri-apps/api/core";
import type {
  ClearWorkspaceRootRequest,
  CreateWorkspaceRequest,
  Mutation,
  ReconcileResult,
  RegisterWorkspaceRootRequest,
  UpdateWorkspaceRequest,
  Workspace,
  WorkspaceList,
} from "./sessionTypes";

export const workspaceClient = {
  createWorkspace(request: CreateWorkspaceRequest) {
    return invoke<Mutation<Workspace>>("workbench_create_workspace", {
      request,
    });
  },
  registerWorkspaceRoot(request: RegisterWorkspaceRootRequest) {
    return invoke<Mutation<Workspace>>("workbench_register_workspace_root", {
      request,
    });
  },
  clearWorkspaceRoot(request: ClearWorkspaceRootRequest) {
    return invoke<Mutation<Workspace>>("workbench_clear_workspace_root", {
      request,
    });
  },
  forFolder(folder: string) {
    return invoke<Workspace | null>("workbench_workspace_for_folder", {
      folder,
    });
  },
  getWorkspace(workspaceId: string) {
    return invoke<Workspace>("workbench_get_workspace", { workspaceId });
  },
  async listWorkspaces(includeArchived = false) {
    let sequence = 0;
    const workspaces = await allProjectPages<Workspace>(async (afterId) => {
      const page = await invoke<WorkspaceList>("workbench_list_workspaces", {
        includeArchived,
        ...(afterId ? { afterId } : {}),
      });
      sequence = page.sequence;
      return page.workspaces;
    });
    return { sequence, workspaces };
  },
  updateWorkspace(request: UpdateWorkspaceRequest) {
    return invoke<Mutation<Workspace>>("workbench_update_workspace", {
      request,
    });
  },
  reconcileWorkspaceRoots(operationId: string) {
    return invoke<ReconcileResult>("workbench_reconcile_workspace_roots", {
      operationId,
    });
  },
};
