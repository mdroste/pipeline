import { useEffect, useRef, useState } from "react";
import { appEvents } from "../lib/appEvents";
import type { AppPage, RecentProject } from "../components/NavRail";

const REFRESH_PAGES: AppPage[] = ["home", "workspace", "project-index"];

export default function useRecentProjects(page: AppPage) {
  const [recentProjects, setRecentProjects] = useState<RecentProject[]>([]);
  const [projectsLoading, setProjectsLoading] = useState(true);
  const [projectsError, setProjectsError] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const loaded = useRef(false);
  useEffect(
    () =>
      appEvents.on("projects-changed", () => {
        loaded.current = false;
        setAttempt((n) => n + 1);
      }),
    [],
  );
  useEffect(() => {
    // The sidebar lists these on every page, so the first page always loads.
    if (loaded.current && !REFRESH_PAGES.includes(page)) return;
    loaded.current = true;
    let live = true;
    setProjectsLoading(true);
    void import("../lib/workbench/workspaceClient")
      .then(({ workspaceClient }) => workspaceClient.listWorkspaces(false))
      .then(({ workspaces }) => {
        if (live) {
          setProjectsError(false);
          setRecentProjects(
            [...workspaces]
              .filter((p) => !p.archivedAt)
              .sort((a, b) => b.updatedAt.localeCompare(a.updatedAt)),
          );
        }
      })
      .catch(() => {
        if (live) setProjectsError(true);
      })
      .finally(() => {
        if (live) setProjectsLoading(false);
      });
    return () => {
      live = false;
    };
  }, [page, attempt]);
  return {
    recentProjects,
    projectsLoading,
    projectsError,
    retryProjects: () => setAttempt((n) => n + 1),
  };
}
