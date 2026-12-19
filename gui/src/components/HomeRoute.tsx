// Home with its live sources: the review queue, the newest conversations, and
// each recent project's last opened item. Walkthroughs render HomePage
// directly with sample handlers, and show these same lists. Saved reviews are
// counted only when nothing else shows that this is a return visit.
import { useEffect, useMemo, useState } from "react";
import { preloadSetupWhenIdle } from "./reviewPreload";
import HomePage from "./HomePage";
import type { AppPage, RecentProject } from "./NavRail";
import { useExampleReviewSurface } from "./get-started/ExampleReviewSurface";
import useConversationIndex from "../hooks/useConversationIndex";
import {
  HOME_CONVERSATIONS,
  pickUpEntries,
  workRoute,
  type PickUpEntry,
} from "../lib/homePickUp";
import { recentWork } from "../lib/project-overview/continuation";
import { reviewHistoryClient } from "../lib/reviewHistoryClient";
import type { QueuedRun } from "../lib/reviewTypes";
import { router } from "../lib/router";

export default function HomeRoute({
  runs,
  seenRuns,
  batchActive,
  projects,
  projectsLoading,
  onOpenRun,
  onOpenConversation,
  onNavigate,
  ...actions
}: {
  runs: QueuedRun[];
  seenRuns: ReadonlySet<string>;
  batchActive: boolean;
  projects: RecentProject[];
  projectsLoading: boolean;
  projectsError?: boolean;
  retryProjects?: () => void;
  onOpenRun: (key: string) => void;
  onOpenConversation: (sessionId: string) => void;
  onNavigate: (page: AppPage) => void;
  onNewProject: () => void;
  onOpenProject: (projectId: string) => void;
  onNewReview: () => void;
  onNewConversation?: () => void;
  onNewAutomation?: () => void;
  setupNeeded?: boolean;
  onSetUp?: () => void;
  onExampleReview?: () => void;
  onExampleProject?: () => void;
}) {
  useEffect(preloadSetupWhenIdle, []);
  const { conversations, loading } = useConversationIndex({
    limit: HOME_CONVERSATIONS,
  });
  // Wait for conversations so the list does not reorder as they arrive.
  const pickUp = useMemo(
    () =>
      loading
        ? []
        : pickUpEntries({
            runs,
            seenRuns,
            batchActive,
            conversations,
            projects,
            recentWork,
          }),
    [loading, runs, seenRuns, batchActive, conversations, projects],
  );
  // Only a researcher with no projects, conversations, or live reviews may be
  // new; the saved review list then decides whether onboarding still shows.
  const maybeNew =
    !loading &&
    !projectsLoading &&
    !actions.projectsError &&
    projects.length === 0 &&
    pickUp.length === 0;
  // Unknown until counted, so onboarding never flashes for a returning
  // researcher whose only work is saved reviews.
  const [savedReviews, setSavedReviews] = useState<boolean | null>(null);
  useEffect(() => {
    if (!maybeNew) return;
    let current = true;
    reviewHistoryClient
      .list()
      .then((saved) => current && setSavedReviews(saved.length > 0))
      // Onboarding is optional; a failed count keeps it showing.
      .catch(() => current && setSavedReviews(false));
    return () => {
      current = false;
    };
  }, [maybeNew]);
  const setHome = useExampleReviewSurface()?.setHome;
  useEffect(() => {
    setHome?.({ projects, projectsLoading, pickUp, open: true });
  }, [setHome, projects, projectsLoading, pickUp]);
  // A walkthrough opened from another page still shows the last lists.
  useEffect(
    () => () => setHome?.((home) => home && { ...home, open: false }),
    [setHome],
  );
  const open = ({ target }: PickUpEntry) => {
    switch (target.kind) {
      case "run":
        return onOpenRun(target.key);
      case "batch":
        return onNavigate("batch");
      case "conversation":
        return onOpenConversation(target.sessionId);
      case "work":
        return void router.navigate(workRoute(target.projectId, target.work));
    }
  };
  return (
    <HomePage
      {...actions}
      onOpenFolder={async (projectId) =>
        router.navigate({
          page: "workspace",
          surface: "project",
          projectId,
          destination: "files",
        })
      }
      projects={projects}
      projectsLoading={projectsLoading}
      pickUp={pickUp}
      hasSavedReviews={loading || savedReviews !== false}
      onPickUp={open}
      onNavigate={onNavigate}
    />
  );
}
