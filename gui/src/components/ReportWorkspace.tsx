import { Icon } from "../ui/icons";
import ReportNotices from "./report-workspace/ReportNotices";
import {
  reportTitle,
  splitUnexpectedPreamble,
  reportBodyForPdf,
  canonicalReportProblem,
  canonicalProblemMessage,
  isLegacyReport,
  statusWithReportProblem,
} from "../lib/reportPresentation";
import ProvenancePanel from "./report-workspace/ProvenancePanel";
import LocalSources, { hasPageHeadings } from "./report-workspace/LocalSources";
import ReportHeader from "./report-workspace/ReportHeader";
import KeptTabPanel from "./report-workspace/KeptTabPanel";
import useReportResources from "./report-workspace/useReportResources";
import {
  RUN_LOG_PATH,
  type LiveRunLog,
  type OutputView,
  type WorkspaceTab,
} from "./report-workspace/types";
import useTabList from "../hooks/useTabList";
import RunMarkdown from "./file-workspace/RunMarkdown";
import {
  ReaderSettingsButtons,
  ReaderSettingsContext,
  useReaderSettingsState,
} from "./report-viewer/ReaderSettings";
import {
  Fragment,
  lazy,
  useCallback,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import { detectReportIssues, type IssueEvidence } from "../lib/issues";
import { reportExportClient } from "../lib/reportExportClient";
import { buildRunProvenance, formatRunDuration } from "../lib/runProvenance";
import { isPaperOrientation } from "../lib/reviewOrientation";
import type { PipelineReport, RunSummary } from "../lib/reviewTypes";
import { REPORT_WORKSPACE_TABS } from "../lib/productMetadata";
import type {
  ArtifactSelectionRequest,
  ArtifactSelectionTarget,
} from "../lib/artifactTypes";
import ReportIssueLink from "./ReportIssueLink";
import useRouteSnapshot from "../hooks/useRouteSnapshot";
import ProjectBreadcrumb from "./ProjectBreadcrumb";

const loadArtifactExplorer = () => import("./ArtifactExplorer");
const ArtifactExplorer = lazy(loadArtifactExplorer);
const IssuesTable = lazy(() => import("./IssuesTable"));
const ReportViewer = lazy(() => import("./ReportViewer"));
const RunLogPanel = lazy(() => import("./report-workspace/RunLogPanel"));

interface Props {
  runId?: string | null;
  markdown?: string;
  report?: PipelineReport | null;
  extractedText?: string;
  summary?: RunSummary | null;
  durationSecs?: number | null;
  onBack?: () => void;
  /** Open a cited page or artifact when navigating here from a project ledger. */
  initialSourceSelection?: ArtifactSelectionTarget | null;
  /** Shown above the report header; receives the open tab. */
  notice?: (tab: WorkspaceTab) => ReactNode;
  /** Optional navigation control for an embedded guided workspace. */
  selectedTab?: WorkspaceTab;
  onTabChange?: (tab: WorkspaceTab) => void;
  /** Embedded examples can keep all file operations unavailable. */
  exportEnabled?: boolean;
  /** The log the console followed, when this run just finished here. */
  liveLog?: LiveRunLog | null;
}

const TAB_LABELS = Object.fromEntries(
  REPORT_WORKSPACE_TABS.map((tab) => [tab.id, tab.label]),
) as Record<WorkspaceTab, string>;

function TabButton({
  active,
  count,
  label,
  tabProps,
}: {
  active: boolean;
  count?: number;
  label: string;
  tabProps: React.ComponentPropsWithRef<"button">;
}) {
  return (
    <button {...tabProps} className="ui-tab">
      {label}
      {count !== undefined && (
        <span
          className={`ml-1.5 rounded bg-sunken px-1.5 text-xs tabular-nums ${active ? "text-ink" : "text-ink-muted"}`}
        >
          {count}
        </span>
      )}
    </button>
  );
}

export default function ReportWorkspace({
  runId,
  markdown: initialMarkdown = "",
  report: initialReport = null,
  extractedText,
  summary,
  durationSecs,
  onBack,
  initialSourceSelection = null,
  notice,
  selectedTab,
  onTabChange,
  exportEnabled = true,
  liveLog = null,
}: Props) {
  const location = useRouteSnapshot();
  const origin =
    location.route.page === "history" && location.route.runId === runId
      ? location.route
      : null;
  const findingId = origin?.findingId;
  const [localTab, setLocalTab] = useState<WorkspaceTab>(
    initialSourceSelection ? "sources" : "report",
  );
  const tab = selectedTab ?? localTab;
  const setTab = useCallback(
    (next: WorkspaceTab) => {
      setLocalTab(next);
      onTabChange?.(next);
    },
    [onTabChange],
  );
  const [sourceRequest, setSourceRequest] =
    useState<ArtifactSelectionRequest | null>(
      initialSourceSelection
        ? { key: Date.now(), ...initialSourceSelection }
        : null,
    );

  const [outputView, setOutputView] = useState<OutputView>("clean");
  const {
    report,
    markdown,
    markdownTruncated,
    fullLoading,
    fullError,
    loadRemaining,
    loading,
    reportError,
    markdownError,
    runManifest,
  } = useReportResources({
    runId,
    initialReport,
    initialMarkdown,
    initialSourceSelection,
    setSourceRequest,
    setTab,
    setOutputView,
  });

  const issues = useMemo(
    () => (report ? detectReportIssues(report) : null),
    [report],
  );
  useEffect(() => {
    if (findingId && issues?.length) setTab("issues");
  }, [findingId, location.revision, issues, setTab]);
  const canOpenEvidence = !!runId || hasPageHeadings(extractedText);
  // Without saved page images a page citation has nothing to open. An unloaded
  // manifest proves nothing, so its chips stay live and Sources explains.
  const pagesUnavailable =
    !!runManifest &&
    !runManifest.page_artifacts &&
    !runManifest.artifacts.some((artifact) => artifact.group === "pages");
  const openEvidence = useCallback(
    (evidence: IssueEvidence) => {
      if (!evidence.page && !evidence.artifactPath) return;
      setSourceRequest({
        key: Date.now(),
        page: evidence.page,
        relPath: evidence.artifactPath,
        line: evidence.lineStart,
      });
      setTab("sources");
    },
    [setTab],
  );
  const set = report?.products?.findings;
  const review = useMemo(() => {
    if (!issues || !set || outputView !== "clean") return;
    const source = set.source_step_id?.split("/")[0];
    if (
      !source ||
      report?.products?.primary_step_id !== source ||
      (!set.paper_review && source !== "auto_validate")
    )
      return;
    return {
      findings: set,
      issues,
      pagesUnavailable,
      onOpenEvidence: canOpenEvidence ? openEvidence : undefined,
    };
  }, [
    issues,
    set,
    outputView,
    report?.products?.primary_step_id,
    pagesUnavailable,
    canOpenEvidence,
    openEvidence,
  ]);
  const readerSettings = useReaderSettingsState(!!review);
  const paperTitle =
    report && isPaperOrientation(report.orientation)
      ? (report.orientation.metadata?.title ?? "")
      : "";
  const legacyReport = isLegacyReport(report);
  const presentation = useMemo(
    () => splitUnexpectedPreamble(markdown, paperTitle, legacyReport),
    [legacyReport, markdown, paperTitle],
  );
  const visibleMarkdown =
    outputView === "clean" ? presentation.clean : markdown;
  const reportProblem = useMemo(
    () => canonicalReportProblem(report, presentation.clean),
    [presentation.clean, report],
  );
  const pdfMarkdown = useMemo(
    () => reportBodyForPdf(presentation.clean),
    [presentation.clean],
  );
  // On screen a long report is cut, so an export reads the saved file instead.
  const loadFullReport =
    runId && markdownTruncated
      ? async () => {
          const full = await reportExportClient.fullReport({ runId });
          const { clean } = splitUnexpectedPreamble(
            full,
            paperTitle,
            legacyReport,
          );
          return { markdown: full, pdfMarkdown: reportBodyForPdf(clean) };
        }
      : undefined;
  const provenance = useMemo(() => {
    if (!report) return null;
    const built = buildRunProvenance({
      report,
      summary,
      manifest: runManifest,
      runId,
      durationSecs,
    });
    return {
      ...built,
      status: statusWithReportProblem(built.status, reportProblem),
    };
  }, [durationSecs, report, reportProblem, runId, runManifest, summary]);
  const title = reportTitle(report, summary);
  const loadProblem = [reportError, markdownError].filter(Boolean).join(" · ");
  const reportedStatus =
    report?.quality?.status ||
    provenance?.status ||
    runManifest?.status ||
    (report?.failed_steps?.length || loadProblem ? "partial" : "done");
  const status = statusWithReportProblem(reportedStatus, reportProblem);
  const savedLog = !!runManifest?.artifacts.some(
    (artifact) => artifact.rel_path === RUN_LOG_PATH,
  );
  const hasRunLog = (liveLog?.logs.length ?? 0) > 0 || (!!runId && savedLog);
  const availableTabs: WorkspaceTab[] = [
    "report",
    ...(issues && issues.length > 0 ? ["issues" as const] : []),
    "sources",
    ...(provenance ? ["provenance" as const] : []),
    ...(hasRunLog ? ["runlog" as const] : []),
  ];
  const openAgentReports = () => {
    const first = runManifest?.artifacts.find(
      (artifact) => artifact.group === "agent_response",
    );
    if (first) {
      setSourceRequest({ key: Date.now(), relPath: first.rel_path });
    }
    setTab("sources");
  };
  const noticeNotes = Array.from(
    new Set([
      ...(loadProblem ? ["The report is incomplete. " + loadProblem] : []),
      ...(report?.failed_steps ?? []).map(
        (failure) => failure.step_label + " did not complete. " + failure.error,
      ),
      ...(report?.quality?.limitations ?? []),
      ...(report?.quality?.coverage_notes ?? []),
      ...(report?.quality?.extraction_notes ?? []),
    ]),
  );
  // An incomplete report keeps its notices in view; the rest open from the
  // header so the report itself starts higher.
  const incomplete = Boolean(loadProblem || report?.failed_steps?.length);
  const headerNotices = {
    notes: noticeNotes,
    critical: Boolean(report?.quality?.limitations?.length),
    onSources: runId ? openAgentReports : undefined,
  };
  const runFacts = provenance
    ? [
        provenance.model_summary,
        formatRunDuration(provenance.duration_secs),
        provenance.started
          ? new Date(provenance.started).toLocaleDateString(undefined, {
              day: "numeric",
              month: "short",
              year: "numeric",
            })
          : "",
      ].filter((fact) => fact && fact !== "—" && fact !== "Invalid Date")
    : [];
  const tabList = useTabList(availableTabs, tab, setTab);
  const activeTab = availableTabs.includes(tab) ? tab : "report";
  // Tabs opened since this report loaded. Their panels stay mounted; a newly
  // loaded report starts over with fresh panels.
  const [panels, setPanels] = useState({
    runId,
    report,
    generation: 0,
    visited: [activeTab],
  });
  if (panels.runId !== runId || panels.report !== report) {
    setPanels({
      runId,
      report,
      generation: panels.generation + 1,
      visited: [activeTab],
    });
  } else if (!panels.visited.includes(activeTab)) {
    setPanels({ ...panels, visited: [...panels.visited, activeTab] });
  }

  const reportViewer = (
    <ReaderSettingsContext.Provider value={readerSettings}>
      <ReportViewer
        markdown={visibleMarkdown}
        review={review}
        hideLeadingTitle={outputView === "clean"}
      />
    </ReaderSettingsContext.Provider>
  );
  // Find and the reading settings sit in the tab row, so they appear only
  // while a report is on screen to apply them to.
  const readableReport = !reportProblem && !!markdown.trim();
  const panelContent = (id: WorkspaceTab) => {
    if (id === "issues")
      return (
        issues && (
          <div className="h-full overflow-auto">
            <IssuesTable
              initialFindingId={findingId}
              exportEnabled={exportEnabled}
              issues={issues}
              runId={runId ?? null}
              onOpenEvidence={canOpenEvidence ? openEvidence : undefined}
              pagesUnavailable={pagesUnavailable}
            />
          </div>
        )
      );
    if (id === "provenance")
      return (
        provenance && (
          <div className="h-full">
            <ProvenancePanel
              report={report ?? undefined}
              authorNote={runManifest?.author_note}
              provenance={provenance}
              quality={report?.quality}
              status={status}
            />
          </div>
        )
      );
    if (id === "runlog")
      return (
        <div className="h-full">
          <RunLogPanel
            runId={runId}
            live={liveLog}
            savedLog={savedLog}
            provenance={provenance}
            report={report}
            runManifest={runManifest}
            onOpenSource={(relPath) => {
              setSourceRequest({ key: Date.now(), relPath });
              setTab("sources");
            }}
          />
        </div>
      );
    if (id === "sources")
      return (
        <div className="h-full">
          {runId ? (
            <ArtifactExplorer
              runId={runId}
              fallbackMarkdown={markdown}
              deferInitialArtifact
              selectionRequest={sourceRequest}
            />
          ) : report ? (
            <LocalSources
              ReportViewer={ReportViewer}
              extractedText={extractedText ?? ""}
              report={report}
              selectionRequest={sourceRequest}
            />
          ) : (
            <div className="flex h-full items-center justify-center p-8 text-sm text-gray-500 dark:text-gray-400">
              No local source material is available.
            </div>
          )}
        </div>
      );
    return (
      <div className="h-full overflow-hidden">
        <div className="flex h-full min-h-0 flex-col">
          {(presentation.preamble || markdownTruncated || fullError) && (
            <div
              role="toolbar"
              aria-label="Report reading options"
              className="flex shrink-0 flex-wrap items-center gap-3 border-b border-line px-[var(--ui-page-gutter)] py-2 text-ui-meta"
            >
              {presentation.preamble && (
                <button
                  className="ui-button ui-button--sm"
                  onClick={() =>
                    setOutputView(outputView === "raw" ? "clean" : "raw")
                  }
                >
                  {outputView === "raw" ? "Clean view" : "Raw output"}
                </button>
              )}
              {markdownTruncated && (
                <>
                  <span className="text-ink-muted">
                    The first part of this report is loaded.
                  </span>
                  <button
                    className="ui-button ui-button--sm"
                    disabled={fullLoading}
                    onClick={() => void loadRemaining()}
                  >
                    {fullLoading ? "Loading full report…" : "Load full report"}
                  </button>
                </>
              )}
              {fullError && (
                <p role="alert" className="basis-full text-danger">
                  Couldn't load the full report. {fullError} Try again with Load
                  full report.
                </p>
              )}
            </div>
          )}
          <div className="min-h-0 flex-1 overflow-hidden">
            {reportProblem ? (
              <div className="flex h-full items-center justify-center p-8 text-center">
                <div role="alert" className="max-w-lg">
                  <div className="mx-auto flex h-10 w-10 items-center justify-center rounded-full bg-warning-soft text-warning">
                    <Icon name="warning" className="h-5 w-5" />
                  </div>
                  <p className="mt-3 font-medium text-gray-800 dark:text-gray-100">
                    No final report was produced.
                  </p>
                  <p className="mt-1 text-xs leading-relaxed text-gray-500 dark:text-gray-400">
                    {canonicalProblemMessage(reportProblem)}
                  </p>
                  <button
                    type="button"
                    onClick={openAgentReports}
                    className="mt-4 rounded border border-gray-300 px-3 py-1.5 text-ui-label font-medium text-gray-700 hover:bg-gray-100 dark:border-gray-700 dark:text-gray-200 dark:hover:bg-gray-800"
                  >
                    Inspect preserved outputs
                  </button>
                  <ReportIssueLink />
                </div>
              </div>
            ) : markdown.trim() ? (
              runId ? (
                <RunMarkdown
                  runId={runId}
                  onOpen={(location) => {
                    setSourceRequest({
                      key: Date.now(),
                      relPath: location.path,
                      ...location,
                    });
                    setTab("sources");
                  }}
                >
                  {reportViewer}
                </RunMarkdown>
              ) : (
                reportViewer
              )
            ) : (
              <div className="flex h-full items-center justify-center p-8 text-center text-sm text-gray-500 dark:text-gray-400">
                <div>
                  <p className="font-medium text-gray-700 dark:text-gray-200">
                    The final report is unavailable.
                  </p>
                  <p className="mt-1 max-w-md text-xs">
                    Open Agent reports to read all saved responses, including
                    attempts that failed checks.
                  </p>
                  {runId && (
                    <button
                      type="button"
                      onClick={openAgentReports}
                      className="mt-3 rounded border border-gray-300 px-3 py-1.5 text-ui-label font-medium hover:bg-gray-100 dark:border-gray-700 dark:hover:bg-gray-800"
                    >
                      View agent reports
                    </button>
                  )}
                </div>
              </div>
            )}
          </div>
        </div>
      </div>
    );
  };

  if (loading) {
    return (
      <div className="ui-layout-workspace flex h-full flex-col text-sm text-ink-muted">
        {origin?.projectId && (
          <ProjectBreadcrumb
            projectId={origin.projectId}
            location={findingId ? "Reviews / Finding" : "Reviews"}
          />
        )}
        <div role="status" className="flex flex-1 items-center justify-center">
          Loading report…
        </div>
      </div>
    );
  }

  if (!runId && (!report || !provenance)) {
    return (
      <div className="flex h-full items-center justify-center p-8">
        <div
          role="alert"
          className="max-w-md rounded-xl border border-danger bg-danger-soft p-4 text-sm text-danger"
        >
          <p className="font-medium">Could not open this report.</p>
          <p className="mt-1 text-xs">The structured report is unavailable.</p>
          {onBack && (
            <button
              type="button"
              onClick={onBack}
              className="mt-3 font-medium underline"
            >
              Back to history
            </button>
          )}
          <ReportIssueLink />
        </div>
      </div>
    );
  }

  return (
    <div className="ui-layout-workspace flex h-full min-h-0 flex-col bg-surface text-ink">
      {origin?.projectId && (
        <ProjectBreadcrumb
          projectId={origin.projectId}
          location={findingId ? "Reviews / Finding" : "Reviews"}
        />
      )}
      {findingId &&
        !loading &&
        report &&
        !issues?.some((issue) => issue.id === findingId) && (
          <p role="status" className="ui-notice ui-notice--warning">
            This finding is no longer available in the saved report.
          </p>
        )}
      {notice?.(activeTab)}
      <ReportHeader
        notices={incomplete ? null : headerNotices}
        exportEnabled={exportEnabled}
        onBack={onBack}
        status={status}
        title={title}
        provenance={provenance}
        report={report}
        runManifest={runManifest}
        runId={runId}
        markdown={markdown}
        pdfMarkdown={pdfMarkdown}
        loadFullReport={loadFullReport}
        extractedText={extractedText}
      />

      {incomplete && (
        <ReportNotices
          key={runId ?? title}
          notes={noticeNotes}
          reportKey={runId ?? title}
          critical
          onSources={runId ? openAgentReports : undefined}
        />
      )}
      <div className="report-tab-row flex min-h-10 shrink-0 items-center gap-1 border-b border-line bg-surface pl-[calc(var(--ui-page-gutter)-0.625rem)] pr-[var(--ui-page-gutter)]">
        <div
          role="tablist"
          aria-label="Report workspace"
          data-review-tour="report-tabs"
          className="flex min-w-0 flex-1 items-center gap-0.5 overflow-x-auto"
        >
          <TabButton
            active={tab === "report"}
            tabProps={tabList.tabProps("report")}
            label={TAB_LABELS.report}
          />
          {issues && issues.length > 0 && (
            <TabButton
              active={tab === "issues"}
              count={issues.length}
              tabProps={
                {
                  ...tabList.tabProps("issues"),
                  "data-review-tour": "report-issues",
                } as React.ComponentPropsWithRef<"button">
              }
              label={TAB_LABELS.issues}
            />
          )}
          <TabButton
            active={tab === "sources"}
            tabProps={tabList.tabProps("sources")}
            label={TAB_LABELS.sources}
          />
          {provenance && (
            <TabButton
              active={tab === "provenance"}
              tabProps={tabList.tabProps("provenance")}
              label={TAB_LABELS.provenance}
            />
          )}
          {hasRunLog && (
            <TabButton
              active={tab === "runlog"}
              tabProps={tabList.tabProps("runlog")}
              label={TAB_LABELS.runlog}
            />
          )}
          <span
            className="ml-auto min-w-0 truncate pl-2 text-ui-meta text-ink-muted"
            title={
              provenance
                ? [
                    provenance.workflow,
                    provenance.provider_summary,
                    provenance.model_summary,
                  ].join(" · ")
                : undefined
            }
          >
            {provenance
              ? runFacts.join(" · ")
              : "Report details unavailable · saved outputs are still accessible"}
          </span>
        </div>
        {activeTab === "report" && readableReport && (
          <div className="flex shrink-0 items-center gap-1">
            <ReaderSettingsButtons settings={readerSettings} />
          </div>
        )}
      </div>

      <Fragment key={panels.generation}>
        {availableTabs.map((id) => (
          <KeptTabPanel
            key={id}
            active={id === activeTab}
            panelProps={tabList.panelProps(id)}
          >
            {panels.visited.includes(id) && panelContent(id)}
          </KeptTabPanel>
        ))}
      </Fragment>
    </div>
  );
}
