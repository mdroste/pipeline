// Review history: every saved review, on the Automations page pattern. A
// page header with New review and a ⋯ menu, a toolbar of status filters,
// search and sort, then a quiet table. A row opens its report here; Compare
// diffs two reports. The report and comparison views replace the list.
import {
  readOptionalPreference,
  writeOptionalPreference,
} from "../lib/optionalPreference";
import {
  historyStatusCounts,
  NO_HISTORY_FILTERS,
  runDesign,
  selectHistoryRuns,
  type HistoryFilters,
} from "./history-page/selectors";
import WorkspaceMenu from "./WorkspaceMenu";
import { ContextMenu, useContextMenu } from "../ui/ContextMenu";
import { MenuItem, MenuLabel } from "../ui/Menu";
import RunMenuItems, { type RunMenuActions } from "./RunMenuItems";
import "../ui/page.css";
import "./history-page/history.css";
import { isRunning, hasUsage, runName } from "./history-page/presentation";
import { reviewHistoryClient } from "../lib/reviewHistoryClient";
import { Button, EmptyState, IconButton, Notice, Skeleton } from "../ui";
import PageHeader from "../ui/PageHeader";
import { Icon } from "../ui/icons";
import {
  lazy,
  Suspense,
  useCallback,
  useState,
  useEffect,
  useMemo,
} from "react";
import { router } from "../lib/router";
import useRouteSnapshot from "../hooks/useRouteSnapshot";
import { notify } from "./DialogService";
import ErrorBoundary from "./ErrorBoundary";
import ReportWorkspace from "./ReportWorkspace";
import useListScrollMemory from "./history-page/useListScrollMemory";
import ReviewHistoryTrash from "./history-page/ReviewHistoryTrash";
import { historyError, useHistoryData } from "./history-page/useHistoryData";
import useRefreshWhenRunsFinish from "./history-page/useRefreshWhenRunsFinish";
import HistoryToolbar from "./history-page/HistoryToolbar";
import HistoryTable, { type RowResume } from "./history-page/HistoryTable";
import CompareBar from "./history-page/CompareBar";
import type { RunSummary } from "../lib/reviewTypes";
import type { ArtifactSelectionTarget } from "../lib/artifactTypes";
import { appEvents } from "../lib/appEvents";
import { formatBytes } from "../lib/format";
import { couldnt } from "../lib/workbenchError";

const ComparePage = lazy(() => import("./ComparePage"));
const USAGE_PREFERENCE = "pipeline.history.usage";
const PAGE_SIZE = 25;
const BLOCKED = "A report is already being generated";

interface Props {
  onClose: () => void;
  showClose?: boolean;
  /** When set, open this run's detail view immediately (e.g. from a batch job). */
  initialRunId?: string | null;
  initialSourceSelection?: ArtifactSelectionTarget | null;
  /** Re-run a past run (reusing its captured document/orientation and steps). */
  onRerun?: (runId: string, onlyFailed: boolean) => void;
  /** Receives the open report's title, and null when none is open. */
  onReportTitle?: (title: string | null) => void;
  /** Disables Resume/Regenerate while a run or batch is already active. */
  runInProgress?: boolean;
}

