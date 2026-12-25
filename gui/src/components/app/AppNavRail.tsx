// The sidebar as the app shell shows it: what each row reports, and where it
// leads.
import type { useAppController } from "../../hooks/useAppController";
import type { QueuedRun } from "../../lib/reviewTypes";
import { router } from "../../lib/router";
import NavRail from "../NavRail";
import type { useExampleReviewSurface } from "../get-started/ExampleReviewSurface";

export default function AppNavRail({
  app,
  exampleReviewSurface,
  unseenRuns,
  onCancelRun,
  onDismissRuns,
  onSearch,
  onNewConversation,
  onOpenConversation,
}: {
  app: ReturnType<typeof useAppController>;
  exampleReviewSurface: ReturnType<typeof useExampleReviewSurface>;
  /** Finished reviews not opened since they finished. */
  unseenRuns: ReadonlySet<string>;
  onCancelRun: (run: QueuedRun) => void;
  onDismissRuns: (key?: string) => void;
  onSearch: () => void;
  onNewConversation: () => void;
  onOpenConversation: (id: string) => void;
}) {
  const {
    page,
    handleNavigate,
    openWorkspaceProject,
    openWorkspace,
    createWorkspaceProject,
    newAutomation,
  } = app.navigation;
  const {
    setShowDeps,
    setDepsScope,
    systemReady,
    depsLoading,
    depsError,
    checkDependencies,
  } = app.setup;
  const { handleNewRun, openRun } = app.reviewLaunch;
  const {
    tasksAttention,
    workspaceActive,
    workspaceAttention,
    workspaceTurns,
    waitingSession,
  } = app.attention;
  const { navRailWidth, setNavRailWidth, navRailCollapsed } = app.appearance;
  const { recentProjects, projectsLoading } = app.projects;
  const { batchActive, runQueue, selectedRun } = app.reviewView;
  return (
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
      onCancelRun={onCancelRun}
      onDismissRuns={onDismissRuns}
      onSearch={onSearch}
      onNewConversation={onNewConversation}
      onNewProject={() => void createWorkspaceProject()}
      onNewAutomation={() => void newAutomation()}
      onOpenConversations={() =>
        waitingSession
          ? onOpenConversation(waitingSession)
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
      onOpenConversation={onOpenConversation}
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
  );
}
