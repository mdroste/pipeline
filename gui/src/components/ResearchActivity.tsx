import { useEffect, useRef, useState, type ReactNode } from "react";
import { listenNative } from "../lib/nativeEvents";
import {
  programClient,
  type ResearchActivity as Activity,
} from "../lib/programClient";
import { reviewHistoryClient } from "../lib/reviewHistoryClient";
import { studioClient } from "../lib/studioClient";
import {
  automationClient,
  automationTypeLabel,
  type AutomationSummary,
} from "../lib/automationClient";
import { router } from "../lib/router";
import { dateTimeLabel } from "../lib/time";
import { runtimeClient } from "../lib/workbench/runtimeClient";
import { workspaceClient } from "../lib/workbench/workspaceClient";
import { workbenchErrorMessage } from "../lib/workbenchError";
import { workStatus, type WorkGroup } from "../lib/workStatus";
import type { QueuedRun, RunSummary } from "../lib/reviewTypes";
import PageHeader from "../ui/PageHeader";
import WorkStatus from "../ui/WorkStatus";
import Button from "../ui/Button";
import EmptyState from "../ui/EmptyState";
import Notice from "../ui/Notice";
import Skeleton from "../ui/Skeleton";
import WorkspaceMenu from "./WorkspaceMenu";
import { MenuGroups, MenuItem } from "../ui/Menu";
import { ContextMenu, useContextMenu } from "../ui/ContextMenu";
import ReportIssueLink from "./ReportIssueLink";
import { RequestSummary } from "./WorkspaceRequestCard";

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
  /** Acknowledges a job whose outcome can no longer be known. */
  dismiss?: () => Promise<void>;
  approval?: boolean;
  details?: ReactNode;
}
const groups: { key: WorkGroup; label: string }[] = [
  { key: "attention", label: "Needs attention" },
  { key: "running", label: "Running" },
  { key: "waiting", label: "Waiting or paused" },
  { key: "finished", label: "Recently finished" },
];

/** The one action list for an activity row: its ⋯ menu and its right-click
 * menu show these items, in this order. */
function ActivityMenuItems({
  item,
  stopping,
  onStop,
  onDismiss,
}: {
  item: ActivityRow;
  stopping: boolean;
  onStop: (item: ActivityRow) => void;
  onDismiss: (item: ActivityRow) => void;
}) {
  return (
    <MenuGroups
      groups={[
        [<MenuItem onSelect={item.open}>Open</MenuItem>],
        [
          item.stop && (
            <MenuItem danger disabled={stopping} onSelect={() => onStop(item)}>
              {stopping ? "Stopping…" : "Stop response"}
            </MenuItem>
          ),
          item.dismiss && (
            <MenuItem onSelect={() => onDismiss(item)}>Dismiss</MenuItem>
          ),
        ],
      ]}
    />
  );
}

/**
 * Reviews the queue still holds. One waiting its turn has no saved record yet,
 * and a running one opens its progress rather than a report, so both come from
 * the queue. So does one that failed before anything was saved.
 */
const isQueueRow = (run: QueuedRun) =>
  run.status === "queued" ||
  run.status === "running" ||
  (run.status === "failed" && !run.runId);

const NO_QUEUE: QueuedRun[] = [];

