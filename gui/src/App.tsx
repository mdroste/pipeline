import { useAppAppearance } from "./hooks/useAppAppearance";
import { useAppNotifications } from "./hooks/useAppNotifications";
import { useAppController } from "./hooks/useAppController";
import ProviderLimitBanner from "./components/ProviderLimitBanner";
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
import UpdateBanner from "./components/UpdateBanner";
import WorkspaceBackgroundTurnNotice from "./components/WorkspaceBackgroundTurnNotice";
import DropboxSyncNotice from "./components/sync/DropboxSyncNotice";
import NavRail from "./components/NavRail";
import WindowTitleBar from "./components/WindowTitleBar";
import { NavRailSlotProvider } from "./components/nav-rail/navRailSlot";
import ErrorBoundary from "./components/ErrorBoundary";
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
import ReportIssueLink from "./components/ReportIssueLink";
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
  AboutPage,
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

const RunPreview = lazy(() => import("./components/RunPreview"));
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
    openAutomations,
    newAutomation,
    taskEntryRequest,
    setTasksDirty,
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
    runPreview,
    backFromPreview,
    launchError,
    launchRetry,
    clearLaunchError,
    startPreparedLaunch,
    editPreviewAuthorNote,
    handleNewRun,
    preparingRun,
    handleGenerate,
    handleWorkspaceReviewHandoff,
    openRun,
    rerunReview,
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
    navRailToggleRef,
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
  useAppNotifications(runQueue.runs);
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
  useEffect(() => {
    const shortcut = (event: KeyboardEvent) => {
      // Shift+Mod+K is the editor's delete-line, and a handled key is not ours.
      if (
        !(event.metaKey || event.ctrlKey) ||
        event.altKey ||
        event.shiftKey ||
        event.defaultPrevented ||
        event.key.toLowerCase() !== "k"
      )
        return;
      // Another modal owns its keyboard.
      if (
        !searchOpen &&
        document.querySelector('[aria-modal="true"], dialog[open]')
      )
        return;
      event.preventDefault();
      setSearchKind("All types");
      setSearchOpen((open) => !open);
    };
    window.addEventListener("keydown", shortcut);
    return () => window.removeEventListener("keydown", shortcut);
  }, [searchOpen]);
  // Every destination shares the content scroller below, so open each new
  // page, review, or saved run at the top. A layout effect runs before pages'
  // passive effects, so a page that restores its own offset still wins.
  const contentRef = useRef<HTMLDivElement>(null);
  const routeRunKey = route.page === "main" ? (route.runKey ?? null) : null;
  useLayoutEffect(() => {
    if (contentRef.current) contentRef.current.scrollTop = 0;
  }, [page, routeRunKey, historyRunId]);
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
  const runSlotsFull =
    runActivity.running + runActivity.queued >= runActivity.limit;
  const cancelReview = async (run: QueuedRun) => {
    if (
      run.status === "running" &&
      !(await confirmDialog(
        `Cancel the review of ${run.label}? Completed steps stay in Review history and can be resumed.`,
        {
          title: "Cancel review?",
          confirmLabel: "Cancel review",
          cancelLabel: "Keep running",
          destructive: true,
        },
      ))
    )
      return;
    await cancelRun(run.key).catch((error: unknown) =>
      notify(
        `The review could not be cancelled: ${workbenchErrorMessage(error)}`,
      ),
    );
  };
  const dismissReviews = (key?: string) => {
    void dismissRuns(key).catch((error: unknown) =>
      notify(`The list could not be updated: ${workbenchErrorMessage(error)}`),
    );
  };
  // A listed conversation can be gone by the time it is clicked.
  const openConversation = (id: string, messageId?: string) => {
    void openWorkspaceSession(id, messageId).catch((error: unknown) => {
      notify(
        `The conversation could not be opened: ${workbenchErrorMessage(error)}`,
      );
      appEvents.emit("conversations-changed", {});
    });
  };
  const newConversation = () => {
    void startConversation().catch((error: unknown) =>
      notify(
        `The conversation could not be started: ${workbenchErrorMessage(error)}`,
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
      className="relative flex h-screen flex-col overflow-clip bg-gray-50 dark:bg-surface"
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

      {runPreview && (
        <Suspense fallback={null}>
          <RunPreview
            authorNote={runPreview.snapshot.authorNote}
            matchWriting={
              runPreview.snapshot.matchWriting === true &&
              runPreview.plan.matchWritingAvailable === true
            }
            busy={preparingRun}
            onEditAuthorNote={preparingRun ? undefined : editPreviewAuthorNote}
            extraInputs={runPreview.extraInputs}
            plan={runPreview.plan}
            config={runPreview.config}
            inputPath={runPreview.snapshot.paperPath}
            batchCount={runPreview.batchDocuments?.length ?? 1}
            batchDocuments={runPreview.batchDocuments}
            queued={runSlotsFull}
            onCancel={backFromPreview}
            onRun={() => void startPreparedLaunch()}
          />
        </Suspense>
      )}

      {/* Invisible window-wide drag strip along the very top edge (macOS).
          Only 6px tall, so it clears the controls in top bars and banners;
          those bars' backgrounds drag the window as well ("deep" regions,
          where buttons and other controls still take their own clicks). */}
      {isMac && (
        <div
          data-tauri-drag-region
          className="fixed inset-x-0 top-0 z-30 h-1.5"
        />
      )}
      {isWindows && <WindowControls />}

      <WindowTitleBar
        collapsed={navRailCollapsed}
        isMac={isMac}
        isWindows={isWindows}
        onToggleSidebar={toggleNavRail}
        toggleRef={navRailToggleRef}
      />

      {closeProtectionUnavailable && (
        <div
          role="alert"
          data-tauri-drag-region={isMac || isWindows ? "deep" : undefined}
          className={`flex shrink-0 items-center gap-3 border-b border-amber-300 bg-amber-50 py-2 pl-5 text-xs text-amber-900
                     dark:border-amber-800 dark:bg-amber-950/60 dark:text-amber-200 ${isWindows ? "pr-[150px]" : "pr-5"}`}
        >
          <span className="flex-1">
            Pipeline cannot warn you about unsaved changes when you quit. Save
            your review designs and settings first.
            <ReportIssueLink />
          </span>
          <button
            type="button"
            onClick={() => setCloseProtectionUnavailable(false)}
            className="rounded px-2 py-1 font-medium hover:bg-amber-100 dark:hover:bg-amber-900"
          >
            Dismiss
          </button>
        </div>
      )}

      <div className="flex min-h-0 flex-1">
        <NavRail
          collapsed={navRailCollapsed}
          onActivity={() => void handleNavigate("activity")}
          tasksAttention={tasksAttention}
          activePage={exampleReviewSurface?.page ?? page}
          transientNavigation={!!exampleReviewSurface?.page}
          transientProjectNavigation={exampleReviewSurface?.projectNavigation}
          hasCurrentRun={hasCurrentRun}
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
          onOpenAutomationView={(view) => void openAutomations(view)}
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
          <DropboxSyncNotice />
          <UpdateBanner
            confirmRestart={() => {
              const unsaved = navigation.unsavedRef.current;
              return confirmUpdateRestart(
                {
                  unsavedChanges:
                    unsaved.workflowDirty ||
                    unsaved.settingsDirty ||
                    unsaved.projectsDirty ||
                    unsaved.tasksDirty,
                  reviews: isRunning,
                  conversations: workspaceActive,
                },
                confirmDialog,
              );
            }}
          />
          {/* The Workspace page shows its own notice and the approval itself. */}
          {page !== "workspace" && workspaceAttention && (
            <div className="px-4 pt-3">
              <WorkspaceBackgroundTurnNotice
                title={
                  workspaceTurns.find(
                    (turn) => turn.sessionId === waitingSession,
                  )?.title ?? null
                }
                waiting={1}
                onOpen={() =>
                  waitingSession
                    ? openConversation(waitingSession)
                    : void openWorkspace("chat")
                }
              />
            </div>
          )}
          {page === "main" && providerLimitNotices.length > 0 && (
            <ProviderLimitBanner
              notices={providerLimitNotices}
              onOpenSettings={() =>
                void router.navigate({
                  page: "settings",
                  section: "providers",
                  targetId: "usage-limit-fallback",
                })
              }
            />
          )}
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
              <Suspense
                fallback={
                  <div className="flex items-center justify-center h-full text-gray-400">
                    <div className="animate-spin w-6 h-6 border-2 border-gray-300 border-t-gray-600 rounded-full" />
                  </div>
                }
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
                    onNavigate={(next) => void handleNavigate(next)}
                    onSetUp={() => openGetStarted("setup")}
                    onExampleReview={() => openGetStarted("example")}
                    onExampleProject={() => openGetStarted("project-example")}
                  />
                ) : page === "dashboard" ? (
                  <DashboardPage onConversation={openConversation} />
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
                  <AboutPage
                    onClose={() => setPage("main")}
                    showBack={false}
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
                    asPage
                    onClose={() => setPage("home")}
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
                    onGenerate={handleGenerate}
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
              </Suspense>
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

/** The sidebar and the Workspace page are siblings joined by this slot. */
function App() {
  return (
    <ExampleReviewSurfaceProvider>
      <NavRailSlotProvider>
        <AppShell />
      </NavRailSlotProvider>
    </ExampleReviewSurfaceProvider>
  );
}

export default App;
