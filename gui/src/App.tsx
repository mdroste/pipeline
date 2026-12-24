import { useAppAppearance } from "./hooks/useAppAppearance";
import { useAppNotifications } from "./hooks/useAppNotifications";
import { useAppController } from "./hooks/useAppController";
import {
  Suspense,
  lazy,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import ConsoleWorkspace from "./components/console/ConsoleWorkspace";
import NavRail from "./components/NavRail";
import WindowTitleBar from "./components/WindowTitleBar";
import {
  NavRailSlotProvider,
  useNavRailSlot,
} from "./components/nav-rail/navRailSlot";
import ErrorBoundary from "./components/ErrorBoundary";
import RouteBoundary from "./components/app/RouteBoundary";
import AppBanners from "./components/app/AppBanners";
import RouteAnnouncer from "./components/app/RouteAnnouncer";
import { BannerSlotProvider } from "./components/app/bannerSlot";
import { navigationKey, routeLocation } from "./components/app/routeLocation";
import { useHistoryShortcuts } from "./components/app/historyNavigation";
import { useAppShortcuts } from "./components/app/useAppShortcuts";
import GetStartedHost from "./components/get-started/GetStartedHost";
import {
  ExampleReviewSurface,
  ExampleReviewSurfaceProvider,
  useExampleReviewSurface,
} from "./components/get-started/ExampleReviewSurface";
import { openGetStarted } from "./lib/getStarted";
import { HistoryRunOpener } from "./hooks/app/historyRunOpener";
import WindowControls from "./components/WindowControls";
import { isMac, isWindows } from "./lib/platform";
import { router } from "./lib/router";
import { showsRunWorkspace } from "./lib/runInspector";
import { confirmUpdateRestart } from "./lib/updateRestart";
import { confirmDialog, notify } from "./components/DialogService";
import { appEvents } from "./lib/appEvents";
import type { QueuedRun } from "./lib/reviewTypes";
import { workbenchErrorMessage } from "./lib/workbenchError";
import type { ReviewHandoff } from "./lib/workbench/releaseTypes";

import {
  ReviewRunView,
  SettingsPage,
  HomeRoute,
  DashboardPage,
  TasksPage,
  ProjectIndexPage,
  AppSearch,
  WorkspacePage,
  PipelinePage,
  ResearchActivity,
  HelpPage,
  HistoryPage,
  ProjectsPage,
  WorkflowGalleryPage,
  BatchPanel,
  ReportWorkspace,
} from "./components/app/routePages";

import {
  ReviewSetupReads,
  createReviewSetupReads,
} from "./components/reviewSetupReads";

import { reviewSetup, reviewConsole } from "./components/reviewPreload";

const VariablePrompt = lazy(() => import("./components/VariablePrompt"));
const DepsCheck = lazy(() => import("./components/DepsCheck"));

const RunSetupPanel = reviewSetup.Component;
const Console = reviewConsole.Component;

function AppShell() {
  const exampleReviewSurface = useExampleReviewSurface();
  useAppAppearance();
  const {
    navigation,
    setup,
    reviewLaunch,
    attention,
    appearance,
    projects,
    reviewView,
    currentWork,
    closePipeline,
    openActivityReview,
  } = useAppController();
  const {
    openWorkspaceSession,
    startConversation,
    creatingConversation,
    openActivityProject,
    openActivityTask,
    page,
    handleNavigate,
    openWorkspaceProject,
    openWorkspace,
    openHelp,
    createWorkspaceProject,
    setPage,
    workspaceEntry,
    newProjectRequest,
    setNewProjectRequest,
    openTask,
    taskSessionId,
    taskId,
    discoveryId,
    automatePath,
    automationView,
    createAutomation,
    newAutomation,
    taskEntryRequest,
    setTasksDirty,
    setDashboardDirty,
    setWorkflowDirty,
    openPaddleInstallSettings,
    helpInitialSection,
    setSettingsDirty,
    settingsInitialSection,
    settingsTargetId,
    settingsNavigationKey,
    historyRunId,
    route,
    historySourceSelection,
    openHistoryRun,
    registerProjectSave,
    registerWorkspaceSave,
    setProjectsDirty,
  } = navigation;
  const {
    showDeps,
    depsReport,
    setShowDeps,
    depsScope,
    setDepsScope,
    systemReady,
    pendingRun,
    setPendingRun,
    depsLoading,
    depsError,
    checkDependencies,
    configVersion,
    runConfigError,
    setRunConfigError,
    runConfigLoading,
    inputSlots,
    setupInputs,
    setSetupInputs,
    inputMode,
    inputSelection,
    paperPath,
    authorNote,
    setAuthorNote,
    authorNoteFocusKey,
    matchWriting,
    setMatchWriting,
    matchWritingAvailable,
    runProfile,
    parallelOverrides,
    parallelOverridesSeed,
    selectionKey,
    setPaperPath,
    setInputSelection,
    setParallelOverrides,
    setParallelOverridesSeed,
    handleProfileChange,
    loadRunSetup,
    setConfigVersion,
  } = setup;
  const {
    launch,
    summary: reviewSummary,
    launchError,
    launchRetry,
    clearLaunchError,
    handleNewRun,
    preparingRun,
    handleStart,
    handleWorkspaceReviewHandoff,
    openRun,
    rerunReview,
    setUpAgain,
  } = reviewLaunch;
  const {
    tasksAttention,
    workspaceActive,
    workspaceAttention,
    workspaceTurns,
    waitingSession,
  } = attention;
  const {
    closeProtectionUnavailable,
    setCloseProtectionUnavailable,
    navRailWidth,
    setNavRailWidth,
    navRailCollapsed,
    toggleNavRail,
    theme,
    handleThemeChange,
  } = appearance;
  const { recentProjects, projectsLoading } = projects;
  const {
    hasCurrentRun,
    isRunning,
    listenersReady,
    providerLimitNotices,
    batchActive,
    state,
    runQueue,
    selectedRun,
    resultError,
    retryResult,
    seenRuns,
    runningReviews,
    dismissRuns,
    cancelRun,
    activeRunPlan,
    stageHistory,
    runStartedAt,
    passTimes,
    reviewRouting,
    logs,
    usage,
  } = reviewView;
  useAppNotifications(runQueue.runs, depsReport);
  useHistoryShortcuts();
  useEffect(() => {
    if (isRunning) reviewConsole.preload();
  }, [isRunning]);
  const [returnSection, setReturnSection] = useState<
    "document" | "models" | null
  >(null);
  const openReviewSettings = async (
    section: "workflow" | "providers" | "extraction",
    targetId?: string,
  ) => {
    const fromSetup = route.page === "main" && !route.runKey && !selectedRun;
    if (!(await router.navigate({ page: "settings", section, targetId })))
      return;
    if (fromSetup)
      setReturnSection(section === "extraction" ? "document" : "models");
    setShowDeps(false);
  };
  useEffect(() => {
    if (
      (page !== "settings" && page !== "main") ||
      (route.page === "main" && route.runKey)
    )
      setReturnSection(null);
  }, [page, route]);
  // A review's address in the queue ends when Pipeline quits; its saved run
  // is what a restart can reopen.
  const shownRunId =
    page === "main"
      ? (selectedRun?.runId ?? (state.kind === "done" ? state.runId : null))
      : null;
  useEffect(() => {
    if (shownRunId)
      router.rememberForRestart({ page: "history", runId: shownRunId });
  }, [shownRunId, route]);
  const [searchOpen, setSearchOpen] = useState(false);
  const [searchKind, setSearchKind] = useState("All types");
  useEffect(
    () =>
      appEvents.on("open-search", ({ kind }) => {
        setSearchKind(kind ?? "All types");
        setSearchOpen(true);
      }),
    [],
  );
  const rail = useNavRailSlot();
  useAppShortcuts({
    searchOpen,
    toggleSearch: () => {
      setSearchKind("All types");
      setSearchOpen((open) => !open);
    },
    // Inside a project, a new conversation joins it, as New does.
    newConversation: () =>
      rail?.workspace?.newConversation
        ? rail.workspace.newConversation()
        : newConversation(),
    openSettings: () => void handleNavigate("settings"),
    toggleSidebar: toggleNavRail,
    openShortcuts: () => void openHelp("shortcuts"),
  });
  // Every destination shares the content scroller below, so open each new
  // page, review, or saved run at the top. A layout effect runs before pages'
  // passive effects, so a page that restores its own offset still wins.
  const contentRef = useRef<HTMLDivElement>(null);
  const routeRunKey = route.page === "main" ? (route.runKey ?? null) : null;
  useLayoutEffect(() => {
    if (contentRef.current) contentRef.current.scrollTop = 0;
  }, [page, routeRunKey, historyRunId]);
  const [reportTitle, setReportTitle] = useState<string | null>(null);
  const locationContext = {
    projectName: rail?.workspace?.projectName,
    inProject: rail?.workspace ? rail.workspace.projectId !== null : undefined,
    destination: rail?.workspace?.destination,
    runLabel: selectedRun?.label,
    reportTitle,
  };
  const location = routeLocation(route, locationContext);
  // Finished reviews not opened since they finished get a marker in the rail.
  const unseenRuns = useMemo(
    () =>
      new Set(
        runQueue.runs
          .filter(
            (run) =>
              (run.status === "done" || run.status === "failed") &&
              !seenRuns.has(run.key),
          )
          .map((run) => run.key),
      ),
    [runQueue.runs, seenRuns],
  );
  const runActivity = {
    running: runningReviews,
    queued: runQueue.runs.filter((run) => run.status === "queued").length,
    limit: runQueue.limit,
  };
  const cancelReview = async (run: QueuedRun) => {
    if (
      run.status === "running" &&
      !(await confirmDialog(
        run.paddlePaused != null
          ? `Stop the review of ${run.label}? You’ll lose the unfinished parse. To keep your progress, ${run.paddlePaused ? "leave it paused" : "pause parsing instead"}.`
          : `Stop the review of ${run.label}? Completed steps stay in Review history and can be resumed.`,
        {
          title: "Stop review?",
          confirmLabel: "Stop review",
          cancelLabel: run.paddlePaused ? "Keep paused" : "Keep running",
          destructive: true,
        },
      ))
    )
      return;
    await cancelRun(run.key).catch((error: unknown) =>
      notify(`Couldn't stop the review. ${workbenchErrorMessage(error)}`),
    );
  };
  const dismissReviews = (key?: string) => {
    void dismissRuns(key).catch((error: unknown) =>
      notify(`Couldn't update the list. ${workbenchErrorMessage(error)}`),
    );
  };
  // A listed conversation can be gone by the time it is clicked.
  const openConversation = (id: string, messageId?: string) => {
    void openWorkspaceSession(id, messageId).catch((error: unknown) => {
      notify(`Couldn't open the conversation. ${workbenchErrorMessage(error)}`);
      appEvents.emit("conversations-changed", {});
    });
  };
  const newConversation = () => {
    void startConversation().catch((error: unknown) =>
      notify(
        `Couldn't start the conversation. ${workbenchErrorMessage(error)}`,
      ),
    );
  };
  // The Workspace page is memoized, so a background review event that redraws
  // the shell leaves it alone. Its callbacks keep one identity and call this
  // render's handlers, as inline handlers made during this render would.
  const workspaceHandlers = useRef({
    openConversation,
    handleNavigate,
    openTask,
    handleWorkspaceReviewHandoff,
  });
  useLayoutEffect(() => {
    workspaceHandlers.current = {
      openConversation,
      handleNavigate,
      openTask,
      handleWorkspaceReviewHandoff,
    };
  });
  const openWorkspaceConversation = useCallback(
    (id: string) => workspaceHandlers.current.openConversation(id),
    [],
  );
  const showAllWorkspaceProjects = useCallback(
    () => void workspaceHandlers.current.handleNavigate("project-index"),
    [],
  );
  const handleNewProjectRequest = useCallback(
    () => setNewProjectRequest(0),
    [setNewProjectRequest],
  );
  const openWorkspaceTasks = useCallback(
    (session: string, id?: string) =>
      void workspaceHandlers.current.openTask(session, id),
    [],
  );
  const handOffWorkspaceReview = useCallback(
    (handoff: ReviewHandoff) =>
      void workspaceHandlers.current.handleWorkspaceReviewHandoff(handoff),
    [],
  );

  const setupReads = useMemo(createReviewSetupReads, [configVersion, page]);
  // The window itself never scrolls. Relative and clip contain visually hidden
  // elements that sit outside a page's scroller, so neither focus nor the
  // scroll wheel can move the shell and leave blank space below it.
  const shell = (
    <div
      data-testid="app-shell"
      className="relative flex h-screen flex-col overflow-clip bg-sunken dark:bg-surface"
    >
      {searchOpen && (
        <Suspense fallback={null}>
          <AppSearch
            initialKind={searchKind}
            onClose={() => setSearchOpen(false)}
            onOpenConversation={openConversation}
            onOpenRun={(id) => void openHistoryRun(id, null)}
          />
        </Suspense>
      )}
      {showDeps && (
        <Suspense fallback={null}>
          <DepsCheck
            report={depsReport}
            scope={depsScope}
            checking={depsLoading}
            error={depsError}
            onRetry={() => void checkDependencies()}
            onDismiss={() => setShowDeps(false)}
            onOpenModels={(target) =>
              void openReviewSettings("providers", target)
            }
            onOpenPdfSettings={() =>
              void openReviewSettings("extraction", "paddleocr-local-engine")
            }
          />
        </Suspense>
      )}

      <GetStartedHost
        dependencies={depsReport}
        dependenciesLoading={depsLoading}
        onCheckDependencies={() => void checkDependencies()}
        onNewReview={() => void handleNewRun()}
        onNewProject={() => void createWorkspaceProject()}
      />

      {pendingRun && (
        <Suspense fallback={null}>
          <VariablePrompt
            variables={pendingRun.variables}
            inputSlots={pendingRun.inputSlots}
            initialValues={launchRetry?.values}
            initialInputs={
              launchRetry?.message ? launchRetry.inputs : setupInputs
            }
            error={launchRetry?.message}
            onCancel={() => setPendingRun(null)}
            onSubmit={(values, inputs) => {
              const snapshot = pendingRun;
              setPendingRun(null);
              void launch(snapshot, values, inputs);
            }}
          />
        </Suspense>
      )}

      {/* Invisible window-wide drag strip along the very top edge (macOS).
          Only 6px tall, so it clears the controls in top bars and banners;
          those bars' backgrounds drag the window as well ("deep" regions,
          where buttons and other controls still take their own clicks). It
          lies over dialogs, which cover those bars. */}
      {isMac && (
        <div
          data-tauri-drag-region
          className="fixed inset-x-0 top-0 z-ui-window h-1.5"
        />
      )}
      {isWindows && <WindowControls />}

      <WindowTitleBar
        collapsed={navRailCollapsed}
        isMac={isMac}
        isWindows={isWindows}
        onToggleSidebar={toggleNavRail}
        location={location.trail}
      />
      <RouteAnnouncer
        location={location}
        navigationKey={navigationKey(route, locationContext)}
        contentRef={contentRef}
      />

      <div className="flex min-h-0 flex-1">
        <NavRail
          collapsed={navRailCollapsed}
          onActivity={() => void handleNavigate("activity")}
          tasksAttention={tasksAttention}
          activePage={exampleReviewSurface?.page ?? page}
          transientNavigation={!!exampleReviewSurface?.page}
          transientProjectNavigation={exampleReviewSurface?.projectNavigation}
          batchActive={batchActive}
          runs={runQueue.runs}
          runLimit={runQueue.limit}
          activeRunKey={selectedRun?.key ?? null}
          unseenRuns={unseenRuns}
          onOpenRun={(key) => void openRun(key)}
          onCancelRun={(run) => void cancelReview(run)}
          onDismissRuns={dismissReviews}
          onSearch={() => {
            setSearchKind("All types");
            setSearchOpen(true);
          }}
          onNewConversation={newConversation}
          onNewProject={() => void createWorkspaceProject()}
          onNewAutomation={() => void newAutomation()}
          onOpenConversations={() =>
            waitingSession
              ? openConversation(waitingSession)
              : void openWorkspace("chat")
          }
          onConfigureRuns={() =>
            void router.navigate({
              page: "settings",
              section: "workflow",
              targetId: "max-concurrent-reviews",
            })
          }
          workspaceActive={workspaceActive}
          workspaceTurns={workspaceTurns}
          onOpenConversation={openConversation}
          workspaceAttention={workspaceAttention}
          dependenciesReady={systemReady}
          dependenciesLoading={depsLoading}
          dependenciesError={depsError}
          width={navRailWidth}
          onResize={setNavRailWidth}
          onNewRun={handleNewRun}
          onNavigate={(next) => {
            if (next === "workspace") openWorkspace("project");
            else void handleNavigate(next);
          }}
          recentProjects={recentProjects}
          recentProjectsLoading={projectsLoading}
          onOpenProject={openWorkspaceProject}
          onDependencies={() => {
            setDepsScope("system");
            setShowDeps(true);
            void checkDependencies();
          }}
        />

        <main className="flex min-w-0 flex-1 flex-col">
          <AppBanners
            closeProtectionUnavailable={closeProtectionUnavailable}
            onDismissCloseProtection={() =>
              setCloseProtectionUnavailable(false)
            }
            confirmRestart={() =>
              confirmUpdateRestart(currentWork(), confirmDialog)
            }
            // The Workspace page shows its own notice and the approval itself.
            waitingConversation={
              page !== "workspace" && workspaceAttention
                ? {
                    title:
                      workspaceTurns.find(
                        (turn) => turn.sessionId === waitingSession,
                      )?.title ?? null,
                  }
                : null
            }
            onOpenWaitingConversation={() =>
              waitingSession
                ? openConversation(waitingSession)
                : void openWorkspace("chat")
            }
            providerLimitNotices={page === "main" ? providerLimitNotices : []}
            onSetUpReview={setUpAgain}
            onOpenHistoryRun={(id) => openHistoryRun(id, null)}
          />
          <ConsoleWorkspace
            console={
              // A finished report has its own Run log and Sources tabs, and
              // a running or stopped review shows its log per step.
              page === "main" &&
              state.kind !== "done" &&
              !(
                hasCurrentRun &&
                showsRunWorkspace(selectedRun, state, stageHistory)
              ) &&
              (logs.length > 0 || selectedRun?.runId) ? (
                <Suspense fallback={null}>
                  <Console
                    key={selectedRun?.key ?? "review"}
                    logs={logs}
                    usage={usage}
                    active={selectedRun?.status === "running"}
                    runId={selectedRun?.runId}
                    initialView="output"
                  />
                </Suspense>
              ) : null
            }
          >
            <ExampleReviewSurface
              ref={contentRef}
              data-testid="app-content"
              className={`min-h-0 flex-1 ${page === "settings" ? "overflow-hidden" : "overflow-auto"}`}
            >
              {/* A destination that fails to render keeps the shell. */}
              <RouteBoundary
                route={route}
                onHome={() => void handleNavigate("home")}
              >
                {page === "home" ? (
                  <HomeRoute
                    runs={runQueue.runs}
                    seenRuns={seenRuns}
                    batchActive={batchActive}
                    projects={recentProjects}
                    projectsLoading={projectsLoading}
                    projectsError={projects.projectsError}
                    retryProjects={projects.retryProjects}
                    onOpenRun={(key) => void openRun(key)}
                    onOpenConversation={openConversation}
                    onNewProject={() => void createWorkspaceProject()}
                    onOpenProject={(id) => void openWorkspaceProject(id)}
                    onNewReview={() => void handleNewRun()}
                    onNewConversation={newConversation}
                    onNewAutomation={() => void newAutomation()}
                    onNavigate={(next) => void handleNavigate(next)}
                    setupNeeded={
                      !depsLoading && (Boolean(depsError) || !systemReady)
                    }
                    onSetUp={() => openGetStarted("setup")}
                    onExampleReview={() => openGetStarted("example")}
                    onExampleProject={() => openGetStarted("project-example")}
                  />
                ) : page === "dashboard" ? (
                  <DashboardPage
                    onConversation={openConversation}
                    onDirtyChange={setDashboardDirty}
                  />
                ) : page === "project-index" ? (
                  <ProjectIndexPage
                    onOpenProject={openWorkspaceProject}
                    onResumeConversation={openWorkspaceSession}
                    onNewConversation={newConversation}
                    creatingConversation={creatingConversation}
                  />
                ) : page === "workspace" ? (
                  // A project's Reviews open saved runs (and cited sources)
                  // through the shell, like the other review entry points.
                  <HistoryRunOpener.Provider value={openHistoryRun}>
                    <WorkspacePage
                      onOpenConversation={openWorkspaceConversation}
                      onAllProjects={showAllWorkspaceProjects}
                      onSaveHandlerChange={registerWorkspaceSave}
                      entryTarget={workspaceEntry.target}
                      entryRequest={workspaceEntry.request}
                      entrySurface={workspaceEntry.surface}
                      newProjectRequest={newProjectRequest}
                      onNewProjectRequestHandled={handleNewProjectRequest}
                      onTasks={openWorkspaceTasks}
                      onReviewHandoff={handOffWorkspaceReview}
                    />
                  </HistoryRunOpener.Provider>
                ) : page === "tasks" ? (
                  <TasksPage
                    key={
                      discoveryId
                        ? `${discoveryId}:${taskEntryRequest}`
                        : "tasks"
                    }
                    entryRequest={taskEntryRequest}
                    initialDiscoveryId={discoveryId}
                    initialSessionId={taskSessionId}
                    initialTaskId={taskId}
                    onDirtyChange={setTasksDirty}
                    initialAutomatePath={automatePath}
                    initialView={automationView}
                    initialCreate={createAutomation}
                    dependencies={depsReport}
                    onCheckDependencies={() => void checkDependencies()}
                    onConversation={async (id) => {
                      await openWorkspaceSession(id);
                    }}
                  />
                ) : page === "pipeline" ? (
                  <PipelinePage
                    initialStageId={
                      route.page === "pipeline" ? route.stageId : undefined
                    }
                    onClose={() => void closePipeline()}
                    onDirtyChange={setWorkflowDirty}
                    onOpenGallery={() => handleNavigate("gallery")}
                    onProfileChange={handleProfileChange}
                    showBack={route.page === "pipeline" && !!route.fromSetup}
                    leaveGuardedByShell
                  />
                ) : page === "help" ? (
                  <HelpPage
                    onNavigate={handleNavigate}
                    onOpenPdfSettings={openPaddleInstallSettings}
                    initialSection={helpInitialSection}
                  />
                ) : page === "settings" ? (
                  <SettingsPage
                    onClose={() => setPage("main")}
                    onDirtyChange={setSettingsDirty}
                    showBack={returnSection ? "Back to review" : false}
                    theme={theme}
                    onThemeChange={handleThemeChange}
                    onSystemChange={(change) => {
                      setConfigVersion((version) => version + 1);
                      // Tuning and limits leave readiness as it was; the check
                      // starts several CLI processes.
                      if (change?.readiness !== false) void checkDependencies();
                    }}
                    onOpenDiagnostics={() => {
                      setDepsScope("system");
                      setShowDeps(true);
                      void checkDependencies();
                    }}
                    initialSection={settingsInitialSection}
                    targetId={settingsTargetId}
                    navigationKey={settingsNavigationKey}
                    dependencies={depsReport}
                  />
                ) : page === "history" ? (
                  <HistoryPage
                    onClose={() => setPage("main")}
                    showClose={false}
                    initialRunId={historyRunId}
                    initialSourceSelection={historySourceSelection}
                    onRerun={(runId, onlyFailed) =>
                      void rerunReview(runId, onlyFailed)
                    }
                    onReportTitle={setReportTitle}
                  />
                ) : page === "projects" ? (
                  <ProjectsPage
                    onDirtyChange={setProjectsDirty}
                    onSaveHandlerChange={registerProjectSave}
                    onOpenRun={(runId, source) =>
                      void openHistoryRun(runId, source ?? null)
                    }
                  />
                ) : page === "gallery" ? (
                  <WorkflowGalleryPage onInstalled={handleProfileChange} />
                ) : page === "activity" ? (
                  <ResearchActivity
                    queue={runQueue.runs}
                    onQueuedReview={(key) => void openRun(key)}
                    onSession={openConversation}
                    onProject={(id) => void openActivityProject(id)}
                    onTasks={(id) => void openActivityTask(id)}
                    onReview={(id) => void openActivityReview(id)}
                  />
                ) : page === "batch" ? (
                  <BatchPanel
                    onClose={() => setPage("main")}
                    showClose={false}
                    onOpenRun={(runId) => void openHistoryRun(runId, null)}
                    runs={runQueue.runs}
                    onOpenQueuedRun={(key) => void openRun(key)}
                    onNewReview={() => void handleNewRun()}
                  />
                ) : state.kind === "done" ? (
                  // A rendering defect in the finished-run view must not take
                  // down the whole app shell with it.
                  <ErrorBoundary key={state.runId} nested>
                    <ReportWorkspace
                      runId={state.runId}
                      markdown={state.markdown}
                      report={state.report}
                      extractedText={state.extractedText}
                      liveLog={logs.length > 0 ? { logs, usage } : null}
                      durationSecs={
                        selectedRun?.startedAt && selectedRun.finishedAt
                          ? (selectedRun.finishedAt - selectedRun.startedAt) /
                            1000
                          : null
                      }
                    />
                  </ErrorBoundary>
                ) : hasCurrentRun ? (
                  <ReviewRunView
                    resultError={resultError}
                    onRetryResult={() =>
                      selectedRun && retryResult(selectedRun.key)
                    }
                    run={selectedRun}
                    runs={runQueue.runs}
                    limit={runQueue.limit}
                    state={state}
                    plan={activeRunPlan}
                    stageHistory={stageHistory}
                    runStartedAt={runStartedAt}
                    passTimes={passTimes}
                    reviewRouting={reviewRouting}
                    logs={logs}
                    usage={usage}
                    onCancel={() =>
                      selectedRun && void cancelReview(selectedRun)
                    }
                    onNewReview={() => void handleNewRun()}
                    onResume={(runId) => void rerunReview(runId, true)}
                    onConnections={() =>
                      void router.navigate({
                        page: "settings",
                        section: "providers",
                      })
                    }
                    onOpenHistory={(runId) =>
                      void openHistoryRun(runId ?? "", null)
                    }
                  />
                ) : (
                  <RunSetupPanel
                    authorNote={authorNote}
                    onAuthorNoteChange={setAuthorNote}
                    authorNoteFocusKey={authorNoteFocusKey}
                    prefersLatex={runProfile?.editsProse}
                    matchWritingAvailable={matchWritingAvailable}
                    matchWriting={matchWriting}
                    onMatchWritingChange={setMatchWriting}
                    configVersion={configVersion}
                    configError={runConfigError}
                    configLoading={runConfigLoading}
                    dependenciesError={depsError}
                    dependencies={depsReport}
                    inputSlots={inputSlots}
                    extraInputs={setupInputs}
                    onExtraInput={(key, value) =>
                      setSetupInputs((old) => ({ ...old, [key]: value }))
                    }
                    inputMode={inputMode}
                    inputSelection={inputSelection}
                    launchError={launchError}
                    listenersReady={listenersReady}
                    localLlmActive={
                      depsReport?.deps.some(
                        (dependency) =>
                          dependency.name === "Local LLM server" &&
                          dependency.found,
                      ) ?? false
                    }
                    paperPath={paperPath}
                    preparingRun={preparingRun}
                    parallelOverrides={parallelOverrides}
                    parallelOverridesSeed={parallelOverridesSeed}
                    selectionKey={selectionKey}
                    runActivity={runActivity}
                    onConfigureWorkflow={(stageId) =>
                      void router.navigate({
                        page: "pipeline",
                        stageId,
                        fromSetup: true,
                      })
                    }
                    onStart={() => void handleStart()}
                    summary={reviewSummary}
                    onConnectModel={() => void openReviewSettings("providers")}
                    onLimits={() =>
                      void openReviewSettings("workflow", "workflow-execution")
                    }
                    focusSection={returnSection}
                    onFocusHandled={() => setReturnSection(null)}
                    onPaperPathChange={(path) => {
                      setPaperPath(path);
                      if (path) setRunConfigError(null);
                    }}
                    onInputSelectionChange={(selection) => {
                      setInputSelection(selection);
                      setPaperPath(selection?.paths[0] ?? null);
                      clearLaunchError();
                      if (selection) setRunConfigError(null);
                    }}
                    onPrivacyDetails={() => {
                      void openHelp("privacy");
                    }}
                    onParallelOverridesChange={setParallelOverrides}
                    onParallelOverridesSeed={setParallelOverridesSeed}
                    onProfileChange={handleProfileChange}
                    onRetryConfig={() => void loadRunSetup()}
                    onRetryDependencies={() => void checkDependencies()}
                  />
                )}
              </RouteBoundary>
            </ExampleReviewSurface>
          </ConsoleWorkspace>
        </main>
      </div>
    </div>
  );
  return (
    <ReviewSetupReads.Provider value={setupReads}>
      {shell}
    </ReviewSetupReads.Provider>
  );
}

/** The sidebar and the Workspace page are siblings joined by this slot; the
 * banner slot lets the Activity tray list notices waiting behind a banner. */
function App() {
  return (
    <ExampleReviewSurfaceProvider>
      <NavRailSlotProvider>
        <BannerSlotProvider>
          <AppShell />
        </BannerSlotProvider>
      </NavRailSlotProvider>
    </ExampleReviewSurfaceProvider>
  );
}

export default App;
