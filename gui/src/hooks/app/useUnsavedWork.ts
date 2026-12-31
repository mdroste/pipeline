// What would be lost by leaving a page, and the question asked before it is.
// Pages report their unsaved work or how to save it; every way of leaving a
// page goes through `confirmLeaveCurrentPage`.
import {
  useCallback,
  useRef,
  useState,
  type MutableRefObject,
  type RefObject,
} from "react";
import { confirmDialog } from "../../components/DialogService";
import { confirmDiscard } from "../../components/confirmDiscard";
import type { AppPage } from "../../components/NavRail";
import type { AppRoute } from "../../lib/router";
import { forgetWorkflowDraft } from "../../lib/workflowDraftRecovery";

/** The project page's own check before it is left. It is told the route being
 *  opened, because another place in the same project keeps the page's views. */
export type WorkspaceLeaveHandler = (next?: AppRoute) => Promise<boolean>;

/** `navigationSequence` counts attempts to leave, so an answer that comes after
 *  a newer attempt is not acted on. */
export function useUnsavedWork(
  pageRef: RefObject<AppPage>,
  navigationSequence: MutableRefObject<number>,
) {
  const workspaceSaveRef = useRef<WorkspaceLeaveHandler | null>(null);
  const registerWorkspaceSave = useCallback(
    (save: WorkspaceLeaveHandler | null) => {
      workspaceSaveRef.current = save;
    },
    [],
  );
  const projectSaveRef = useRef<(() => Promise<boolean>) | null>(null);
  const [tasksDirty, setTasksDirty] = useState(false);
  const tasksDirtyRef = useRef(false);
  tasksDirtyRef.current = tasksDirty;
  const [workflowDirty, setWorkflowUnsaved] = useState(false);
  // The designer can hold another workflow than the one New review uses.
  const editedWorkflow = useRef<string | null>(null);
  const setWorkflowDirty = useCallback((dirty: boolean, workflow?: string) => {
    editedWorkflow.current = dirty ? (workflow ?? null) : null;
    setWorkflowUnsaved(dirty);
  }, []);
  const [settingsDirty, setSettingsDirty] = useState(false);
  const [projectsDirty, setProjectsDirty] = useState(false);
  const [dashboardDirty, setDashboardDirty] = useState(false);
  const unsavedRef = useRef({
    workflowDirty,
    settingsDirty,
    projectsDirty,
    tasksDirty,
    dashboardDirty,
  });
  unsavedRef.current = {
    workflowDirty,
    settingsDirty,
    projectsDirty,
    tasksDirty,
    dashboardDirty,
  };
  const registerProjectSave = useCallback(
    (save: (() => Promise<boolean>) | null) => {
      projectSaveRef.current = save;
    },
    [],
  );
  const confirmLeaveCurrentPage = useCallback(
    async (nextPage: AppPage, next?: AppRoute) => {
      const sequence = ++navigationSequence.current;
      const currentPage = pageRef.current;
      // Automation drafts are saved on this device as they change, so this asks
      // only when a draft could not be saved or is still being prepared. It may
      // still be on this device, so this never says the draft is discarded.
      if (currentPage === "tasks" && tasksDirtyRef.current) {
        const allowed = await confirmDialog(
          "Your changes to this automation haven’t been saved.",
          {
            title: "Leave without saving?",
            confirmLabel: "Leave without saving",
            cancelLabel: "Keep editing",
            destructive: true,
          },
        );
        return allowed && sequence === navigationSequence.current;
      }
      if (nextPage === currentPage && currentPage !== "workspace") return true;
      if (currentPage === "workspace" && workspaceSaveRef.current) {
        const saved = await workspaceSaveRef.current(next);
        return saved && sequence === navigationSequence.current;
      }
      if (currentPage === "projects" && projectSaveRef.current) {
        const saved = await projectSaveRef.current();
        return saved && sequence === navigationSequence.current;
      }
      const unsaved = unsavedRef.current;
      if (currentPage === "pipeline" && unsaved.workflowDirty) {
        const allowed = await confirmDiscard("this workflow");
        if (!allowed || sequence !== navigationSequence.current) return false;
        if (editedWorkflow.current) forgetWorkflowDraft(editedWorkflow.current);
        return true;
      }
      if (currentPage === "dashboard" && unsaved.dashboardDirty) {
        const allowed = await confirmDiscard("your Dashboard layout");
        return allowed && sequence === navigationSequence.current;
      }
      if (currentPage === "settings" && unsaved.settingsDirty) {
        const allowed = await confirmDiscard("Settings");
        return allowed && sequence === navigationSequence.current;
      }
      return true;
    },
    [pageRef, navigationSequence],
  );
  return {
    registerWorkspaceSave,
    registerProjectSave,
    setTasksDirty,
    setDashboardDirty,
    setWorkflowDirty,
    setSettingsDirty,
    setProjectsDirty,
    unsavedRef,
    confirmLeaveCurrentPage,
  };
}
