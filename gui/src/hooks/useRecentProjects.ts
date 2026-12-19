import { useEffect, useRef, useState } from "react";
import { appEvents } from "../lib/appEvents";
import type { AppPage, RecentProject } from "../components/NavRail";

const REFRESH_PAGES: AppPage[] = ["home", "workspace", "project-index"];

// The sidebar lists recent projects on every page. The first page always
// loads them, and the project pages refresh them. A page change never cancels
// a load in flight: only a newer load or unmounting does. The list counts as
// loaded only after a load succeeds, so a failed or superseded first load is
// retried on the next page change.
export default function useRecentProjects(page: AppPage) {
  const [recentProjects, setRecentProjects] = useState<RecentProject[]>([]);
  const [projectsLoading, setProjectsLoading] = useState(true);
  const [projectsError, setProjectsError] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const loaded = useRef(false);
  const inFlight = useRef(false);
  const latest = useRef(0);
  const lastAttempt = useRef(-1);
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  useEffect(
    () =>
      appEvents.on("projects-changed", () => {
        loaded.current = false;
        setAttempt((n) => n + 1);
      }),
    [],
  );
  useEffect(() => {
    const requested = attempt !== lastAttempt.current;
    if (
      !requested &&
      !REFRESH_PAGES.includes(page) &&
      (loaded.current || inFlight.current)
    )
      return;
    lastAttempt.current = attempt;
    const request = ++latest.current;
    const current = () => mounted.current && request === latest.current;
    inFlight.current = true;
    setProjectsLoading(true);
    void import("../lib/workbench/workspaceClient")
      .then(({ workspaceClient }) => workspaceClient.listWorkspaces(false))
      .then(({ workspaces }) => {
        if (!current()) return;
        loaded.current = true;
        setProjectsError(false);
        setRecentProjects(
          [...workspaces]
            .filter((p) => !p.archivedAt)
            .sort((a, b) => b.updatedAt.localeCompare(a.updatedAt)),
        );
      })
      .catch(() => {
        if (current()) setProjectsError(true);
      })
      .finally(() => {
        if (!current()) return;
        inFlight.current = false;
        setProjectsLoading(false);
      });
  }, [page, attempt]);
  return {
    recentProjects,
    projectsLoading,
    projectsError,
    retryProjects: () => setAttempt((n) => n + 1),
  };
}
