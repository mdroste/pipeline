import AddToDashboard from "./dashboard/AddToDashboard";
import WorkspaceMenu from "./WorkspaceMenu";
import { MenuItem } from "../ui/Menu";
import useTabList from "../hooks/useTabList";
import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { listen } from "@tauri-apps/api/event";
import { taskClient } from "../lib/taskClient";
import { taskTime } from "../lib/taskPresentation";
import { type Schedule, type TaskRun } from "../lib/taskTypes";
import {
  automationClient,
  automationKindLabel,
  researchAutomationStatus,
  type AutomationRef,
  type AutomationDetail,
  type AutomationSummary,
} from "../lib/automationClient";
import NewAutomation from "./tasks/NewAutomation";
import Detail from "./tasks/Detail";
import ScheduleCard from "./tasks/ScheduleCard";
import { ResearchStatus, Status } from "./tasks/shared";
import PageHeader from "../ui/PageHeader";
import ProjectBreadcrumb from "./ProjectBreadcrumb";
import useRouteSnapshot from "../hooks/useRouteSnapshot";
import { router, type AutomationView } from "../lib/router";
import { useNavRailSlot } from "./nav-rail/navRailSlot";
import "./TasksPage.css";
import ReportIssueLink from "./ReportIssueLink";
const MissionDetail = lazy(() => import("./research-missions/Detail"));
const DiscoveryDetail = lazy(() => import("./self-discovery/Detail"));
import "./research-missions/Missions.css";
import "./self-discovery/discovery.css";

