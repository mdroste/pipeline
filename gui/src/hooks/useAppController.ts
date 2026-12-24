import { useEffect, useMemo, useState } from "react";
import { notify } from "../components/DialogService";
import { NAV_RAIL_WIDTH } from "../components/NavRail";
import { appClient } from "../lib/appClient";
import { latestBatch } from "../lib/reviewBatch";
import { EMPTY_USAGE } from "../lib/runViews";
import { router } from "../lib/router";
import type { PipelineState } from "../lib/reviewRuntimeTypes";
import { usePipeline } from "./usePipeline";
import useNavRailCollapse from "./useNavRailCollapse";
import usePersistentPanelWidth from "./usePersistentPanelWidth";
import useRecentProjects from "./useRecentProjects";
import { useAppAttention } from "./app/useAppAttention";
import {
  useAppNavigation,
  useAppRouteCommits,
  useRememberAppPage,
} from "./app/useAppNavigation";
import { useNativeCloseProtection } from "./app/useNativeCloseProtection";
import { useAppTheme } from "./app/useAppTheme";
import { useBatchActivity } from "./app/useBatchActivity";
import {
  useReviewSetup,
  useReviewSetupLifecycle,
  useReviewDependencyWarning,
} from "./app/useReviewSetup";
import { useReviewLaunch } from "./app/useReviewLaunch";

const IDLE: PipelineState = { kind: "idle" };

export function useAppController() {
  const navigation = useAppNavigation();
  const { route, page } = navigation;
  const attention = useAppAttention(page);
  // The review on screen: `main` with a run key is one queued, running, or
  // finished review; without one it is the new-review setup.
  const selectedRunKey = route.page === "main" ? (route.runKey ?? null) : null;

  const {
    queue: runQueue,
    views: runViews,
    listenersReady,
    setupError: runEventsError,
    enqueue,
    enqueueBatch,
    enqueueRerun,
    cancel: cancelRun,
    dismiss: dismissRuns,
    retryResult,
  } = usePipeline(selectedRunKey);
  const setup = useReviewSetup();
  const selectedRun =
    runQueue.runs.find((run) => run.key === selectedRunKey) ?? null;
  const selectedView = selectedRunKey ? runViews[selectedRunKey] : undefined;
  const state = selectedView?.state ?? IDLE;
  // Finished reviews the user has not opened since they finished.
  const [seenRuns, setSeenRuns] = useState<ReadonlySet<string>>(new Set());
  useEffect(() => {
    if (!selectedRun || seenRuns.has(selectedRun.key)) return;
    if (["done", "failed", "cancelled"].includes(selectedRun.status))
      setSeenRuns((seen) => new Set(seen).add(selectedRun.key));
  }, [selectedRun, seenRuns]);
  const projects = useRecentProjects(page);
  useRememberAppPage(page);
  const [navRailWidth, setNavRailWidth] = usePersistentPanelWidth(
    "pipeline.ui.navRailWidth",
    NAV_RAIL_WIDTH.default,
    NAV_RAIL_WIDTH.min,
    NAV_RAIL_WIDTH.max,
  );
  const navRail = useNavRailCollapse();
  // Release smoke tests set a private environment variable and wait for this
  // IPC round trip. Normal app launches take the no-op path in Rust.
  useEffect(() => {
    appClient.markSmokeReady().catch((error) => {
      console.warn("Startup readiness signal failed:", error);
    });
  }, []);

  const legacyBatchActive = useBatchActivity();
  // A batch from New review is a set of queued reviews; Reviews lists Batch
  // reviews while any of them is still in the activity list.
  const batchActive = useMemo(() => {
    if (legacyBatchActive) return true;
    const batch = latestBatch();
    return (
      batch !== null &&
      runQueue.runs.some((run) => batch.keys.includes(run.key))
    );
  }, [legacyBatchActive, runQueue.runs]);
  const theme = useAppTheme();
  useAppRouteCommits(
    navigation,
    setup.checkDependencies,
    attention.setTasksAttention,
  );
  useReviewSetupLifecycle(setup, runEventsError);
  const activeRuns = runQueue.runs.filter(
    (run) => run.status === "queued" || run.status === "running",
  );
  const runningReviews = activeRuns.filter(
    (run) => run.status === "running",
  ).length;
  const isRunning = activeRuns.length > 0 || legacyBatchActive;
  const hasCurrentRun = selectedRunKey !== null;
  const reviewLaunch = useReviewLaunch(
    setup,
    { enqueue, enqueueBatch, enqueueRerun },
    navigation,
  );
  /** What quitting, or a restart for an update, would interrupt now. */
  const currentWork = () => ({
    unsavedChanges: Object.values(navigation.unsavedRef.current).some(Boolean),
    reviewDraft: reviewLaunch.hasUnstartedReview(),
    reviews: runningReviews > 0 || legacyBatchActive,
    waitingReviews: activeRuns.length - runningReviews,
    conversations: attention.workspaceActive,
  });
  const closeProtection = useNativeCloseProtection(currentWork);
  const closePipeline = async () => {
    if (!(await router.navigate({ page: "main" }))) return;
    navigation.setWorkflowDirty(false);
    setup.setConfigVersion((version) => version + 1);
  };

  useEffect(() => {
    const notice = attention.researchNotice;
    if (!notice) return;
    const announce = (project: string) =>
      notify(`Something you’re tracking in ${project} has changed.`, "info", {
        label: "View changes",
        run: () =>
          void router.navigate({
            page: "workspace",
            projectId: notice.workspaceId,
            surface: "project",
            // Scheduled checks have no view of their own any more.
            destination: "overview",
          }),
      });
    void import("../lib/workbench/workspaceClient")
      .then(({ workspaceClient }) =>
        workspaceClient.getWorkspace(notice.workspaceId),
      )
      .then(
        (workspace) => announce(workspace.name),
        () => announce("one of your projects"),
      );
  }, [attention.researchNotice]);

  const openActivityReview = async (id: string) => {
    const queued = runQueue.runs.find(
      (run) => run.runId === id && run.resultAvailable,
    );
    if (queued) await router.navigate({ page: "main", runKey: queued.key });
    else await navigation.openHistoryRun(id, null);
  };

  useReviewDependencyWarning(setup, page);
  return {
    navigation,
    setup,
    reviewLaunch,
    attention,
    appearance: {
      ...theme,
      ...closeProtection,
      navRailWidth,
      setNavRailWidth,
      navRailCollapsed: navRail.collapsed,
      toggleNavRail: navRail.toggle,
    },
    projects,
    currentWork,
    closePipeline,
    openActivityReview,
    reviewView: {
      state,
      runQueue,
      selectedRun,
      resultError: selectedView?.resultError ?? null,
      retryResult,
      seenRuns,
      runningReviews,
      hasCurrentRun,
      isRunning,
      listenersReady,
      batchActive,
      dismissRuns,
      cancelRun,
      providerLimitNotices: selectedView?.providerLimitNotices ?? [],
      activeRunPlan: selectedRun?.plan ?? null,
      stageHistory: selectedView?.stageHistory ?? [],
      runStartedAt: selectedView?.runStartedAt ?? null,
      passTimes: selectedView?.passTimes ?? {},
      reviewRouting: selectedView?.reviewRouting ?? null,
      logs: selectedView?.logs ?? [],
      usage: selectedView?.usage ?? EMPTY_USAGE,
    },
  };
}
