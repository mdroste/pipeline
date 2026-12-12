import { useEffect, useRef, useState, type ReactNode } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  programClient,
  type ResearchActivity as Activity,
} from "../lib/programClient";
import { reviewHistoryClient } from "../lib/reviewHistoryClient";
import { taskClient } from "../lib/taskClient";
import type { TaskSummary } from "../lib/taskTypes";
import { runtimeClient } from "../lib/workbench/runtimeClient";
import { workspaceClient } from "../lib/workbench/workspaceClient";
import { workbenchErrorMessage } from "../lib/workbenchError";
import { workStatus, type WorkGroup } from "../lib/workStatus";
import type { RunSummary } from "../lib/reviewTypes";
import PageHeader from "../ui/PageHeader";
import PaneHeader from "../ui/PaneHeader";
import WorkStatus from "../ui/WorkStatus";
import Button from "../ui/Button";
import WorkspaceMenu from "./WorkspaceMenu";
import { MenuGroups, MenuItem } from "../ui/Menu";
import { ContextMenu, useContextMenu } from "../ui/ContextMenu";
import ReportIssueLink from "./ReportIssueLink";

const QUEUE_REFRESH_MS = 1000;

interface ActivityRow {
  id: string;
  title: string;
  kind: string;
  state: string;
  project?: string;
  reason?: string;
  updated?: number;
  open: () => void;
  stop?: () => Promise<void>;
  details?: ReactNode;
}
const groups: { key: WorkGroup; label: string }[] = [
  { key: "attention", label: "Needs attention" },
  { key: "running", label: "Running" },
  { key: "waiting", label: "Scheduled / paused" },
  { key: "finished", label: "Recently finished" },
];

/** The one action list for an activity row: its ⋯ menu and its right-click
 * menu show these items, in this order. */
function ActivityMenuItems({
  item,
  stopping,
  onStop,
}: {
  item: ActivityRow;
  stopping: boolean;
  onStop: (item: ActivityRow) => void;
}) {
  return (
    <MenuGroups
      groups={[
        [<MenuItem onSelect={item.open}>Open</MenuItem>],
        [
          item.stop && (
            <MenuItem danger disabled={stopping} onSelect={() => onStop(item)}>
              {stopping ? "Stopping…" : "Stop turn"}
            </MenuItem>
          ),
        ],
      ]}
    />
  );
}

