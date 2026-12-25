import { addToDashboard } from "./dashboard/AddToDashboard";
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
import { listenNative } from "../lib/nativeEvents";
import { appEvents } from "../lib/appEvents";
import { taskClient } from "../lib/taskClient";
import { workspaceClient } from "../lib/workbench/workspaceClient";
import { type Schedule, type TaskRun } from "../lib/taskTypes";
import {
  AUTOMATION_STATUS_GROUPS,
  AUTOMATION_TYPES,
  automationClient,
  automationListQuery,
  automationListView,
  isDeletedAutomation,
  type AutomationRef,
  type AutomationDetail,
  type AutomationSummary,
} from "../lib/automationClient";
import { allowSchedules } from "../lib/chatgptNotes";
import { discoveryTitle } from "../lib/discoveryClient";
import NewAutomation from "./tasks/NewAutomation";
import Detail from "./tasks/Detail";
import ScheduleCard from "./tasks/ScheduleCard";
import AutomationRows from "./tasks/AutomationRows";
import { confirmDelete } from "./tasks/shared";
import PageHeader from "../ui/PageHeader";
import Button from "../ui/Button";
import EmptyState from "../ui/EmptyState";
import Notice from "../ui/Notice";
import Select from "../ui/Select";
import Skeleton from "../ui/Skeleton";
import Spinner from "../ui/Spinner";
import { Icon } from "../ui/icons";
import ProjectBreadcrumb from "./ProjectBreadcrumb";
import useRouteSnapshot from "../hooks/useRouteSnapshot";
import { router, type AutomationView } from "../lib/router";
import { useNavRailSlot } from "./nav-rail/navRailSlot";
import "./TasksPage.css";
import ReportIssueLink from "./ReportIssueLink";
import ClaudeSignInWarning from "./ClaudeSignInWarning";
import type { DepsReport } from "../lib/settingsTypes";
const MissionDetail = lazy(() => import("./research-missions/Detail"));
const DiscoveryDetail = lazy(() => import("./self-discovery/Detail"));
/** `project` holds a project's ID. */
const NO_FILTERS = { query: "", project: "", kind: "", state: "" };
type Filters = typeof NO_FILTERS;
/** Find waits for a pause in typing before it queries the list. */
const FILTER_TYPING_MS = 250;
import "./research-missions/Missions.css";
import "./self-discovery/discovery.css";
import { workbenchErrorMessage } from "../lib/workbenchError";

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
  dependencies,
  onCheckDependencies,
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
  /** The last connection check, for a sign-in about to end. */
  dependencies?: DepsReport | null;
  onCheckDependencies?: () => void;
}) {
  const { route } = useRouteSnapshot();
  const investigationId = route.page === "tasks" ? route.investigationId : null;
  // `kind` holds a type and `state` a status group; Dashboard saves the same
  // record when the list is added to it, with the project as its scope.
  const [filters, setFilters] = useState(NO_FILTERS);
  // The filters the list was asked for. Typed text reaches them after a pause;
  // every other change applies at once and takes pending text with it.
  const [queried, setQueried] = useState(NO_FILTERS);
  const latestFilters = useRef(NO_FILTERS);
  const typing = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  useEffect(() => () => clearTimeout(typing.current), []);
  const changeFilters = (change: (old: Filters) => Filters, wait = false) => {
    const next = change(latestFilters.current);
    latestFilters.current = next;
    clearTimeout(typing.current);
    setFilters(next);
    if (wait)
      typing.current = setTimeout(() => setQueried(next), FILTER_TYPING_MS);
    else setQueried(next);
  };
  const [projects, setProjects] = useState<{ id: string; name: string }[]>([]);
  useEffect(() => {
    let live = true;
    const read = () =>
      void workspaceClient
        .listWorkspaces(false)
        .then(({ workspaces }) => {
          if (live)
            setProjects(
              [...workspaces].sort((a, b) => a.name.localeCompare(b.name)),
            );
        })
        // The list still works without a project to filter by.
        .catch(() => {});
    read();
    const stop = appEvents.on("projects-changed", read);
    return () => {
      live = false;
      stop();
    };
  }, []);
  const backgroundTrigger = useRef<HTMLButtonElement>(null);
  const filtered = Object.values(filters).some(Boolean);
  const queriedFiltered = Object.values(queried).some(Boolean);
  const updateFilter = (key: keyof Filters, value: string) => {
    changeFilters((old) => ({ ...old, [key]: value }), key === "query");
    setOffset(0);
  };
  const [view, setView] = useState<AutomationView>(initialView ?? "active");
  // All automations has the Active and History tabs. Schedules is its own
  // page, opened from the sidebar; its address keeps view=scheduled.
  const views: AutomationView[] = ["active", "history"];
  const schedulesPage = view === "scheduled";
  useEffect(() => {
    if (schedulesPage) void allowSchedules();
  }, [schedulesPage]);
  // Type and status filters differ between schedules and runs, and the
  // status groups differ between Active and History.
  const showView = (id: AutomationView) => {
    setView(id);
    const scheduleChange = (id === "scheduled") !== (view === "scheduled");
    // A status group belongs to one tab; a type survives unless the schedule
    // list (with its own types) is entered or left.
    changeFilters((old) =>
      id === view
        ? old
        : { ...old, state: "", kind: scheduleChange ? "" : old.kind },
    );
    setOffset(0);
  };
  const tabList = useTabList(
    views,
    view,
    (id) => {
      void leaveSetup().then((ok) => {
        if (!ok) return;
        followsEntry.current = false;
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
  /** Schedules open for editing with changes that aren't saved. */
  const editedSchedules = useRef(new Set<string>());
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
  // A link to one automation names no list, so its state picks the tab once
  // it is read. Choosing a tab or another automation ends the wait.
  const followsEntry = useRef(Boolean(selectedRef.current && !initialView));
  const refreshVersion = useRef(0);
  const refresh = useCallback(async () => {
    const version = ++refreshVersion.current;
    const selectedId = selectedRef.current;
    let changingTab = false;
    try {
      const [rows, planned, detail] = await Promise.all([
        view === "scheduled"
          ? Promise.resolve([])
          : automationClient.list(
              view,
              offset,
              queriedFiltered
                ? {
                    ...automationListQuery(view, { ...queried, project: "" }),
                    workspaceId: queried.project,
                  }
                : undefined,
            ),
        view === "scheduled" ? taskClient.schedules() : Promise.resolve([]),
        // Task cleanup can remove a run a saved route still names, and any
        // automation can be deleted. Other research records persist, so
        // failed reads should preserve their open detail.
        selectedId
          ? automationClient.get(selectedId).catch((e) => {
              if (selectedId.kind === "task" || isDeletedAutomation(e))
                return null;
              throw e;
            })
          : Promise.resolve(null),
      ]);
      // Listing schedules can isolate a damaged row. Read its diagnostic after
      // the list completes; a diagnostic read failure must not hide healthy work.
      const diagnostics = await taskClient.issues().then(
        (issues) => ({ issues, error: "" }),
        (error) => ({ issues: [], error: workbenchErrorMessage(error) }),
      );
      if (version !== refreshVersion.current) return;
      if (
        followsEntry.current &&
        detail &&
        selectedId === selectedRef.current
      ) {
        followsEntry.current = false;
        if (
          view === "active" &&
          automationListView(detail.kind, detail.run.state) === "history"
        ) {
          // The tab change reads its own list; this one is for Active.
          changingTab = true;
          setSelected(detail);
          setLoading(true);
          showView("history");
          return;
        }
      }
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
        setRefreshError(workbenchErrorMessage(e));
    } finally {
      if (version === refreshVersion.current && !changingTab) setLoading(false);
    }
    // showView only sets state, and `view` is what it compares against.
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [view, offset, queried, queriedFiltered]);
  useEffect(() => {
    refreshVersion.current++;
    selectedRef.current = initialDiscoveryId
      ? { kind: "discovery", id: initialDiscoveryId }
      : investigationId
        ? { kind: "research", id: investigationId }
        : initialTaskId
          ? { kind: "task", id: initialTaskId }
          : null;
    followsEntry.current = Boolean(selectedRef.current && !initialView);
    setSelected(null);
    setCreating(opensSetup);
    showView(initialView ?? "active");
    setUseEntryContext(true);
    void refresh();
    // Only new entry identities replace local selection; a later refresh
    // identity refreshes through the effect below.
    // oxlint-disable-next-line react-hooks/exhaustive-deps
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
    const listeners = (
      ["tasks:changed", "missions:changed", "discovery:changed"] as const
    ).map((event) => listenNative(event, queue));
    const errors = listenNative("tasks:error", (e) => setError(e.payload));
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
      .catch((e) => setError(workbenchErrorMessage(e)));
  }, []);
  // The sidebar marks the page and the open automation, and a relaunch
  // returns to the page.
  const setRailReport = useNavRailSlot()?.setAutomations;
  const openKind = selected?.kind;
  const openId = selected?.run.id;
  useEffect(() => {
    setRailReport?.({
      view,
      creating,
      open: openKind && openId ? { kind: openKind, id: openId } : null,
    });
  }, [setRailReport, view, creating, openKind, openId]);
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
    followsEntry.current = false;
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
  /** Asks first, then deletes for good. Rejects when it couldn't. */
  const remove = async (ref: AutomationRef, name: string) => {
    if (!(await confirmDelete(name, ref.kind))) return;
    try {
      await automationClient.delete(ref);
    } catch (e) {
      // Another window deleted it first, which is what was asked for.
      if (!isDeletedAutomation(e)) throw e;
    }
    const current = selectedRef.current;
    if (current?.kind === ref.kind && current.id === ref.id) closeDetail();
    await refresh();
  };
  const openDetail = async (ref: AutomationRef) => {
    if (!(await leaveSetup())) return;
    followsEntry.current = false;
    selectedRef.current = ref;
    setSelected(null);
    setCreating(false);
    try {
      const detail = await automationClient.get(ref);
      if (selectedRef.current === ref) setSelected(detail);
    } catch (e) {
      if (selectedRef.current === ref) setError(workbenchErrorMessage(e));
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
      (!filters.project || s.scope.workspaceId === filters.project) &&
      (!filters.state || filters.state === (s.enabled ? "enabled" : "paused")),
  );
  const enableBackground = () =>
    void taskClient
      .background(true)
      .then(setBackground)
      .catch((e) => setError(workbenchErrorMessage(e)));
  const clearFilters = () => {
    changeFilters(() => NO_FILTERS);
    setOffset(0);
  };
  const leaveForList = () =>
    void leaveSetup().then((ok) => {
      if (ok) setCreating(false);
    });
  // One creation action per screen: the empty Active list offers its own
  // button, so the header leaves it out. It waits for the first load, so it
  // never appears and then vanishes.
  const headerCreate =
    !loading &&
    (filtered || view !== "active" || runs.length > 0 || offset > 0);
  const empty = filtered ? (
    <EmptyState
      title="No matches."
      action={
        <Button size="sm" onClick={clearFilters}>
          Clear filters
        </Button>
      }
    />
  ) : view === "scheduled" ? (
    <EmptyState
      title="No schedules yet."
      description="Choose Repeat under When as you set up an automation."
    />
  ) : view === "history" ? (
    <EmptyState title="No finished automations yet." />
  ) : (
    <EmptyState
      title="No automations running."
      description="Follow up on a conversation, review and revise a paper, or investigate a question while you work on something else."
      action={
        <Button variant="primary" onClick={create}>
          New automation
        </Button>
      }
    />
  );
  return (
    <main className="ui-page ui-page--index tasks-page">
      {creating ? (
        <PageHeader
          variant="standard"
          title="New automation"
          context={
            <nav className="task-location" aria-label="Location">
              <button
                type="button"
                className="ui-button ui-button--link ui-button--sm"
                onClick={leaveForList}
              >
                All automations
              </button>
              <Icon name="chevron-right" className="h-3.5 w-3.5 shrink-0" />
              <span aria-current="page">New automation</span>
            </nav>
          }
        />
      ) : (
        <PageHeader
          variant="standard"
          title={schedulesPage ? "Schedules" : "All automations"}
          context={
            detailProjectId && (
              <ProjectBreadcrumb
                projectId={detailProjectId}
                location="Automations"
              />
            )
          }
          description={
            schedulesPage
              ? "Automations that repeat on a schedule or start when something happens."
              : "Scheduled, repeated, and autonomous work across your projects."
          }
          action={
            <>
              {headerCreate && (
                <Button variant="primary" onClick={create}>
                  <Icon name="plus" />
                  New automation
                </Button>
              )}
              <WorkspaceMenu
                label="Automation options"
                triggerRef={backgroundTrigger}
              >
                <MenuItem
                  checked={background === true}
                  disabled={background === null}
                  onSelect={() =>
                    void taskClient
                      .background(background !== true)
                      .then(setBackground)
                      .catch((e) => setError(workbenchErrorMessage(e)))
                  }
                >
                  Keep running when the window closes
                </MenuItem>
                {view !== "scheduled" && (
                  <MenuItem
                    onSelect={() =>
                      void addToDashboard({
                        kind:
                          filters.kind === "discovery" ? "discovery" : "runs",
                        scope: filters.project || "all",
                        runFilter: { view, ...filters, project: "" },
                      })
                    }
                  >
                    Add this list to Dashboard
                  </MenuItem>
                )}
              </WorkspaceMenu>
            </>
          }
        />
      )}
      {!creating && (
        <>
          {!schedulesPage && (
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
            </div>
          )}
          <div
            className="ui-page-toolbar task-collection-filters"
            aria-label={
              schedulesPage ? "Filter schedules" : "Filter automations"
            }
          >
            <input
              className="ui-input"
              aria-label={
                schedulesPage ? "Search schedules" : "Search automations"
              }
              placeholder={
                schedulesPage ? "Search schedules…" : "Search automations…"
              }
              value={filters.query}
              onChange={(e) => updateFilter("query", e.target.value)}
            />
            <Select
              label="Project"
              value={filters.project}
              onChange={(project) => updateFilter("project", project)}
              options={[
                { value: "", label: "All projects" },
                ...projects.map(({ id, name }) => ({ value: id, label: name })),
              ]}
            />
            {view !== "scheduled" && (
              <Select
                label="Automation type"
                value={filters.kind}
                onChange={(kind) => updateFilter("kind", kind)}
                options={[
                  { value: "", label: "All types" },
                  ...AUTOMATION_TYPES.map((type) => ({
                    value: type.id as string,
                    label: type.label,
                  })),
                ]}
              />
            )}
            <Select
              label="Automation status"
              value={filters.state}
              onChange={(state) => updateFilter("state", state)}
              options={[
                { value: "", label: "All statuses" },
                ...(view === "scheduled"
                  ? [
                      { value: "enabled", label: "Enabled" },
                      { value: "paused", label: "Paused" },
                    ]
                  : AUTOMATION_STATUS_GROUPS[view].map((group) => ({
                      value: group.id,
                      label: group.label,
                    }))),
              ]}
            />
            {filtered && <Button onClick={clearFilters}>Clear filters</Button>}
          </div>
        </>
      )}
      {(creating || (schedulesPage && schedules.some((s) => s.enabled))) && (
        <ClaudeSignInWarning
          dependencies={dependencies}
          action={
            <Button size="sm" onClick={onCheckDependencies}>
              Check again
            </Button>
          }
        />
      )}
      {issues?.length > 0 && (
        <Notice
          tone="warning"
          title={`Automation records needing repair (${issues.length})`}
        >
          <details className="task-disclosure">
            <summary>Show records</summary>
            <ul>
              {issues.map((issue) => (
                <li key={issue.kind + issue.id}>
                  {issue.kind} {issue.id} · {issue.diagnostic}
                </li>
              ))}
            </ul>
          </details>
        </Notice>
      )}
      {refreshError && (
        <Notice
          tone="error"
          role="alert"
          title="Couldn't refresh automations."
          action={
            <Button size="sm" onClick={() => void refresh()}>
              Retry
            </Button>
          }
        >
          {refreshError} <ReportIssueLink />
        </Notice>
      )}
      {error && (
        <Notice tone="error" role="alert" onDismiss={() => setError("")}>
          {error} <ReportIssueLink />
        </Notice>
      )}
      {creating ? (
        <NewAutomation
          key={`${entryRequest}:${creationRequest}:${initialSessionId ?? ""}:${initialAutomatePath ?? ""}`}
          initialSessionId={initialSessionId}
          initialPath={useEntryContext ? initialAutomatePath : null}
          skipChooser={
            useEntryContext && Boolean(initialSessionId || initialAutomatePath)
          }
          onDirtyChange={handleDirtyChange}
          background={background}
          onBackgroundSetup={enableBackground}
          // showView clears schedule-only filters before the Active list.
          onStarted={(run) => {
            showView("active");
            select(run);
          }}
          onMissionStarted={(mission) => {
            showView("active");
            showDetail({ kind: "research", run: mission });
          }}
          onDiscoveryStarted={(run) => {
            handleDirtyChange(false);
            showView("active");
            showDetail({ kind: "discovery", run });
          }}
          onClose={leaveForList}
        />
      ) : (
        <>
          {!schedulesPage &&
            views
              .filter((id) => id !== view)
              .map((id) => <div key={id} {...tabList.panelProps(id)} hidden />)}
          <div {...(schedulesPage ? {} : tabList.panelProps(view))}>
            <div
              ref={contentRef}
              className={`tasks-content ${selected ? "tasks-content--split" : ""}`}
            >
              <section className="task-list">
                {loading ? (
                  <Skeleton label="Loading automations…" lines={4} />
                ) : view === "scheduled" ? (
                  visibleSchedules.length ? (
                    visibleSchedules.map((s) => (
                      <ScheduleCard
                        key={s.id}
                        schedule={s}
                        onDirtyChange={(dirty) => {
                          if (dirty) editedSchedules.current.add(s.id);
                          else editedSchedules.current.delete(s.id);
                          handleDirtyChange(editedSchedules.current.size > 0);
                        }}
                        onUpdated={() => void refresh()}
                        onError={setError}
                        onOpenRun={async (id) => {
                          const run = await taskClient.get(id);
                          if (!(await leaveSetup())) return;
                          // All automations, without the schedule filters.
                          showView(automationListView("task", run.state));
                          select(run);
                        }}
                      />
                    ))
                  ) : (
                    empty
                  )
                ) : runs.length || offset > 0 ? (
                  <>
                    {!runs.length && (
                      <p className="task-muted">No more automations.</p>
                    )}
                    <AutomationRows
                      runs={runs}
                      history={view === "history"}
                      selected={
                        selected
                          ? { kind: selected.kind, id: selected.run.id }
                          : null
                      }
                      onOpen={(ref) => void openDetail(ref)}
                      onDelete={(run) =>
                        void remove(run, run.name).catch((e) =>
                          setError(workbenchErrorMessage(e)),
                        )
                      }
                    />
                    <div className="task-actions">
                      <span className="task-muted">
                        {runs.length
                          ? `${offset + 1}–${offset + runs.length}`
                          : `After ${offset}`}{" "}
                        automations
                      </span>
                      {offset > 0 && (
                        <Button
                          size="sm"
                          onClick={() => setOffset(Math.max(0, offset - 50))}
                        >
                          Previous
                        </Button>
                      )}
                      {runs.length >= 50 && (
                        <Button
                          size="sm"
                          onClick={() => setOffset(offset + 50)}
                        >
                          Next
                        </Button>
                      )}
                    </div>
                  </>
                ) : (
                  empty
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
                  onRunAgain={(run) => {
                    showView("active");
                    select(run);
                  }}
                  onClose={closeDetail}
                  onConversation={onConversation}
                  onDelete={() =>
                    remove(
                      { kind: "task", id: selected.run.id },
                      selected.run.name,
                    )
                  }
                />
              )}
              {selected?.kind === "research" && (
                <Suspense fallback={<Spinner label="Loading investigation…" />}>
                  <MissionDetail
                    key={selected.run.id}
                    mission={selected.run}
                    onUpdated={(run) => updateDetail({ kind: "research", run })}
                    onClose={closeDetail}
                    onConversation={onConversation}
                    onDelete={() =>
                      remove(
                        { kind: "research", id: selected.run.id },
                        selected.run.definition.name,
                      )
                    }
                    onTask={async (id) => {
                      setView("active");
                      await openDetail({ kind: "task", id });
                    }}
                  />
                </Suspense>
              )}
              {selected?.kind === "discovery" && (
                <Suspense fallback={<Spinner label="Loading discovery…" />}>
                  <DiscoveryDetail
                    key={selected.run.id}
                    run={selected.run}
                    onUpdated={(run) =>
                      updateDetail({ kind: "discovery", run })
                    }
                    onClose={closeDetail}
                    onConversation={onConversation}
                    onDelete={() =>
                      remove(
                        { kind: "discovery", id: selected.run.id },
                        discoveryTitle(selected.run.definition.prompt),
                      )
                    }
                  />
                </Suspense>
              )}
            </div>
          </div>
        </>
      )}
    </main>
  );
}
