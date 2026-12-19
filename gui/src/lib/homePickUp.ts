// Home's "Pick up where you left off": reviews that are live or finished but
// unread, the newest conversations, and the last item opened in each recent
// project. Every entry comes from an existing record; Home keeps no list of
// its own.
import type { AppRoute } from "./router";
import type { RecentWork } from "./project-overview/continuation";
import type { QueuedRun } from "./reviewTypes";
import { formatAgo, stageWord } from "./reviewRuns";

export type PickUpTarget =
  | { kind: "run"; key: string }
  | { kind: "batch" }
  | { kind: "conversation"; sessionId: string }
  | { kind: "work"; projectId: string; work: RecentWork };

export interface PickUpEntry {
  id: string;
  title: string;
  /** One quiet line: the project, or where a review stands. */
  detail: string;
  /** A running or queued review shows its state instead of a time. */
  live: "running" | "queued" | null;
  /** When the item last changed (ISO); null while live. */
  at: string | null;
  /** The detail reports a problem, such as a failed review. */
  warning: boolean;
  target: PickUpTarget;
}

export interface PickUpSources {
  runs: readonly QueuedRun[];
  seenRuns: ReadonlySet<string>;
  batchActive: boolean;
  conversations: ReadonlyArray<{
    session: { id: string; title: string; updatedAt: string };
    projectName: string | null;
  }>;
  projects: ReadonlyArray<{ id: string; name: string }>;
  recentWork: (projectId: string) => RecentWork[];
}

/** Rows shown when nothing is live; live reviews are never cut. */
export const PICK_UP_LIMIT = 5;
export const HOME_CONVERSATIONS = 3;
const PROJECTS = 6;

const time = (at: string | null) => {
  const ms = at ? Date.parse(at) : Number.NaN;
  return Number.isNaN(ms) ? 0 : ms;
};

export function pickUpEntries(
  sources: PickUpSources,
  limit = PICK_UP_LIMIT,
): PickUpEntry[] {
  const live: PickUpEntry[] = [];
  if (sources.batchActive)
    live.push({
      id: "batch",
      title: "Batch review",
      detail: "Reviewing several documents",
      live: "running",
      at: null,
      warning: false,
      target: { kind: "batch" },
    });
  const running = sources.runs.filter((run) => run.status === "running");
  const queued = sources.runs.filter((run) => run.status === "queued");
  for (const run of [...running, ...queued])
    live.push({
      id: `run:${run.key}`,
      title: run.label,
      detail:
        run.status === "running"
          ? stageWord(run.stage)
          : run.waiting
            ? "Waiting for another review or the Full Parser"
            : "Waiting to start",
      live: run.status === "running" ? "running" : "queued",
      at: null,
      warning: false,
      target: { kind: "run", key: run.key },
    });

  const past: PickUpEntry[] = [];
  for (const run of sources.runs) {
    if (run.status !== "done" && run.status !== "failed") continue;
    if (sources.seenRuns.has(run.key)) continue;
    past.push({
      id: `run:${run.key}`,
      title: run.label,
      detail:
        run.status === "failed"
          ? "Review failed"
          : run.partial
            ? "Partial result"
            : "Report ready",
      live: null,
      at:
        run.finishedAt === null ? null : new Date(run.finishedAt).toISOString(),
      warning: run.status === "failed" || run.partial,
      target: { kind: "run", key: run.key },
    });
  }
  for (const { session, projectName } of sources.conversations.slice(
    0,
    HOME_CONVERSATIONS,
  ))
    past.push({
      id: `conversation:${session.id}`,
      title: session.title,
      detail: projectName ?? "Not in a project",
      live: null,
      at: session.updatedAt,
      warning: false,
      target: { kind: "conversation", sessionId: session.id },
    });
  for (const project of sources.projects.slice(0, PROJECTS)) {
    const work = sources.recentWork(project.id)[0];
    if (!work) continue;
    past.push({
      id: `work:${project.id}:${work.id}`,
      title: work.title,
      detail: project.name,
      live: null,
      at: work.at,
      warning: false,
      target: { kind: "work", projectId: project.id, work },
    });
  }
  past.sort((a, b) => time(b.at) - time(a.at));
  return [...live, ...past].slice(0, Math.max(limit, live.length));
}

/** "just now" or "3h ago" within a day, then "Sep 18" (with the year when it differs). */
export function pickUpTime(at: string, now = Date.now()): string {
  const ms = Date.parse(at);
  if (Number.isNaN(ms)) return "";
  if (now - ms < 86_400_000) return formatAgo(now - ms);
  const date = new Date(ms);
  return date.toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
    ...(date.getFullYear() !== new Date(now).getFullYear()
      ? { year: "numeric" }
      : {}),
  });
}

/** Where a project's remembered item reopens: a document version, a file
 * position, or the view it was in. */
export function workRoute(projectId: string, work: RecentWork): AppRoute {
  const base = { page: "workspace", projectId, surface: "project" } as const;
  if (work.revisionId)
    return { ...base, destination: "documents", revisionId: work.revisionId };
  if (work.location)
    return {
      ...base,
      destination: "files",
      file: work.location.path,
      ...(work.location.page !== undefined
        ? { filePage: work.location.page }
        : {}),
      ...(work.location.line !== undefined
        ? { fileLine: work.location.line }
        : {}),
    };
  return { ...base, destination: work.tab };
}
