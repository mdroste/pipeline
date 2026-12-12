import { useCallback, useEffect, useRef, useState } from "react";
import { reviewHistoryClient } from "../lib/reviewHistoryClient";
import { taskClient } from "../lib/taskClient";
import { workspaceClient } from "../lib/workbench/workspaceClient";
import type { Workspace } from "../lib/workbench/sessionTypes";
import type { RunSummary } from "../lib/reviewTypes";
import type { TaskSummary } from "../lib/taskTypes";
type Source = "Projects" | "Reviews" | "Automations";
type SearchTask = TaskSummary & { projectId?: string | null };
interface LoadedTasks {
  attempt: number;
  tasks: SearchTask[];
  notices: string[];
  /** Offset of the first page not read yet. */
  next: number;
  more: boolean;
}
export default function useSearchSources() {
  const [projects, setProjects] = useState<Workspace[]>([]);
  const [runs, setRuns] = useState<RunSummary[]>([]);
  const [tasks, setTasks] = useState<SearchTask[]>([]);
  const [taskNotices, setTaskNotices] = useState<string[]>([]);
  const [taskLimit, setTaskLimit] = useState(50);
  const [moreTasks, setMoreTasks] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const [states, setStates] = useState<
    Record<Source, "loading" | "ready" | "error">
  >({ Projects: "loading", Reviews: "loading", Automations: "loading" });
  const read = useCallback(
    async (
      source: Source,
      live: () => boolean,
      action: () => Promise<void>,
    ) => {
      try {
        await action();
        if (live()) setStates((s) => ({ ...s, [source]: "ready" }));
      } catch {
        if (live()) setStates((s) => ({ ...s, [source]: "error" }));
      }
    },
    [],
  );
  useEffect(() => {
    let live = true;
    setStates((s) => ({ ...s, Projects: "loading", Reviews: "loading" }));
    void read(
      "Projects",
      () => live,
      async () => {
        const { workspaces } = await workspaceClient.listWorkspaces(false);
        if (live)
          setProjects(
            [...workspaces].sort((a, b) =>
              b.updatedAt.localeCompare(a.updatedAt),
            ),
          );
      },
    );
    void read(
      "Reviews",
      () => live,
      async () => {
        const value = await reviewHistoryClient.list();
        if (live) setRuns(value);
      },
    );
    return () => {
      live = false;
    };
  }, [attempt, read]);
  // Showing more automations reads only the pages and details not yet loaded.
  const loadedTasks = useRef<LoadedTasks | null>(null);
  useEffect(() => {
    let live = true;
    const kept =
      loadedTasks.current?.attempt === attempt
        ? loadedTasks.current
        : { attempt, tasks: [], notices: [], next: 0, more: true };
    setStates((s) => ({ ...s, Automations: "loading" }));
    void read(
      "Automations",
      () => live,
      async () => {
        const known = new Set(kept.tasks.map((task) => task.id));
        const fresh: SearchTask[] = [];
        let { next, more } = kept;
        while (live && more && next < taskLimit) {
          // The session view without a session filter includes active and finished runs.
          const page = await taskClient.list("session", null, next, true);
          for (const task of page.slice(0, 50))
            if (!known.has(task.id)) {
              known.add(task.id);
              fresh.push(task);
            }
          more = page.length > 50;
          next += 50;
        }
        if (!live) return;
        setTasks([...kept.tasks, ...fresh]);
        setMoreTasks(more);
        setTaskNotices(kept.notices);
        const pending = fresh.filter((task) => !task.projectScope);
        const notices: string[] = [];
        const scopes = new Map<string, string | null>();
        const worker = async () => {
          while (live && pending.length) {
            const task = pending.shift()!;
            try {
              const detail = await taskClient.get(task.id);
              if (!live) return;
              scopes.set(task.id, detail.scope.workspaceId);
            } catch {
              if (live)
                notices.push(
                  `${task.name}: project association unavailable. This automation appears only under All projects until retried.`,
                );
            }
          }
        };
        await Promise.all([worker(), worker(), worker()]);
        if (!live) return;
        const loaded: LoadedTasks = {
          attempt,
          tasks: [
            ...kept.tasks,
            ...fresh.map((task) => ({
              ...task,
              projectId: task.projectScope
                ? task.projectScope.workspaceId
                : scopes.get(task.id),
            })),
          ],
          notices: [...kept.notices, ...notices],
          next,
          more,
        };
        loadedTasks.current = loaded;
        setTasks(loaded.tasks);
        setTaskNotices(loaded.notices);
      },
    );
    return () => {
      live = false;
    };
  }, [attempt, taskLimit, read]);
  return {
    projects,
    runs,
    tasks,
    taskNotices,
    moreTasks,
    loadMoreTasks: () => setTaskLimit((n) => n + 50),
    states,
    retry: () => setAttempt((n) => n + 1),
  };
}
