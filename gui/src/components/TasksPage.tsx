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
import { subscribeNative } from "../lib/nativeEvents";
import { taskClient } from "../lib/taskClient";
import { type Schedule, type TaskRun } from "../lib/taskTypes";
import {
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
import RepairNotice, { type StorageIssue } from "./tasks/RepairNotice";
import { controlAutomation, type RowControl } from "./tasks/rowActions";
import { KEEP_RUNNING } from "./tasks/KeepRunning";
import { confirmDelete, confirmStop } from "./tasks/shared";
import PageHeader from "../ui/PageHeader";
import Button from "../ui/Button";
import EmptyState from "../ui/EmptyState";
import Notice from "../ui/Notice";
import Tabs from "../ui/Tabs";
import AutomationFilters from "./tasks/AutomationFilters";
import Skeleton from "../ui/Skeleton";
import {
  RunPane,
  LoadingRun,
  newestRun,
  runTitle,
  type RunSelection,
  type RunRequest,
} from "./tasks/RunPane";
import { Icon } from "../ui/icons";
import ProjectBreadcrumb from "./ProjectBreadcrumb";
import useRouteSnapshot from "../hooks/useRouteSnapshot";
import { router, type AutomationView } from "../lib/router";
import { useNavRailSlot } from "./nav-rail/navRailSlot";
import "./TasksPage.css";
import ClaudeSignInWarning from "./ClaudeSignInWarning";
import type { DepsReport } from "../lib/settingsTypes";
const MissionDetail = lazy(() => import("./research-missions/Detail"));
const DiscoveryDetail = lazy(() => import("./self-discovery/Detail"));
import {
  NO_FILTERS,
  useAutomationFilters,
  type Filters,
} from "./tasks/useAutomationFilters";
import useProjectNames from "./tasks/useProjectNames";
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
  const { filters, queried, changeFilters } = useAutomationFilters();
  const projects = useProjectNames();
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
  // Clearing the final filter must keep the search field mounted until the
  // unfiltered list returns, even when the last search matched nothing.
  const [lastListFiltered, setLastListFiltered] = useState(false);
  const [runs, setRuns] = useState<AutomationSummary[]>([]);
  const [schedules, setSchedules] = useState<Schedule[]>([]);
  const [pane, setPane] = useState<RunSelection | null>(null);
  const [keyboardOpen, setKeyboardOpen] = useState(false);
  const selected = pane?.kind === "opening" ? null : pane;
  const pending = pane?.kind === "opening" ? pane : null;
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
  const [issues, setIssues] = useState<StorageIssue[]>([]);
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
    let detailError = "";
    // A direct link has no separate openDetail read to finish loading.
    const stopOpeningEntry = () =>
      setPane((current) =>
        current?.kind === "opening" && current.request === selectedId
          ? null
          : current,
      );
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
        // Task cleanup can remove a run a saved route still names. A
        // temporary read failure should leave both the list and draft intact.
        selectedId
          ? automationClient.get(selectedId).catch((e) => {
              const missing =
                selectedId.kind === "task" &&
                String(e).includes("Query returned no rows");
              if (!missing && !isDeletedAutomation(e))
                detailError = workbenchErrorMessage(e);
              return null;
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
          setPane(detail);
          setLoading(true);
          showView("history");
          return;
        }
      }
      setIssues(diagnostics.issues);
      setRuns(rows);
      setLastListFiltered(queriedFiltered);
      setSchedules(planned);
      setRefreshError(
        (selectedId === selectedRef.current && detailError) ||
          diagnostics.error,
      );
      if (selectedId === selectedRef.current) {
        if (detail) {
          // A refresh that resolves this selection supersedes its first read.
          selectedRef.current = { kind: detail.kind, id: detail.run.id };
          setPane((current) => newestRun(current, detail));
        } else if (detailError) {
          stopOpeningEntry();
        } else {
          selectedRef.current = null;
          setPane(null);
        }
      }
    } catch (e) {
      if (
        version === refreshVersion.current &&
        selectedId === selectedRef.current
      ) {
        stopOpeningEntry();
        setRefreshError(workbenchErrorMessage(e));
      }
    } finally {
      if (version === refreshVersion.current && !changingTab) setLoading(false);
    }
    // showView only sets state, and `view` is what it compares against.
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [view, offset, queried, queriedFiltered]);
  useLayoutEffect(() => {
    refreshVersion.current++;
    selectedRef.current = initialDiscoveryId
      ? { kind: "discovery", id: initialDiscoveryId }
      : investigationId
        ? { kind: "research", id: investigationId }
        : initialTaskId
          ? { kind: "task", id: initialTaskId }
          : null;
    followsEntry.current = Boolean(selectedRef.current && !initialView);
    setKeyboardOpen(false);
    const target = selectedRef.current;
    setPane(
      target && !opensSetup ? { kind: "opening", request: target } : null,
    );
    setCreating(opensSetup);
    if (target && schedulesPage) clearFilters();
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
    ).map((event) => subscribeNative(event, queue));
    const stopErrors = subscribeNative("tasks:error", (e) =>
      setError(e.payload),
    );
    return () => {
      disposed = true;
      refreshVersion.current++;
      if (queuedRefresh.current) clearTimeout(queuedRefresh.current);
      queuedRefresh.current = null;
      for (const stop of listeners) stop();
      stopErrors();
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
  const openKind = selected?.kind ?? pending?.request.kind;
  const openId = selected?.run.id ?? pending?.request.id;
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
    if (editedSchedules.current.size) {
      void router.navigate({ page: "tasks", create: true });
      return;
    }
    setUseEntryContext(false);
    setCreationRequest((value) => value + 1);
    setCreating(true);
    selectedRef.current = null;
    setPane(null);
    setKeyboardOpen(false);
  };
  const showDetail = (detail: AutomationDetail) => {
    followsEntry.current = false;
    selectedRef.current = { kind: detail.kind, id: detail.run.id };
    setPane((current) => newestRun(current, detail));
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
    const row = contentRef.current?.querySelector<HTMLButtonElement>(
      ".ui-list-row[data-selected]",
    );
    selectedRef.current = null;
    setPane(null);
    setKeyboardOpen(false);
    row?.focus();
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
  /** For an action whose pane may not be open to say why it failed. */
  const attempt = (action: Promise<unknown>) =>
    void action.catch((e) => setError(workbenchErrorMessage(e)));
  const control = async (run: AutomationSummary, action: RowControl) => {
    if (action === "stop" && !(await confirmStop(run.name))) return;
    await controlAutomation(run, action);
    await refresh();
  };
  const openDetail = async (request: RunRequest, keyboard = false) => {
    // Reopening the current row should not discard a half-written answer.
    if (selected?.kind === request.kind && selected.run.id === request.id) {
      const title =
        contentRef.current?.querySelector<HTMLElement>(".task-detail h2");
      if (keyboard) title?.focus({ preventScroll: true });
      title?.scrollIntoView?.({ block: "nearest" });
      return;
    }
    followsEntry.current = false;
    // Identity, including a fresh object for A → B → A, guards late reads.
    const ref = { kind: request.kind, id: request.id };
    selectedRef.current = ref;
    setKeyboardOpen(keyboard);
    setPane({ kind: "opening", request });
    try {
      const detail = await automationClient.get(ref);
      if (selectedRef.current === ref)
        setPane((current) => newestRun(current, detail));
    } catch (e) {
      if (selectedRef.current === ref)
        setPane({ kind: "opening", request, error: workbenchErrorMessage(e) });
    }
  };
  const waiting = pane && (
    <RunPane key={openKind + ":" + openId} keyboard={keyboardOpen}>
      <LoadingRun
        title={
          selected ? runTitle(selected) : pending?.request.name || "Automation"
        }
        onClose={closeDetail}
        error={pending?.error}
        onRetry={() =>
          pending && void openDetail(pending.request, keyboardOpen)
        }
      />
    </RunPane>
  );
  const detailProjectId = selected
    ? selected.kind === "task"
      ? selected.run.scope.workspaceId
      : selected.run.workspaceId
    : (pending?.request.workspaceId ??
      (route.page === "tasks" ? route.projectId : undefined));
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
      if (ok && schedulesPage) showView("active");
    });
  const showFilters =
    filtered ||
    (schedulesPage
      ? schedules.length > 0
      : runs.length > 0 || offset > 0 || lastListFiltered);
  const empty =
    !schedulesPage && lastListFiltered && !filtered ? (
      <Skeleton label="Loading automations…" lines={3} />
    ) : filtered ? (
      <EmptyState title="No matches." />
    ) : view === "scheduled" ? (
      <EmptyState
        title="No schedules yet."
        description="Choose Repeat or After an event under When as you set up an automation."
      />
    ) : view === "history" ? (
      <EmptyState title="No finished automations yet." />
    ) : (
      <EmptyState
        title="No automations running."
        description="Find finished and stopped automations in History."
      />
    );
  return (
    <main className="ui-page ui-page--split tasks-page">
      {!creating && (
        <PageHeader
          variant="compact"
          title={schedulesPage ? "Schedules" : "All automations"}
          context={
            detailProjectId && (
              <ProjectBreadcrumb
                key={detailProjectId}
                projectId={detailProjectId}
              />
            )
          }
          action={
            <>
              <Button variant="primary" size="sm" onClick={create}>
                <Icon name="plus" />
                New automation
              </Button>
              <WorkspaceMenu label="Automation options">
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
                  {KEEP_RUNNING}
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
      {!creating && (!schedulesPage || showFilters) && (
        <div className="ui-page-toolbar">
          {!schedulesPage && (
            <Tabs
              label="Automations view"
              // The toolbar draws the hairline.
              className="border-b-0 py-0"
              list={tabList}
              value={view}
              tabs={[
                { value: "active", label: "Active" },
                { value: "history", label: "History" },
              ]}
            />
          )}
          {showFilters && (
            <AutomationFilters
              key={view}
              view={view}
              filters={filters}
              projects={projects}
              update={updateFilter}
              clear={clearFilters}
            />
          )}
        </div>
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
      <div className="grid gap-3">
        <RepairNotice issues={issues} />
        {refreshError && (
          <Notice
            tone="error"
            role="alert"
            title="Couldn’t refresh automations."
            action={
              <Button size="sm" onClick={() => void refresh()}>
                Retry
              </Button>
            }
          >
            {refreshError}
          </Notice>
        )}
        {error && (
          <Notice tone="error" role="alert" onDismiss={() => setError("")}>
            {error}
          </Notice>
        )}
      </div>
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
            <div ref={contentRef} className={pane ? "ui-split" : undefined}>
              <section className="ui-list">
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
                          // Use the same edit guard and selection as a sidebar link.
                          await router.navigate({ page: "tasks", taskId: id });
                        }}
                      />
                    ))
                  ) : (
                    empty
                  )
                ) : runs.length || offset > 0 ? (
                  <>
                    {!runs.length && (
                      <EmptyState compact title="No more automations." />
                    )}
                    <AutomationRows
                      runs={runs}
                      history={view === "history"}
                      selected={
                        selected
                          ? { kind: selected.kind, id: selected.run.id }
                          : (pending?.request ?? null)
                      }
                      onOpen={(run, keyboard) => void openDetail(run, keyboard)}
                      onControl={(run, action) => attempt(control(run, action))}
                      onConversation={
                        onConversation &&
                        ((id) => attempt(Promise.resolve(onConversation(id))))
                      }
                      onDelete={(run) => attempt(remove(run, run.name))}
                    />
                    {(offset > 0 || runs.length >= 50) && (
                      <div className="ui-actions">
                        <span className="ui-muted">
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
                    )}
                  </>
                ) : (
                  empty
                )}
              </section>
              {pending && waiting}
              {selected && (
                <Suspense key={openKind + ":" + openId} fallback={waiting}>
                  <RunPane keyboard={keyboardOpen}>
                    {selected.kind === "task" && (
                      <Detail
                        key={selected.run.id}
                        run={selected.run}
                        background={background}
                        onBackgroundSetup={enableBackground}
                        onUpdated={(run) => updateDetail({ kind: "task", run })}
                        onRunAgain={(run) => {
                          const current = selectedRef.current;
                          if (
                            current?.kind !== selected.kind ||
                            current.id !== selected.run.id
                          )
                            return;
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
                    {selected.kind === "research" && (
                      <MissionDetail
                        key={selected.run.id}
                        mission={selected.run}
                        background={background}
                        onBackgroundSetup={enableBackground}
                        onUpdated={(run) =>
                          updateDetail({ kind: "research", run })
                        }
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
                    )}
                    {selected.kind === "discovery" && (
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
                    )}
                  </RunPane>
                </Suspense>
              )}
            </div>
          </div>
        </>
      )}
    </main>
  );
}
