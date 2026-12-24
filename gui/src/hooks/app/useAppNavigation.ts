import {
  useCallback,
  useEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type Dispatch,
  type SetStateAction,
} from "react";
import { confirmDialog } from "../../components/DialogService";
import { confirmDiscardSettings } from "../../components/settings/discardChanges";
import type { AppPage } from "../../components/NavRail";
import type { SettingsSection } from "../../components/SettingsPage";
import { appEvents } from "../../lib/appEvents";
import { startupRoute } from "../../lib/appPreferences";
import {
  router,
  type AppRoute,
  type AutomationView,
  type HelpSection,
} from "../../lib/router";
import type { ArtifactSelectionTarget } from "../../lib/artifactTypes";
import { loadDeskLayout, saveDeskLayout } from "../../lib/deskLayout";
import { forgetWorkflowDraft } from "../../lib/workflowDraftRecovery";
import type { WorkspaceDestination } from "../../lib/workspaceNavigation";
import type { DepsReport } from "../../lib/settingsTypes";

export function useAppNavigation() {
  // The router owns the current location. Initialize it once per app mount
  // using the startup preference (Home by default), or the route a recovery
  // from an interface failure chose.
  const routerInitialized = useRef(false);
  if (!routerInitialized.current) {
    routerInitialized.current = true;
    router.init(router.restartRoute ?? startupRoute(localStorage));
  }
  const routerSnapshot = useSyncExternalStore(
    router.subscribe,
    router.getSnapshot,
  );
  const route = routerSnapshot.route;
  const page = route.page;
  const setPageState = useCallback(
    (next: AppPage) => router.apply({ page: next } as AppRoute),
    [],
  );
  // Route-derived destination parameters.
  const taskSessionId =
    route.page === "tasks" ? (route.taskSessionId ?? null) : null;
  const taskId = route.page === "tasks" ? (route.taskId ?? null) : null;
  const discoveryId =
    route.page === "tasks" ? (route.discoveryId ?? null) : null;
  const automatePath =
    route.page === "tasks" ? (route.automatePath ?? null) : null;
  const automationView = route.page === "tasks" ? route.view : undefined;
  const createAutomation = route.page === "tasks" && route.create === true;
  const [taskEntryRequest, setTaskEntryRequest] = useState(0);
  const workspaceSaveRef = useRef<(() => Promise<boolean>) | null>(null);
  const registerWorkspaceSave = useCallback(
    (save: (() => Promise<boolean>) | null) => {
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
  const pageRef = useRef(page);
  pageRef.current = page;
  const navigationSequence = useRef(0);
  const registerProjectSave = useCallback(
    (save: (() => Promise<boolean>) | null) => {
      projectSaveRef.current = save;
    },
    [],
  );
  const confirmLeaveCurrentPage = useCallback(async (nextPage: AppPage) => {
    const sequence = ++navigationSequence.current;
    const currentPage = pageRef.current;
    // Automation drafts are saved on this device as they change, so this asks
    // only when a draft could not be saved or is still being prepared.
    if (currentPage === "tasks" && tasksDirtyRef.current) {
      const allowed = await confirmDialog(
        "Your automation changes are not saved yet. Leave anyway?",
        {
          title: "Leave without saving?",
          confirmLabel: "Leave without saving",
          destructive: true,
        },
      );
      return allowed && sequence === navigationSequence.current;
    }
    if (nextPage === currentPage && currentPage !== "workspace") return true;
    if (currentPage === "workspace" && workspaceSaveRef.current) {
      const saved = await workspaceSaveRef.current();
      return saved && sequence === navigationSequence.current;
    }
    if (currentPage === "projects" && projectSaveRef.current) {
      const saved = await projectSaveRef.current();
      return saved && sequence === navigationSequence.current;
    }
    const unsaved = unsavedRef.current;
    if (currentPage === "pipeline" && unsaved.workflowDirty) {
      const allowed = await confirmDialog(
        "You have unsaved review changes. Leave and discard them?",
        {
          title: "Discard unsaved changes?",
          confirmLabel: "Discard and leave",
          destructive: true,
        },
      );
      if (!allowed || sequence !== navigationSequence.current) return false;
      if (editedWorkflow.current) forgetWorkflowDraft(editedWorkflow.current);
      return true;
    }
    if (currentPage === "dashboard" && unsaved.dashboardDirty) {
      const allowed = await confirmDialog(
        "You have unsaved changes to your Dashboard layout. Leave and discard them?",
        {
          title: "Discard unsaved changes?",
          confirmLabel: "Discard and leave",
          destructive: true,
        },
      );
      return allowed && sequence === navigationSequence.current;
    }
    if (currentPage === "settings" && unsaved.settingsDirty) {
      const allowed = await confirmDiscardSettings();
      return allowed && sequence === navigationSequence.current;
    }
    return true;
  }, []);
  // Every navigation channel — rail clicks, close/back callbacks, hash
  // back/forward, notification deep links — runs the same leave guard, which
  // the router applies before committing a route.
  useEffect(() => {
    router.setGuard((next) => confirmLeaveCurrentPage(next.page));
    return () => router.setGuard(null);
  }, [confirmLeaveCurrentPage]);
  useEffect(() => {
    router.installHashSync();
  }, []);
  const setPage = useCallback((next: AppPage) => {
    void router.navigate({ page: next } as AppRoute);
  }, []);
  const settingsInitialSection: SettingsSection =
    route.page === "settings" && route.section
      ? (route.section as SettingsSection)
      : "general";
  const settingsTargetId =
    route.page === "settings" ? route.targetId : undefined;
  const helpInitialSection = route.page === "help" ? route.section : undefined;
  const historyRunId = route.page === "history" ? (route.runId ?? null) : null;
  const [workspaceEntry, setWorkspaceEntry] = useState<{
    surface: "chat" | "project";
    target?: Extract<AppRoute, { page: "workspace" }>;
    request: number;
  }>({
    target: route.page === "workspace" ? route : undefined,
    surface:
      localStorage.getItem("pipeline.workspace.surface") === "chat"
        ? "chat"
        : "project",
    request: 0,
  });
  const [newProjectRequest, setNewProjectRequest] = useState(0);

  const [settingsNavigationKey, setSettingsNavigationKey] = useState(0);
  // Rich artifact target accompanying a history run route (not serialized;
  // restored relaunches open the run without a preselected source). It
  // belongs to one run, so a target left from another run never opens.
  const [historySource, setHistorySource] = useState<{
    runId: string;
    target: ArtifactSelectionTarget;
  } | null>(null);
  const historySourceRef = useRef(historySource);
  historySourceRef.current = historySource;
  const historySourceSelection =
    historySource && historySource.runId === historyRunId
      ? historySource.target
      : null;
  const clearHistorySourceSelection = useCallback(
    () => setHistorySource(null),
    [],
  );
  const handleNavigate = async (nextPage: AppPage) => {
    return router.navigate({ page: nextPage } as AppRoute);
  };

  const openHelp = async (section?: HelpSection) => {
    await router.navigate({ page: "help", section });
  };

  const openWorkspace = async (surface: "chat" | "project") => {
    await router.navigate({ page: "workspace", surface });
  };

  const openWorkspaceProject = async (
    projectId: string,
    destination: WorkspaceDestination = "overview",
  ) => {
    await router.navigate({
      page: "workspace",
      projectId,
      surface: "project",
      destination,
    });
  };

  /** A new conversation outside any project. */
  const [creatingConversation, setCreatingConversation] = useState(false);
  const startingConversation = useRef<Promise<boolean> | null>(null);
  const startConversation = () => {
    setCreatingConversation(true);
    startingConversation.current ??= createUnfiledConversation().finally(() => {
      startingConversation.current = null;
      setCreatingConversation(false);
    });
    return startingConversation.current;
  };
  const createUnfiledConversation = async () => {
    // Asked first, so declining to leave this page creates nothing.
    if (!(await confirmLeaveCurrentPage("workspace"))) return false;
    const sequence = ++navigationSequence.current;
    const [{ conversationClient }, { newOperation }] = await Promise.all([
      import("../../lib/workbench/conversationClient"),
      import("../../lib/workspaceSessionState"),
    ]);
    const created = await conversationClient.createSession({
      workspaceId: null,
      title: "New conversation",
      operationId: newOperation("create-session"),
    });
    appEvents.emit("conversations-changed", {});
    if (sequence !== navigationSequence.current) return false;
    router.apply({
      page: "workspace",
      sessionId: created.record.id,
      surface: "chat",
    });
    return true;
  };

  const createWorkspaceProject = async () => {
    if (!(await router.navigate({ page: "workspace", surface: "project" })))
      return;
    setNewProjectRequest((request) => request + 1);
  };

  const openPaddleInstallSettings = async () => {
    await router.navigate({
      page: "settings",
      section: "extraction",
      targetId: "paddleocr-local-engine",
    });
  };

  const openWorkspaceSession = async (id: string, messageId?: string) => {
    const sequence = ++navigationSequence.current;
    const { conversationClient } =
      await import("../../lib/workbench/conversationClient");
    const snapshot = await conversationClient.sessionSnapshot(id);
    if (sequence !== navigationSequence.current) return false;
    const allowed = await router.navigate({
      page: "workspace",
      sessionId: id,
      projectId: snapshot.session.workspaceId ?? undefined,
      surface: "chat",
      ...(messageId ? { messageId } : {}),
    });
    if (!allowed) return false;
    return true;
  };

  const openTask = async (sessionId: string | null, id?: string) => {
    await router.navigate({
      page: "tasks",
      taskSessionId: sessionId ?? undefined,
      taskId: id,
    });
  };

  // The source is set before the route commits, so the report opens on it in
  // its first render instead of loading again when the source arrives.
  const openHistoryRun = useCallback(
    async (runId: string, source: ArtifactSelectionTarget | null) => {
      const previous = historySourceRef.current;
      const next = source ? { runId, target: source } : null;
      setHistorySource(next);
      const origin = router.route;
      const projectId =
        origin.page === "workspace" ? origin.projectId : undefined;
      if (
        await router.navigate({
          page: "history",
          runId,
          ...(projectId ? { projectId } : {}),
        })
      )
        return;
      // Declined: restore the earlier source unless a newer one replaced it.
      setHistorySource((current) => (current === next ? previous : current));
    },
    [],
  );

  const openActivityProject = async (id: string) => {
    await router.navigate({
      page: "workspace",
      projectId: id,
      surface: "project",
      // Build jobs, their logs and recovery show above the manuscript.
      destination: "writing",
    });
  };

  const openActivityTask = async (id: string) => {
    await router.navigate({ page: "tasks", taskId: id });
  };

  const openAutomations = async (view: AutomationView) => {
    await router.navigate({
      page: "tasks",
      ...(view !== "active" ? { view } : {}),
    });
  };

  const newAutomation = async () => {
    await router.navigate({ page: "tasks", create: true });
  };

  return {
    route,
    page,
    setPageState,
    taskSessionId,
    taskId,
    discoveryId,
    automatePath,
    automationView,
    createAutomation,
    taskEntryRequest,
    setTaskEntryRequest,
    registerWorkspaceSave,
    registerProjectSave,
    setTasksDirty,
    setDashboardDirty,
    setWorkflowDirty,
    setSettingsDirty,
    setProjectsDirty,
    unsavedRef,
    confirmLeaveCurrentPage,
    setPage,
    settingsInitialSection,
    settingsTargetId,
    helpInitialSection,
    historyRunId,
    workspaceEntry,
    setWorkspaceEntry,
    newProjectRequest,
    setNewProjectRequest,
    settingsNavigationKey,
    setSettingsNavigationKey,
    historySourceSelection,
    clearHistorySourceSelection,
    handleNavigate,
    openHelp,
    openWorkspace,
    openWorkspaceProject,
    createWorkspaceProject,
    openPaddleInstallSettings,
    openWorkspaceSession,
    startConversation,
    creatingConversation,
    openTask,
    openHistoryRun,
    openActivityProject,
    openActivityTask,
    openAutomations,
    newAutomation,
  };
}

export type AppNavigation = ReturnType<typeof useAppNavigation>;

export function useRememberAppPage(page: AppPage) {
  useEffect(() => {
    // Legacy key kept for older builds that only remembered four pages; the
    // router persists the complete route separately.
    if (
      page === "workspace" ||
      page === "project-index" ||
      page === "home" ||
      page === "main"
    )
      try {
        localStorage.setItem(
          "pipeline.ui.page",
          page === "main" ? "home" : page,
        );
      } catch {
        /* Optional navigation preference. */
      }
  }, [page]);
}

export function useAppRouteCommits(
  navigation: AppNavigation,
  checkDependencies: () => Promise<DepsReport | null>,
  setTasksAttention: Dispatch<SetStateAction<boolean>>,
) {
  const {
    route,
    setTaskEntryRequest,
    setSettingsNavigationKey,
    clearHistorySourceSelection,
    setWorkspaceEntry,
  } = navigation;
  // Route-commit side effects. Registered as a plain router subscription (not
  // an effect on the snapshot) so storage preparation runs synchronously
  // before React renders the destination — pages read these keys on mount.
  const previousRouteRef = useRef<AppRoute>(route);
  // Settings changes that affect readiness start their own check, so leaving
  // Settings checks again only when the researcher left the window during the
  // visit, for example to sign in to a command-line tool in Terminal.
  const settingsAway = useRef(false);
  useEffect(() => {
    const away = () => {
      if (previousRouteRef.current.page === "settings")
        settingsAway.current = true;
    };
    window.addEventListener("blur", away);
    return () => window.removeEventListener("blur", away);
  }, []);
  useEffect(() => {
    return router.subscribe(({ route: next }) => {
      const previous = previousRouteRef.current;
      previousRouteRef.current = next;
      if (next.page === "tasks") {
        setTasksAttention(false);
        setTaskEntryRequest((request) => request + 1);
      }
      if (previous.page === "settings" && next.page !== "settings") {
        if (settingsAway.current) void checkDependencies();
        settingsAway.current = false;
      }
      if (next.page === "settings") setSettingsNavigationKey((key) => key + 1);
      // A cited source belongs to one visit to a saved run; opening a run
      // any other way (or leaving it) must not reuse it.
      if (next.page !== "history" || !next.runId) clearHistorySourceSelection();
      if (next.page === "workspace") {
        try {
          if (next.projectId) {
            // Opening a conversation leaves the project's own tab as it was.
            if (next.destination)
              saveDeskLayout(next.projectId, {
                ...loadDeskLayout(next.projectId),
                tab: next.destination,
                object: null,
                comparison: null,
              });
            localStorage.setItem(
              "pipeline.workspace.workspaceId",
              next.projectId,
            );
          } else if (next.sessionId) {
            localStorage.removeItem("pipeline.workspace.workspaceId");
          }
          if (next.sessionId)
            localStorage.setItem(
              "pipeline.workspace.sessionId",
              next.sessionId,
            );
          if (next.surface)
            localStorage.setItem("pipeline.workspace.surface", next.surface);
        } catch {
          /* Entry identity must not depend on optional preference storage. */
        }
        setWorkspaceEntry((entry) => ({
          surface: next.surface ?? entry.surface,
          target: next,
          request: entry.request + 1,
        }));
      }
    });
  }, [checkDependencies]);
}