export default function TasksPage({
  entryRequest = 0,
  initialSessionId,
  onDirtyChange,
  onConversation,
  initialTaskId,
  initialDiscoveryId,
  initialAutomatePath,
  initialView,
  initialCreate = false,
}: {
  entryRequest?: number;
  initialSessionId?: string | null;
  onDirtyChange?: (dirty: boolean) => void;
  onConversation?: (id: string) => void | Promise<void>;
  initialTaskId?: string | null;
  initialDiscoveryId?: string | null;
  /** Open the builder prefilled to automate this input file. */
  initialAutomatePath?: string | null;
  /** The tab to open on; omitted = Active. */
  initialView?: AutomationView;
  /** Open the starting points for a new automation. */
  initialCreate?: boolean;
}) {
  const { route } = useRouteSnapshot();
  const investigationId = route.page === "tasks" ? route.investigationId : null;
  const [filters, setFilters] = useState({
    query: "",
    project: "",
    kind: "",
    state: "",
  });
  const backgroundTrigger = useRef<HTMLButtonElement>(null);
  const filtered = Object.values(filters).some(Boolean);
  const updateFilter = (key: keyof typeof filters, value: string) => {
    setFilters((old) => ({ ...old, [key]: value }));
    setOffset(0);
  };
  const [view, setView] = useState<AutomationView>(initialView ?? "active");
  const views: AutomationView[] = ["active", "scheduled", "history"];
  // Type and status filters differ between schedules and runs.
  const showView = (id: AutomationView) => {
    setView(id);
    if ((id === "scheduled") !== (view === "scheduled"))
      setFilters((old) => ({ ...old, kind: "", state: "" }));
    setOffset(0);
  };
  const tabList = useTabList(
    views,
    view,
    (id) => {
      void leaveSetup().then((ok) => {
        if (!ok) return;
        setCreating(false);
        showView(id);
      });
    },
    "manual",
  );
  const [creationRequest, setCreationRequest] = useState(0);
  const [useEntryContext, setUseEntryContext] = useState(true);
  const [runs, setRuns] = useState<AutomationSummary[]>([]);
  const [schedules, setSchedules] = useState<Schedule[]>([]);
  const [selected, setSelected] = useState<AutomationDetail | null>(null);
  const selectedRef = useRef<AutomationRef | null>(
    initialDiscoveryId
      ? { kind: "discovery", id: initialDiscoveryId }
      : investigationId
        ? { kind: "research", id: investigationId }
        : initialTaskId
          ? { kind: "task", id: initialTaskId }
          : null,
  );
  const opensSetup = Boolean(
    initialCreate ||
    ((initialSessionId || initialAutomatePath) && !initialTaskId),
  );
  const [creating, setCreating] = useState(opensSetup);
  const contentRef = useRef<HTMLDivElement>(null);
  const handleDirtyChange = useCallback(
    (dirty: boolean) => {
      onDirtyChange?.(dirty);
    },
    [onDirtyChange],
  );
  // Builders retain their drafts locally; only their explicit Discard action removes one.
  const leaveSetup = async () => {
    setCreating(false);
    handleDirtyChange(false);
    return true;
  };
  const [issues, setIssues] = useState<
    { kind: string; id: string; diagnostic: string }[]
  >([]);
  // Errors from coordinator events and actions stay until dismissed. A refresh
  // reports only its own reads, so it must not erase them.
  const [error, setError] = useState("");
  const [refreshError, setRefreshError] = useState("");
  const [background, setBackground] = useState<boolean | null>(null);
  const [loading, setLoading] = useState(true);
  const [offset, setOffset] = useState(0);
  const refreshVersion = useRef(0);
  const refresh = useCallback(async () => {
    const version = ++refreshVersion.current;
    const selectedId = selectedRef.current;
    try {
      const [rows, planned, detail] = await Promise.all([
        view === "scheduled"
          ? Promise.resolve([])
          : automationClient.list(view, offset, filtered ? filters : undefined),
        view === "scheduled" ? taskClient.schedules() : Promise.resolve([]),
        // Task cleanup can remove a run a saved route still names. Research
        // records persist, so failed reads should preserve their open detail.
        selectedId
          ? automationClient.get(selectedId).catch((e) => {
              if (selectedId.kind === "task") return null;
              throw e;
            })
          : Promise.resolve(null),
      ]);
      // Listing schedules can isolate a damaged row. Read its diagnostic after
      // the list completes; a diagnostic read failure must not hide healthy work.
      const diagnostics = await taskClient.issues().then(
        (issues) => ({ issues, error: "" }),
        (error) => ({ issues: [], error: String(error) }),
      );
      if (version !== refreshVersion.current) return;
      setIssues(diagnostics.issues);
      setRuns(rows);
      setSchedules(planned);
      if (selectedId === selectedRef.current) {
        if (!detail) selectedRef.current = null;
        setSelected(detail);
      }
      setRefreshError(diagnostics.error);
    } catch (e) {
      if (
        version === refreshVersion.current &&
        selectedId === selectedRef.current
      )
        setRefreshError(String(e));
    } finally {
      if (version === refreshVersion.current) setLoading(false);
    }
  }, [view, offset, filters, filtered]);
  useEffect(() => {
    refreshVersion.current++;
    selectedRef.current = initialDiscoveryId
      ? { kind: "discovery", id: initialDiscoveryId }
      : investigationId
        ? { kind: "research", id: investigationId }
        : initialTaskId
          ? { kind: "task", id: initialTaskId }
          : null;
    setSelected(null);
    setCreating(opensSetup);
    showView(initialView ?? "active");
    setUseEntryContext(true);
    void refresh();
    // Only new entry identities replace local selection; a later refresh
    // identity refreshes through the effect below.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [
    entryRequest,
    initialTaskId,
    initialSessionId,
    initialAutomatePath,
    initialDiscoveryId,
    investigationId,
    initialView,
    initialCreate,
  ]);
  // Events queue a refresh with the current view and filters. The listeners
  // stay subscribed while those change, so typing a filter doesn't unlisten
  // and relisten four events on every key.
  const latestRefresh = useRef(refresh);
  useLayoutEffect(() => {
    latestRefresh.current = refresh;
  });
  const queuedRefresh = useRef<ReturnType<typeof setTimeout> | null>(null);
  const refreshedOnEntry = useRef(false);
  useEffect(() => {
    // The entry effect above has already refreshed for the first render.
    if (!refreshedOnEntry.current) {
      refreshedOnEntry.current = true;
      return;
    }
    if (queuedRefresh.current) clearTimeout(queuedRefresh.current);
    queuedRefresh.current = null;
    void refresh();
  }, [refresh]);
  useEffect(() => {
    let disposed = false;
    const queue = () => {
      if (!disposed && !queuedRefresh.current)
        queuedRefresh.current = setTimeout(() => {
          queuedRefresh.current = null;
          if (!disposed) void latestRefresh.current();
        }, 180);
    };
    const listeners = [
      "tasks:changed",
      "missions:changed",
      "discovery:changed",
    ].map((event) => listen(event, queue));
    const errors = listen<string>("tasks:error", (e) => setError(e.payload));
    return () => {
      disposed = true;
      refreshVersion.current++;
      if (queuedRefresh.current) clearTimeout(queuedRefresh.current);
      queuedRefresh.current = null;
      for (const unlisten of listeners) void unlisten.then((f) => f());
      void errors.then((f) => f());
    };
  }, []);
  useEffect(() => {
    void taskClient
      .background()
      .then(setBackground)
      .catch((e) => setError(String(e)));
  }, []);
  // The sidebar marks the open tab, and a relaunch returns to it.
  const setRailReport = useNavRailSlot()?.setAutomations;
  useEffect(() => {
    setRailReport?.({ view, creating });
  }, [setRailReport, view, creating]);
  useEffect(() => () => setRailReport?.(null), [setRailReport]);
  useEffect(() => {
    const current = router.route;
    if (current.page !== "tasks") return;
    const { view: _view, create: _create, ...entry } = current;
    router.remember({
      ...entry,
      ...(view !== "active" ? { view } : {}),
      ...(creating ? { create: true } : {}),
    });
  }, [view, creating]);
  const create = () => {
    setUseEntryContext(false);
    setCreationRequest((value) => value + 1);
    setCreating(true);
    selectedRef.current = null;
    setSelected(null);
  };
  const showDetail = (detail: AutomationDetail) => {
    selectedRef.current = { kind: detail.kind, id: detail.run.id };
    setSelected(detail);
    setCreating(false);
    void refresh();
  };
  const select = (run: TaskRun) => showDetail({ kind: "task", run });
  const updateDetail = (detail: AutomationDetail) => {
    const current = selectedRef.current;
    if (current?.kind === detail.kind && current.id === detail.run.id)
      showDetail(detail);
  };
  const closeDetail = () => {
    selectedRef.current = null;
    setSelected(null);
  };
  const openDetail = async (ref: AutomationRef) => {
    if (!(await leaveSetup())) return;
    selectedRef.current = ref;
    setSelected(null);
    setCreating(false);
    try {
      const detail = await automationClient.get(ref);
      if (selectedRef.current === ref) setSelected(detail);
    } catch (e) {
      if (selectedRef.current === ref) setError(String(e));
    }
  };
  // The side pane renders at the top of its column (or below the list in the
  // narrow layout). Bring its heading into view when it opens from a scrolled
  // list; "nearest" leaves an already visible pane where it is.
  const paneKey = creating
    ? "new"
    : selected
      ? `${selected.kind}:${selected.run.id}`
      : null;
  useEffect(() => {
    if (!paneKey) return;
    const pane = contentRef.current?.querySelector(
      ":scope > .task-builder, :scope > .task-detail",
    );
    pane?.firstElementChild?.scrollIntoView?.({ block: "nearest" });
  }, [paneKey]);
  const detailProjectId = selected
    ? selected.kind === "task"
      ? selected.run.scope.workspaceId
      : selected.run.workspaceId
    : route.page === "tasks"
      ? route.projectId
      : undefined;
  const visibleSchedules = schedules.filter(
    (s) =>
      s.name.toLowerCase().includes(filters.query.toLowerCase()) &&
      (s.scope.projectName ?? "")
        .toLowerCase()
        .includes(filters.project.toLowerCase()) &&
      (!filters.state || filters.state === (s.enabled ? "enabled" : "paused")),
  );
  return (
    <main className="ui-page ui-page--index tasks-page">
      {detailProjectId && (
        <ProjectBreadcrumb
          projectId={detailProjectId}
          location="Automation · All automations"
        />
      )}
      <PageHeader
        variant="standard"
        title="All automations"
        action={
          !creating && (
            <button className="ui-button ui-button--primary" onClick={create}>
              + New automation
            </button>
          )
        }
      />
      <div className="ui-page-toolbar">
        <div
          className="ui-page-tabs"
          role="tablist"
          aria-label="Automations view"
        >
          {views.map((v) => (
            <button {...tabList.tabProps(v)} key={v}>
              {v.charAt(0).toUpperCase() + v.slice(1)}
            </button>
          ))}
        </div>
        {!creating && view !== "scheduled" && (
          <AddToDashboard
            item={{
              kind: filters.kind === "discovery" ? "discovery" : "runs",
              scope: "all",
              runFilter: { view, ...filters },
            }}
          />
        )}
        <WorkspaceMenu
          label="Automation options"
          text="Options"
          triggerRef={backgroundTrigger}
        >
          <MenuItem
            checked={background === true}
            disabled={background === null}
            onSelect={() =>
              void taskClient
                .background(background !== true)
                .then(setBackground)
                .catch((e) => setError(String(e)))
            }
          >
            Keep running when the window closes
          </MenuItem>
        </WorkspaceMenu>
      </div>
      {!creating && (
        <div
          className="ui-page-toolbar task-collection-filters"
          aria-label="Filter automations"
        >
          <input
            className="ui-input"
            aria-label="Search automations"
            placeholder="Search automations…"
            value={filters.query}
            onChange={(e) => updateFilter("query", e.target.value)}
          />
          <input
            className="ui-input"
            aria-label="Filter by project"
            placeholder="Project…"
            value={filters.project}
            onChange={(e) => updateFilter("project", e.target.value)}
          />
          {view !== "scheduled" && (
            <select
              className="ui-select"
              aria-label="Automation type"
              value={filters.kind}
              onChange={(e) => updateFilter("kind", e.target.value)}
            >
              <option value="">All types</option>
              {(["task", "research", "discovery"] as const).map((kind) => (
                <option key={kind} value={kind}>
                  {automationKindLabel(kind)}
                </option>
              ))}
            </select>
          )}
          <select
            className="ui-select"
            aria-label="Automation status"
            value={filters.state}
            onChange={(e) => updateFilter("state", e.target.value)}
          >
            <option value="">All statuses</option>
            {(view === "scheduled"
              ? ["enabled", "paused"]
              : [
                  "draft",
                  "cancelling",
                  "stopping",
                  "queued",
                  "running",
                  "waiting",
                  "awaitingSelection",
                  "attention",
                  "paused",
                  "finished",
                  "completed",
                  "partial",
                  "exhausted",
                  "blocked",
                  "failed",
                  "cancelled",
                  "stopped",
                ]
            ).map((state) => (
              <option key={state} value={state}>
                {state === "awaitingSelection"
                  ? "Awaiting selection"
                  : state.charAt(0).toUpperCase() + state.slice(1)}
              </option>
            ))}
          </select>
          {filtered && (
            <button
              className="ui-button"
              onClick={() => {
                setFilters({ query: "", project: "", kind: "", state: "" });
                setOffset(0);
              }}
            >
              Clear filters
            </button>
          )}
        </div>
      )}
      {issues?.length > 0 && (
        <details className="task-error">
          <summary>Automation records needing repair ({issues.length})</summary>
          <ul>
            {issues.map((issue) => (
              <li key={issue.kind + issue.id}>
                {issue.kind} {issue.id} · {issue.diagnostic}
              </li>
            ))}
          </ul>
        </details>
      )}
      {refreshError && (
        <p className="task-error" role="alert">
          {refreshError}
          <ReportIssueLink />
        </p>
      )}
      {error && (
        <p className="task-error" role="alert">
          {error}{" "}
          <button
            type="button"
            className="ui-button ui-button--link ui-button--sm"
            onClick={() => setError("")}
          >
            Dismiss
          </button>
          <ReportIssueLink />
        </p>
      )}
      {views
        .filter((id) => id !== view)
        .map((id) => (
          <div key={id} {...tabList.panelProps(id)} hidden />
        ))}
      <div {...tabList.panelProps(view)}>
        {creating ? (
          <NewAutomation
            key={`${entryRequest}:${creationRequest}:${initialSessionId ?? ""}:${initialAutomatePath ?? ""}`}
            initialSessionId={initialSessionId}
            initialPath={useEntryContext ? initialAutomatePath : null}
            skipChooser={
              useEntryContext &&
              Boolean(initialSessionId || initialAutomatePath)
            }
            onDirtyChange={handleDirtyChange}
            onPrepared={(run) => {
              setView("active");
              select(run);
            }}
            onMissionPrepared={(mission) => {
              setView("active");
              showDetail({ kind: "research", run: mission });
            }}
            onDiscoveryStarted={(run) => {
              handleDirtyChange(false);
              setView("active");
              showDetail({ kind: "discovery", run });
            }}
            onClose={() =>
              void leaveSetup().then((ok) => {
                if (ok) setCreating(false);
              })
            }
          />
        ) : (
          <div
            ref={contentRef}
            className={`tasks-content ${selected ? "tasks-content--split" : ""}`}
          >
            <section className="task-list">
              {loading ? (
                <p className="task-empty">Loading automations…</p>
              ) : view === "scheduled" ? (
                visibleSchedules.length ? (
                  visibleSchedules.map((s) => (
                    <ScheduleCard
                      key={`${s.id}-${s.revision}`}
                      schedule={s}
                      onUpdated={() => void refresh()}
                      onError={setError}
                      onOpenRun={async (id) => {
                        const run = await taskClient.get(id);
                        if (!(await leaveSetup())) return;
                        setView("active");
                        select(run);
                      }}
                    />
                  ))
                ) : (
                  <div className="task-empty">
                    <h2>
                      {filtered
                        ? "No schedules match these filters."
                        : "Make time for recurring work."}
                    </h2>
                    <p>Choose a schedule when creating an automation.</p>
                  </div>
                )
              ) : runs.length || offset > 0 ? (
                <>
                  {!runs.length && (
                    <p className="task-muted">No more automations.</p>
                  )}
                  {runs.map((run) => (
                    <button
                      aria-pressed={
                        selected?.kind === run.kind &&
                        selected.run.id === run.id
                      }
                      className={`task-list-row ${selected?.kind === run.kind && selected.run.id === run.id ? "is-selected" : ""}`}
                      key={`${run.kind}:${run.id}`}
                      onClick={() =>
                        void openDetail({ kind: run.kind, id: run.id })
                      }
                    >
                      <div>
                        <strong>{run.name}</strong>
                        <small className="task-muted">
                          {automationKindLabel(run.kind)}
                          {run.projectName ? ` · ${run.projectName}` : ""}
                        </small>
                        <span>
                          {run.reason ||
                            (run.dueAt && run.dueAt > Date.now() / 1000
                              ? `Starts ${taskTime(run.dueAt)}`
                              : "Ready for the next step")}
                        </span>
                      </div>
                      {run.kind === "task" ? (
                        <Status state={run.state} />
                      ) : (
                        <ResearchStatus
                          state={run.state}
                          label={researchAutomationStatus(run.kind, run.state)}
                        />
                      )}
                    </button>
                  ))}
                  <div className="task-actions">
                    <span className="task-muted">
                      {runs.length
                        ? `${offset + 1}–${offset + runs.length}`
                        : `After ${offset}`}{" "}
                      automations
                    </span>
                    {offset > 0 && (
                      <button
                        onClick={() => setOffset(Math.max(0, offset - 50))}
                      >
                        Previous
                      </button>
                    )}
                    {runs.length >= 50 && (
                      <button onClick={() => setOffset(offset + 50)}>
                        Next
                      </button>
                    )}
                  </div>
                </>
              ) : (
                <div className="task-empty">
                  <div className="task-empty-symbol" aria-hidden="true">
                    ○—○—○
                  </div>
                  <h2>
                    {filtered
                      ? "No automations match these filters."
                      : view === "history"
                        ? "Completed work will appear here."
                        : "No active automations."}
                  </h2>
                  <p>
                    Connect project conversations and reviews, pause for input,
                    or set a time to continue.
                  </p>
                  {view !== "history" && (
                    <button onClick={create}>Create an automation →</button>
                  )}
                </div>
              )}
            </section>
            {selected?.kind === "task" && (
              <Detail
                key={selected.run.id}
                run={selected.run}
                background={background}
                onBackgroundSetup={() => {
                  backgroundTrigger.current?.click();
                }}
                onUpdated={(run) => updateDetail({ kind: "task", run })}
                onClose={closeDetail}
                onConversation={onConversation}
              />
            )}
            {selected?.kind === "research" && (
              <Suspense
                fallback={<p className="task-muted">Loading investigation…</p>}
              >
                <MissionDetail
                  key={selected.run.id}
                  mission={selected.run}
                  onUpdated={(run) => updateDetail({ kind: "research", run })}
                  onClose={closeDetail}
                  onConversation={onConversation}
                  onTask={async (id) => {
                    setView("active");
                    await openDetail({ kind: "task", id });
                  }}
                />
              </Suspense>
            )}
            {selected?.kind === "discovery" && (
              <Suspense
                fallback={
                  <p className="task-muted">Loading research discovery…</p>
                }
              >
                <DiscoveryDetail
                  key={selected.run.id}
                  run={selected.run}
                  onUpdated={(run) => updateDetail({ kind: "discovery", run })}
                  onClose={closeDetail}
                  onConversation={onConversation}
                />
              </Suspense>
            )}
          </div>
        )}
      </div>
    </main>
  );
}