export default function HistoryPage({
  onClose,
  showClose = true,
  initialRunId,
  initialSourceSelection,
  onRerun,
  onReportTitle,
  runInProgress = false,
}: Props) {
  // The Usage column is a saved view choice; a row's token breakdown opens
  // from its ⋯ menu.
  const [showUsage, setShowUsage] = useState(
    () => readOptionalPreference(USAGE_PREFERENCE) === "true",
  );
  const [usageRows, setUsageRows] = useState<ReadonlySet<string>>(new Set());
  const toggleUsageRow = (id: string) =>
    setUsageRows((previous) => {
      const next = new Set(previous);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  const toggleUsageColumn = () => {
    setShowUsage(!showUsage);
    writeOptionalPreference(USAGE_PREFERENCE, String(!showUsage));
  };
  const [filtersOpen, setFiltersOpen] = useState(false);
  const [filters, setFilters] = useState<HistoryFilters>(NO_HISTORY_FILTERS);
  const setFilter = <K extends keyof HistoryFilters>(
    key: K,
    value: HistoryFilters[K],
  ) => setFilters((current) => ({ ...current, [key]: value }));
  const clearFilters = () => setFilters(NO_HISTORY_FILTERS);
  const [sortOrder, setSortOrder] = useState("newest");
  const [pageNumber, setPageNumber] = useState(1);
  const [openRunId, setOpenRunId] = useState<string | null>(
    initialRunId ?? null,
  );
  const [openSourceSelection, setOpenSourceSelection] =
    useState<ArtifactSelectionTarget | null>(initialSourceSelection ?? null);
  // Which run's title and tags are being edited in its row.
  const [editing, setEditing] = useState<string | null>(null);
  // Compare mode: pick two runs to diff.
  const [compareMode, setCompareMode] = useState(false);
  const [compareIds, setCompareIds] = useState<string[]>([]);
  const [comparing, setComparing] = useState<[string, string] | null>(null);
  const [trashOpen, setTrashOpen] = useState(false);
  const {
    runs,
    projects,
    usage,
    loading,
    error,
    setError,
    refresh,
    refreshRequestRef,
    trashedRuns,
    trashLoading,
    refreshTrash,
    restoreRun,
    permanentlyDeleteRun,
  } = useHistoryData(setCompareIds);

  useEffect(
    () => () => {
      refreshRequestRef.current += 1;
    },
    [],
  );

  // The route can change while this page stays mounted, and App may supply
  // the cited source just after the route commits. Every committed navigation
  // to History counts, even one to the route already shown (the nav rail, an
  // Activity entry or search), so it also closes a report or comparison that
  // was opened from the list.
  const { revision } = useRouteSnapshot();
  useEffect(() => {
    setComparing(null);
    setOpenRunId(initialRunId ?? null);
    setOpenSourceSelection(initialSourceSelection ?? null);
    // initialSourceSelection has its own effect below; a navigation only
    // resets it.
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [initialRunId, revision]);
  useEffect(() => {
    setOpenSourceSelection(initialSourceSelection ?? null);
  }, [initialSourceSelection]);

  // Rows stay on screen during a reload; only the first load replaces them.
  const showLoading = loading && runs.length === 0;
  const scroll = useListScrollMemory(
    [pageNumber, JSON.stringify(filters), sortOrder].join("\0"),
    !comparing && !openRunId && !showLoading,
  );

  // Opening and closing a report stays local, but the saved route follows it
  // so the next launch shows what was on screen.
  const openRun = (runId: string) => {
    scroll.remember();
    setOpenSourceSelection(null);
    setOpenRunId(runId);
    router.remember({ page: "history", runId });
  };
  const closeRun = () => {
    setOpenRunId(null);
    setOpenSourceSelection(null);
    router.remember({ page: "history" });
  };

  const toggleCompareId = (id: string) =>
    setCompareIds((prev) =>
      prev.includes(id)
        ? prev.filter((x) => x !== id)
        : prev.length < 2
          ? [...prev, id]
          : prev,
    );

  const compareSelected = () => {
    if (compareIds.length !== 2) return;
    const [first, second] = compareIds;
    const created = (id: string) =>
      Date.parse(runs.find((run) => run.run_id === id)?.created ?? "");
    scroll.remember();
    const [a, b] = [created(first), created(second)];
    setComparing(
      Number.isFinite(a) && Number.isFinite(b) && a > b
        ? [second, first]
        : [first, second],
    );
  };

  useEffect(() => {
    void refresh();
  }, [refresh]);

  useEffect(() => {
    if (trashOpen) void refreshTrash();
  }, [trashOpen, refreshTrash]);

  /** Rereads the list, and Trash while it is open. */
  const refreshAll = useCallback(async () => {
    await refresh();
    if (trashOpen) await refreshTrash();
  }, [refresh, refreshTrash, trashOpen]);

  useRefreshWhenRunsFinish(refresh);
  // Undo can be pressed after the page it came from was closed.
  useEffect(
    () => appEvents.on("reviews-changed", () => void refreshAll()),
    [refreshAll],
  );

  const providers = useMemo(
    () =>
      Array.from(
        new Set(runs.map((run) => run.provider).filter(Boolean)),
      ).sort(),
    [runs],
  );
  const designs = useMemo(
    () => Array.from(new Set(runs.map(runDesign).filter(Boolean))).sort(),
    [runs],
  );
  // Status counts follow every other filter, so each says what it would show.
  const counts = useMemo(
    () =>
      historyStatusCounts(
        selectHistoryRuns({
          runs,
          filters: { ...filters, status: "all" },
          projects,
          sortOrder,
        }),
      ),
    [runs, filters, projects, sortOrder],
  );
  const visible = useMemo(
    () => selectHistoryRuns({ runs, filters, projects, sortOrder }),
    [runs, filters, projects, sortOrder],
  );
  const pageCount = Math.max(1, Math.ceil(visible.length / PAGE_SIZE));
  const pagedRuns = visible.slice(
    (pageNumber - 1) * PAGE_SIZE,
    pageNumber * PAGE_SIZE,
  );

  useEffect(() => {
    setPageNumber(1);
  }, [filters, sortOrder]);

  useEffect(() => {
    setPageNumber((page) => Math.min(page, pageCount));
  }, [pageCount]);

  const runMenu = useContextMenu<RunSummary>();
  const resumeFor = (r: RunSummary): RowResume | undefined =>
    onRerun && r.resumable
      ? {
          run: () => onRerun(r.run_id, true),
          blocked: runInProgress ? BLOCKED : undefined,
          description: `Continue from the last completed step with ${r.profile_name || "this review’s workflow"}.`,
        }
      : undefined;
  /** A report's actions, the same in its ⋯ menu and on right-click. A
   *  running review can't be opened, compared, resumed, regenerated, renamed
   *  or moved to Trash until it finishes. */
  const runActions = (r: RunSummary): RunMenuActions => {
    if (isRunning(r))
      return { inputPath: r.input_path || undefined, runId: r.run_id };
    const design = r.profile_name || "this review’s workflow";
    return {
      open: () => openRun(r.run_id),
      compare: () => {
        setCompareMode(true);
        setCompareIds((prev) =>
          prev.includes(r.run_id)
            ? prev
            : [...prev.slice(prev.length < 2 ? 0 : 1), r.run_id],
        );
      },
      usage: hasUsage(r)
        ? {
            shown: usageRows.has(r.run_id),
            toggle: () => toggleUsageRow(r.run_id),
          }
        : undefined,
      resume: resumeFor(r),
      regenerate: onRerun
        ? {
            run: () => onRerun(r.run_id, false),
            blocked: runInProgress ? BLOCKED : undefined,
            description: `Run ${design} again using the saved document and its prepared text.`,
          }
        : undefined,
      inputPath: r.input_path || undefined,
      runId: r.run_id,
      rename: () => setEditing(r.run_id),
      trash: () => void trashRun(r),
    };
  };

  const saveEdit = async (runId: string, title: string, tags: string[]) => {
    try {
      await reviewHistoryClient.updateMeta({ runId, title, tags });
      setEditing(null);
      void refresh();
    } catch (e) {
      setError(historyError("save the title and tags", e));
    }
  };

  const undoTrash = async (runId: string) => {
    try {
      await reviewHistoryClient.restore({ runId });
      appEvents.emit("reviews-changed", {});
    } catch (e) {
      notify(couldnt("restore the review", e), "error");
    }
  };
  /** One review goes to Trash at once, and its toast can bring it back. */
  const trashRun = async (r: RunSummary) => {
    try {
      await reviewHistoryClient.trash({ runId: r.run_id });
    } catch (e) {
      setError(historyError("move the review to Trash", e));
      return;
    }
    notify(`Moved “${runName(r)}” to Trash.`, "info", {
      label: "Undo",
      run: () => void undoTrash(r.run_id),
    });
    setCompareIds((prev) => prev.filter((id) => id !== r.run_id));
    if (openRunId === r.run_id) closeRun();
    void refreshAll();
  };

  // ── Compare view: diff two runs ──
  if (comparing) {
    return (
      <Suspense fallback={null}>
        <ComparePage
          runA={comparing[0]}
          runB={comparing[1]}
          onBack={() => setComparing(null)}
          onOpenRun={(runId) => {
            setComparing(null);
            openRun(runId);
          }}
        />
      </Suspense>
    );
  }

  // ── Detail view: browse one past run's artifacts ──
  if (openRunId) {
    const run = runs.find((r) => r.run_id === openRunId);
    return (
      // A rendering defect in one saved run must not take down History, nor
      // carry over to the next run opened.
      <ErrorBoundary
        key={openRunId}
        nested
        onBack={closeRun}
        backLabel="Back to Review history"
      >
        <ReportWorkspace
          runId={openRunId}
          summary={run}
          onBack={closeRun}
          onTitle={onReportTitle}
          initialSourceSelection={openSourceSelection}
        />
      </ErrorBoundary>
    );
  }

  // ── List view ──
  return (
    <div
      ref={scroll.listRef}
      className="ui-page review-history-page h-full overflow-auto"
    >
      <PageHeader
        title="Review history"
        variant="compact"
        action={
          <>
            <Button
              variant="primary"
              size="sm"
              onClick={() => void router.navigate({ page: "main" })}
            >
              <Icon name="plus" />
              New review
            </Button>
            <WorkspaceMenu label="More actions">
              {usage && (
                <MenuLabel>{formatBytes(usage.bytes)} on disk</MenuLabel>
              )}
              <MenuItem onSelect={toggleUsageColumn}>
                {showUsage ? "Hide usage" : "Show usage"}
              </MenuItem>
              <MenuItem
                onSelect={() => void router.navigate({ page: "projects" })}
              >
                Review collections
              </MenuItem>
              <MenuItem onSelect={() => setTrashOpen((open) => !open)}>
                {trashOpen ? "Hide Trash" : "Show Trash"}
              </MenuItem>
              <MenuItem onSelect={() => void refreshAll()}>Refresh</MenuItem>
            </WorkspaceMenu>
            {showClose && (
              <IconButton label="Close Review history" onClick={onClose}>
                <Icon name="close" />
              </IconButton>
            )}
          </>
        }
      />
      {runs.length > 0 && (
        <HistoryToolbar
          total={runs.length}
          filters={filters}
          setFilter={setFilter}
          clearFilters={clearFilters}
          counts={counts}
          matching={visible.length}
          filtersOpen={filtersOpen}
          setFiltersOpen={setFiltersOpen}
          compareMode={compareMode}
          onToggleCompare={() => {
            setCompareMode((value) => !value);
            setCompareIds([]);
          }}
          sortOrder={sortOrder}
          setSortOrder={setSortOrder}
          providers={providers}
          designs={designs}
          projects={projects}
        />
      )}

      {trashOpen && (
        <ReviewHistoryTrash
          runs={trashedRuns}
          loading={trashLoading}
          restore={restoreRun}
          remove={permanentlyDeleteRun}
        />
      )}

      {compareMode && runs.length > 0 && (
        <CompareBar
          runs={runs}
          compareIds={compareIds}
          onRemove={toggleCompareId}
          onCancel={() => {
            setCompareMode(false);
            setCompareIds([]);
          }}
          onCompare={compareSelected}
        />
      )}

      {error && (
        <Notice
          tone="error"
          role="alert"
          className="mb-4"
          onDismiss={() => setError(null)}
          action={
            error.retry && (
              <Button size="sm" onClick={error.retry}>
                Retry
              </Button>
            )
          }
        >
          <p>{error.text}</p>
        </Notice>
      )}
      {showLoading ? (
        <Skeleton label="Loading review history…" lines={6} />
      ) : !runs.length && (error || trashOpen) ? null : visible.length === 0 ? (
        <EmptyState
          title={runs.length === 0 ? "No reviews yet." : "No matches."}
          action={
            runs.length > 0 && (
              <Button onClick={clearFilters}>Clear filters</Button>
            )
          }
        />
      ) : (
        <HistoryTable
          runs={pagedRuns}
          compareMode={compareMode}
          compareIds={compareIds}
          onToggleCompare={toggleCompareId}
          showUsage={showUsage}
          usageOpen={(id) => usageRows.has(id)}
          onOpen={openRun}
          actions={runActions}
          resume={resumeFor}
          onContextMenu={runMenu.onContextMenu}
          editing={editing}
          onSaveEdit={(runId, title, tags) => void saveEdit(runId, title, tags)}
          onCancelEdit={() => setEditing(null)}
        />
      )}
      <ContextMenu
        menu={runMenu}
        label={
          runMenu.target
            ? `Actions for ${runName(runMenu.target)}`
            : "Review actions"
        }
      >
        {runMenu.target && (
          <RunMenuItems actions={runActions(runMenu.target)} />
        )}
      </ContextMenu>
      {!loading && visible.length > PAGE_SIZE && (
        <nav aria-label="Review history pages" className="review-history-pages">
          <Button
            size="sm"
            disabled={pageNumber === 1}
            onClick={() => setPageNumber((page) => page - 1)}
          >
            Previous
          </Button>
          <span>
            Page {pageNumber} of {pageCount}
          </span>
          <Button
            size="sm"
            disabled={pageNumber === pageCount}
            onClick={() => setPageNumber((page) => page + 1)}
          >
            Next
          </Button>
        </nav>
      )}
    </div>
  );
}