export default function ResearchActivity({
  onClose,
  onSession,
  onProject,
  onTasks,
  onReview,
  asPage = false,
}: {
  onClose: () => void;
  onSession: (id: string) => void;
  onProject: (id: string) => void;
  onTasks: (id: string) => void;
  onReview: (id: string) => void;
  asPage?: boolean;
}) {
  const [activity, setActivity] = useState<Activity | null>(null);
  const [tasks, setTasks] = useState<TaskSummary[]>([]);
  const [reviews, setReviews] = useState<RunSummary[]>([]);
  const [projects, setProjects] = useState<Record<string, string>>({});
  const [loading, setLoading] = useState(true);
  const [reviewsLoading, setReviewsLoading] = useState(true);
  const [error, setError] = useState("");
  const [reviewError, setReviewError] = useState("");
  const [actionError, setActionError] = useState("");
  const [stopping, setStopping] = useState<string | null>(null);
  const menu = useContextMenu<ActivityRow>();
  const stopTurn = (item: ActivityRow) => {
    if (!item.stop) return;
    setStopping(item.id);
    setActionError("");
    void item
      .stop()
      .catch((e) => setActionError(workbenchErrorMessage(e)))
      .finally(() => setStopping(null));
  };
  const refresh = async () => {
    const [a, t] = await Promise.allSettled([
      programClient.activity(),
      taskClient.list(),
    ]);
    if (a.status === "fulfilled") setActivity(a.value);
    if (t.status === "fulfilled") setTasks(t.value);
    setError(
      [a, t]
        .flatMap((result, i) =>
          result.status === "rejected"
            ? [
                `${i ? "Automations" : "Conversations and jobs"}: ${workbenchErrorMessage(result.reason)}`,
              ]
            : [],
        )
        .join(" · "),
    );
    setLoading(false);
  };
  // Listing reviews reads every run's manifest, so one read runs at a time
  // and requests made meanwhile share a single follow-up read.
  const reviewRead = useRef({ running: false, again: false });
  const refreshReviews = () => {
    const read = reviewRead.current;
    if (read.running) {
      read.again = true;
      return;
    }
    read.running = true;
    void reviewHistoryClient
      .list()
      .then((next) => {
        setReviews(next);
        setReviewError("");
      })
      .catch((e) => setReviewError(`Reviews: ${workbenchErrorMessage(e)}`))
      .finally(() => {
        setReviewsLoading(false);
        read.running = false;
        if (read.again) {
          read.again = false;
          refreshReviews();
        }
      });
  };
  useEffect(() => {
    void refresh();
    refreshReviews();
    void workspaceClient
      .listWorkspaces()
      .then(({ workspaces }) =>
        setProjects(Object.fromEntries(workspaces.map((p) => [p.id, p.name]))),
      )
      .catch(() => undefined);
    let pending = false;
    const timer = setInterval(() => {
      if (pending || document.visibilityState === "hidden") return;
      pending = true;
      void refresh().finally(() => {
        pending = false;
      });
    }, 4000);
    const reviewTimer = setInterval(() => {
      if (document.visibilityState !== "hidden") refreshReviews();
    }, 30_000);
    // The queue reports every stage of every running review; a burst of
    // events reads the list once.
    let queued: number | undefined;
    const queue = listen("runs:queue", () => {
      if (queued !== undefined) return;
      queued = window.setTimeout(() => {
        queued = undefined;
        refreshReviews();
      }, QUEUE_REFRESH_MS);
    }).catch(() => undefined);
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !asPage) onClose();
    };
    window.addEventListener("keydown", key);
    return () => {
      clearInterval(timer);
      clearInterval(reviewTimer);
      window.clearTimeout(queued);
      void queue.then((off) => off?.());
      window.removeEventListener("keydown", key);
    };
  }, []);
  const rows: ActivityRow[] = [
    ...(activity?.turns ?? []).map((turn): ActivityRow => {
      const requests = activity!.pendingRequests.filter(
        (request) => request.params?.threadId === turn.threadId,
      );
      return {
        id: `turn:${turn.sessionId}:${turn.turnId}`,
        title: turn.title,
        kind: "Conversation",
        state: requests.length ? "attention" : turn.state,
        project: turn.workspaceId ? projects[turn.workspaceId] : undefined,
        open: () => onSession(turn.sessionId),
        stop: turn.turnId
          ? async () => {
              await runtimeClient.interruptTurn(turn.threadId, turn.turnId!);
              await refresh();
            }
          : undefined,
        details: requests.length ? (
          <pre className="overflow-auto whitespace-pre-wrap text-ui-meta">
            {JSON.stringify(requests, null, 2)}
          </pre>
        ) : undefined,
      };
    }),
    ...(activity?.jobs ?? []).map((job): ActivityRow => ({
      id: `job:${job.id}`,
      title: job.title,
      kind: "Local job",
      state: job.state,
      project: projects[job.workspaceId],
      open: () => onProject(job.workspaceId),
      details: (
        <dl className="text-ui-meta">
          <dt>Adapter</dt>
          <dd>{job.adapter}</dd>
          {job.owner && (
            <>
              <dt>Owner</dt>
              <dd className="break-all">{job.owner}</dd>
            </>
          )}
        </dl>
      ),
    })),
    ...tasks.map((task): ActivityRow => ({
      id: `task:${task.id}`,
      title: task.name,
      kind: "Automation",
      state: task.state,
      reason: task.reason || undefined,
      updated: task.updatedAt,
      open: () => onTasks(task.id),
    })),
    ...reviews.map((review): ActivityRow => ({
      id: `review:${review.run_id}`,
      title: review.title || review.input_name,
      kind: "Review",
      state: review.status,
      updated: Date.parse(review.created) / 1000,
      open: () => onReview(review.run_id),
    })),
  ];
  const ready = !loading && !reviewsLoading;
  const failures = [error, reviewError].filter(Boolean);
  return (
    <aside
      role={asPage ? undefined : "dialog"}
      aria-label={asPage ? "All activity" : "Suite activity"}
      className={
        asPage
          ? "ui-page ui-page--index"
          : "absolute right-0 top-0 z-50 flex h-full w-[min(32rem,95vw)] flex-col overflow-auto border-l border-line bg-surface p-5 shadow-xl"
      }
    >
      {asPage ? (
        <PageHeader title="All activity" />
      ) : (
        <PaneHeader
          title="Suite activity"
          actions={
            <Button autoFocus size="sm" onClick={onClose}>
              Close
            </Button>
          }
        />
      )}
      {!ready && (
        <p role="status" className="py-4 text-ui-label text-ink-muted">
          Loading activity…
        </p>
      )}
      {failures.length > 0 && (
        <div role="alert" className="ui-notice ui-notice--error mb-4">
          <p>{failures.join(" · ")}</p>
          <p className="text-ui-meta">Activity may be incomplete.</p>
          <Button
            size="sm"
            onClick={() => {
              void refresh();
              refreshReviews();
            }}
          >
            Retry
          </Button>
          <ReportIssueLink />
        </div>
      )}
      {actionError && (
        <p role="alert" className="ui-notice ui-notice--error">
          {actionError}
        </p>
      )}
      {!!activity?.pendingRequests.length && (
        <p className="mb-3 text-ui-label text-warning">
          {activity.pendingRequests.length} unresolved conversation{" "}
          {activity.pendingRequests.length === 1 ? "request" : "requests"}
        </p>
      )}
      {!!activity?.researchAttention && (
        <p className="mb-4 text-ui-label text-warning">
          {activity.researchAttention} research{" "}
          {activity.researchAttention === 1 ? "item needs" : "items need"}{" "}
          attention. Open the project to review.
        </p>
      )}
      {groups.map((group) => {
        const items = rows.filter(
          (item) => workStatus(item.state).group === group.key,
        );
        if (!items.length) return null;
        const visible =
          group.key === "finished"
            ? items
                .sort((a, b) => (b.updated ?? 0) - (a.updated ?? 0))
                .slice(0, 6)
            : items;
        return (
          <section key={group.key} aria-label={group.label} className="mb-6">
            <h2 className="ui-page-label">{group.label}</h2>
            {visible.map((item) => (
              <article
                key={item.id}
                className="border-t border-line py-3"
                onContextMenu={menu.onContextMenu(item)}
                onKeyDown={(event) => menu.onMenuKey(item, event)}
              >
                <div className="flex flex-wrap items-center gap-3">
                  <div className="min-w-0 flex-1 basis-48">
                    <h3 className="break-words">{item.title}</h3>
                    <p className="text-ui-meta text-ink-muted">
                      {item.kind}
                      {item.project ? ` · ${item.project}` : ""}
                      {item.updated != null &&
                        Number.isFinite(item.updated) && (
                          <>
                            {" "}
                            ·{" "}
                            <time
                              dateTime={new Date(
                                item.updated * 1000,
                              ).toISOString()}
                            >
                              {new Date(item.updated * 1000).toLocaleString(
                                undefined,
                                { dateStyle: "medium", timeStyle: "short" },
                              )}
                            </time>
                          </>
                        )}
                    </p>
                  </div>
                  <WorkStatus state={item.state} />
                  <Button
                    size="sm"
                    onClick={item.open}
                    aria-label={`Open ${item.title}`}
                  >
                    Open
                  </Button>
                  {item.stop && (
                    <WorkspaceMenu label={`Actions for ${item.title}`}>
                      <ActivityMenuItems
                        item={item}
                        stopping={stopping === item.id}
                        onStop={stopTurn}
                      />
                    </WorkspaceMenu>
                  )}
                </div>
                {item.reason &&
                  workStatus(item.state).group === "attention" && (
                    <p className="mt-2 text-ui-label text-ink-muted">
                      {item.reason}
                    </p>
                  )}
                {(item.details ||
                  (item.reason &&
                    workStatus(item.state).group !== "attention")) && (
                  <details className="mt-2 text-ui-meta text-ink-muted">
                    <summary className="cursor-pointer text-ui-label">
                      Details
                    </summary>
                    {item.details}
                    {item.reason && <p>{item.reason}</p>}
                  </details>
                )}
              </article>
            ))}
          </section>
        );
      })}
      {ready && !failures.length && rows.length === 0 && (
        <p className="ui-page-row text-ui-label text-ink-muted">
          No activity yet.
        </p>
      )}
      <ContextMenu
        menu={menu}
        label={`Actions for ${menu.target?.title ?? "this item"}`}
      >
        {menu.target && (
          <ActivityMenuItems
            item={menu.target}
            stopping={stopping === menu.target.id}
            onStop={stopTurn}
          />
        )}
      </ContextMenu>
    </aside>
  );
}