/** The Activity page: what is running, waiting, and recently finished. */
export default function ResearchActivity({
  queue = NO_QUEUE,
  onQueuedReview,
  onSession,
  onProject,
  onTasks,
  onReview,
}: {
  /** The review queue, as the app shell follows it. */
  queue?: QueuedRun[];
  /** Opens a review in the queue by its key. */
  onQueuedReview?: (key: string) => void;
  onSession: (id: string) => void;
  onProject: (id: string) => void;
  onTasks: (id: string) => void;
  onReview: (id: string) => void;
}) {
  const [activity, setActivity] = useState<Activity | null>(null);
  // Every kind of automation: step automations, investigations, discoveries.
  const [automations, setAutomations] = useState<AutomationSummary[]>([]);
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
      .catch((e) =>
        setActionError(
          `Couldn’t stop the response. ${workbenchErrorMessage(e)}`,
        ),
      )
      .finally(() => setStopping(null));
  };
  // A step automation opens through the app shell; an investigation or a
  // discovery opens its own detail on the Automations page.
  const openAutomation = ({ kind, id }: AutomationSummary) => {
    if (kind === "task") onTasks(id);
    else
      void router.navigate(
        kind === "research"
          ? { page: "tasks", investigationId: id }
          : { page: "tasks", discoveryId: id },
      );
  };
  const dismissJob = (item: ActivityRow) => {
    if (!item.dismiss) return;
    setActionError("");
    void item
      .dismiss()
      .catch((e) =>
        setActionError(`Couldn’t dismiss the job. ${workbenchErrorMessage(e)}`),
      );
  };
  const refresh = async () => {
    const [a, t] = await Promise.allSettled([
      programClient.activity(),
      automationClient.list("active"),
    ]);
    if (a.status === "fulfilled") setActivity(a.value);
    if (t.status === "fulfilled") setAutomations(t.value);
    setError(
      [a, t]
        .flatMap((result, i) =>
          result.status === "rejected"
            ? [
                `Couldn’t load ${i ? "automations" : "conversations and jobs"}. ${workbenchErrorMessage(result.reason)}`,
              ]
            : [],
        )
        .join(" "),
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
      .catch((e) =>
        setReviewError(`Couldn’t load reviews. ${workbenchErrorMessage(e)}`),
      )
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
    const queueEvents = listenNative("runs:queue", () => {
      if (queued !== undefined) return;
      queued = window.setTimeout(() => {
        queued = undefined;
        refreshReviews();
      }, QUEUE_REFRESH_MS);
    }).catch(() => undefined);
    return () => {
      clearInterval(timer);
      clearInterval(reviewTimer);
      window.clearTimeout(queued);
      void queueEvents.then((off) => off?.());
    };
  }, []);
  // A running review is in both lists; the queue's row opens its progress.
  const inQueue = new Set(
    queue.filter(isQueueRow).flatMap((run) => (run.runId ? [run.runId] : [])),
  );
  const savedReviews = reviews.filter((review) => !inQueue.has(review.run_id));
  // Match the tray by session. Older requests may identify only the thread.
  const requestsByTurn = new Map<string, Activity["pendingRequests"]>();
  let unmatched = 0;
  for (const request of activity?.pendingRequests ?? []) {
    const owner = activity?.turns.find((turn) =>
      request.sessionId
        ? turn.sessionId === request.sessionId
        : !!turn.threadId && request.params?.threadId === turn.threadId,
    );
    if (!owner) {
      unmatched++;
      continue;
    }
    const list = requestsByTurn.get(owner.sessionId) ?? [];
    list.push(request);
    requestsByTurn.set(owner.sessionId, list);
  }
  const rows: ActivityRow[] = [
    ...(activity?.turns ?? []).map((turn): ActivityRow => {
      const requests = requestsByTurn.get(turn.sessionId) ?? [];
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
        approval: requests.length > 0,
        details: requests.length ? (
          <div className="space-y-3">
            {requests.map((request, index) => (
              <RequestSummary
                key={`${request.epoch}:${String(request.requestId ?? index)}`}
                event={request}
              />
            ))}
          </div>
        ) : undefined,
      };
    }),
    ...(activity?.jobs ?? []).map((job): ActivityRow => ({
      id: `job:${job.id}`,
      title: job.title,
      kind: "Local job",
      state: job.state,
      project: projects[job.workspaceId],
      reason:
        job.state === "outcome_unknown"
          ? "Pipeline closed or lost track of this job before it finished, so its result is unknown. Open the project to inspect what it left, or dismiss it."
          : undefined,
      open: () => onProject(job.workspaceId),
      dismiss:
        job.state === "outcome_unknown"
          ? async () => {
              await studioClient.dismiss(job.workspaceId, job.id);
              await refresh();
            }
          : undefined,
      details: (
        <dl className="text-ui-meta">
          <dt>Tool</dt>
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
    ...automations.map((automation): ActivityRow => ({
      id: `${automation.kind}:${automation.id}`,
      title: automation.name,
      kind: `Automation · ${automationTypeLabel(automation)}`,
      state: automation.state,
      approval: /^(awaiting|waitingfor)approval$/i.test(
        automation.state.replace(/[_ -]/g, ""),
      ),
      project: automation.projectName ?? undefined,
      reason: automation.reason || undefined,
      updated: automation.updatedAt,
      open: () => openAutomation(automation),
    })),
    ...queue.filter(isQueueRow).map((run): ActivityRow => ({
      id: `queue:${run.key}`,
      title: run.label,
      kind: "Review",
      state: run.status,
      reason: run.error ?? run.waiting ?? undefined,
      updated: (run.finishedAt ?? run.startedAt ?? run.queuedAt) / 1000,
      open: () => onQueuedReview?.(run.key),
    })),
    ...savedReviews.map((review): ActivityRow => ({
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
    <aside aria-label="All activity" className="ui-page ui-page--index">
      <PageHeader title="All activity" variant="compact" />
      {!ready && <Skeleton label="Loading activity…" lines={4} />}
      {failures.length > 0 && (
        <Notice
          tone="error"
          role="alert"
          className="mb-4"
          action={
            <Button
              size="sm"
              onClick={() => {
                void refresh();
                refreshReviews();
              }}
            >
              Retry
            </Button>
          }
        >
          <p>{failures.join(" ")}</p>
          <p className="text-ui-meta">Activity may be incomplete.</p>
          <ReportIssueLink />
        </Notice>
      )}
      {actionError && (
        <Notice
          tone="error"
          role="alert"
          className="mb-4"
          onDismiss={() => setActionError("")}
        >
          {actionError}
        </Notice>
      )}
      {unmatched > 0 && (
        <Notice tone="warning" className="mb-4">
          <p>
            {unmatched} conversation{" "}
            {unmatched === 1 ? "request is" : "requests are"} waiting for your
            answer.
          </p>
        </Notice>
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
                    <h3 className="break-words">
                      <button
                        type="button"
                        className="text-left font-medium hover:underline"
                        onClick={item.open}
                        aria-label={`Open ${item.title}`}
                      >
                        {item.title}
                      </button>
                    </h3>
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
                              {dateTimeLabel(item.updated * 1000)}
                            </time>
                          </>
                        )}
                    </p>
                  </div>
                  <WorkStatus state={item.state} />
                  {item.approval && (
                    <Button
                      size="sm"
                      onClick={item.open}
                      aria-label={`Review request in ${item.title}`}
                    >
                      Review request
                    </Button>
                  )}
                  {(item.stop || item.dismiss) && (
                    <WorkspaceMenu label={`Actions for ${item.title}`}>
                      <ActivityMenuItems
                        item={item}
                        stopping={stopping === item.id}
                        onStop={stopTurn}
                        onDismiss={dismissJob}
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
                    {item.reason &&
                      workStatus(item.state).group !== "attention" && (
                        <p>{item.reason}</p>
                      )}
                  </details>
                )}
              </article>
            ))}
          </section>
        );
      })}
      {ready && !failures.length && rows.length === 0 && (
        <EmptyState
          title="No activity yet."
          description="Conversations, reviews, and automations appear here while they run."
        />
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
            onDismiss={dismissJob}
          />
        )}
      </ContextMenu>
    </aside>
  );
}
