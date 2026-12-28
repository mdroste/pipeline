// One saved Review: a header with its location, status, revisions and export,
// then Report, Findings, Sources, Details and the activity log as tabs. Findings
// is present whenever the review produced a structured list, even an empty
// one, so "no findings" never looks like "findings missing". A prose-editing
// review shows its edits in place of the written report.
import ReportNotices from "./report-workspace/ReportNotices";
import {
  reportTitle,
  splitUnexpectedPreamble,
  readableStructuredReport,
  reportBodyForPdf,
  canonicalReportProblem,
  canonicalProblemMessage,
  isLegacyReport,
  editLimitations,
  keepsListOrder,
  statusWithReportProblem,
} from "../lib/reportPresentation";
import ProvenancePanel from "./report-workspace/ProvenancePanel";
import LocalSources, { hasPageHeadings } from "./report-workspace/LocalSources";
import ReportHeader from "./report-workspace/ReportHeader";
import KeptTabPanel from "./report-workspace/KeptTabPanel";
import FindingsWithSource from "./report-workspace/FindingsWithSource";
import useEvidenceReturn from "./report-workspace/useEvidenceReturn";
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
  useRef,
  useState,
  type ReactNode,
} from "react";
import { detectReportIssues } from "../lib/issues";
import { reportExportClient } from "../lib/reportExportClient";
import { buildRunProvenance, formatRunDuration } from "../lib/runProvenance";
import { isPaperOrientation } from "../lib/reviewOrientation";
import type { PipelineReport, RunSummary } from "../lib/reviewTypes";
import { REPORT_WORKSPACE_TABS } from "../lib/productMetadata";
import { editNumbers } from "../lib/reading";
import type {
  ArtifactSelectionRequest,
  ArtifactSelectionTarget,
} from "../lib/artifactTypes";
import useRouteSnapshot from "../hooks/useRouteSnapshot";
import {
  ReportRevisionNotice,
  ReportRevisions,
} from "./report-workspace/ReportRevisions";
import {
  MissingReport,
  ReadingNotice,
} from "./report-workspace/ReportReadingPanel";
import { ArtifactLabelsContext } from "./report-viewer/artifactLabels";
import type { QuoteFilter } from "./report-workspace/quoteStatus";
import useLatexSource from "./report-workspace/useLatexSource";
import type { OpenPassage } from "./report-viewer/EditsReader";
import Button from "../ui/Button";
import EmptyState from "../ui/EmptyState";
import Notice from "../ui/Notice";
import Spinner from "../ui/Spinner";
import Tooltip from "../ui/Tooltip";
import { dateLabel } from "../lib/time";

const loadArtifactExplorer = () => import("./ArtifactExplorer");
const ArtifactExplorer = lazy(loadArtifactExplorer);
const IssuesTable = lazy(() => import("./IssuesTable"));
const ReportViewer = lazy(() => import("./ReportViewer"));
const EditsReader = lazy(() => import("./report-viewer/EditsReader"));
const PangramReader = lazy(() => import("./report-viewer/PangramReader"));
const RunLogPanel = lazy(() => import("./report-workspace/RunLogPanel"));

interface Props {
  runId?: string | null;
  markdown?: string;
  report?: PipelineReport | null;
  extractedText?: string;
  summary?: RunSummary | null;
  durationSecs?: number | null;
  onBack?: () => void;
  /** Receives the title in the header, so the window can carry the same name;
   * null once the report leaves the screen. Must be stable. */
  onTitle?: (title: string | null) => void;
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

/** A finding as reports print it: "**#3. Title**" on a line of its own. */
const PRINTED_FINDING = /^\*\*#\d+\. /m;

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
          className={`ml-1.5 rounded bg-sunken px-1.5 text-ui-meta tabular-nums ${active ? "text-ink" : "text-ink-muted"}`}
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
  onTitle,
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
  // The header's quote chip opens Findings at the quotes to check.
  const [quoteRequest, setQuoteRequest] = useState<{
    key: number;
    filter: QuoteFilter;
  } | null>(null);
  const showQuotesToCheck = useCallback(() => {
    setQuoteRequest({ key: Date.now(), filter: "needs" });
    setTab("issues");
  }, [setTab]);
  // Evidence names a saved file by the label the run's file list gives it.
  const artifactLabels = useMemo(
    () =>
      new Map(
        (runManifest?.artifacts ?? []).map((artifact) => [
          artifact.rel_path,
          artifact.label,
        ]),
      ),
    [runManifest],
  );
  const canOpenEvidence = !!runId || hasPageHeadings(extractedText);
  // Without saved page images a page citation has nothing to open. An unloaded
  // manifest proves nothing, so its chips stay live and Sources explains.
  const pagesUnavailable =
    !!runManifest &&
    !runManifest.page_artifacts &&
    !runManifest.artifacts.some((artifact) => artifact.group === "pages");
  const set = report?.products?.findings;
  const paperOrder = keepsListOrder(set);
  const {
    findingNumbers,
    findingFocus,
    openSource,
    openEvidence,
    openPassage,
    returnTo,
    clearReturn,
  } = useEvidenceReturn({
    issues,
    paperOrder,
    tab,
    setTab,
    setSourceRequest,
  });
  const openSavedSource = (relPath: string) =>
    openSource({ key: Date.now(), relPath });
  // The findings are the report, or a report of its own prints them. Either
  // way the reader attaches one only where its number and title both match.
  const review = useMemo(() => {
    if (!issues || !set || outputView !== "clean") return;
    const source = set.source_step_id?.split("/")[0];
    if (!source) return;
    const embedded = report?.products?.primary_step_id !== source;
    if (embedded && !PRINTED_FINDING.test(markdown)) return;
    return {
      findings: set,
      issues,
      embedded,
      pagesUnavailable,
      onOpenEvidence: canOpenEvidence ? openEvidence : undefined,
    };
  }, [
    issues,
    set,
    outputView,
    markdown,
    report?.products?.primary_step_id,
    pagesUnavailable,
    canOpenEvidence,
    openEvidence,
  ]);
  const edits = report?.products?.edits;
  const pangram = report?.products?.pangram;
  const latex = useLatexSource(
    runId ?? null,
    exportEnabled ? edits : null,
    runManifest,
    origin?.projectId,
    origin?.sourceEdit?.choose ? origin.sourceEdit.id : undefined,
  );
  // Without page images, the passage opens in the document's readable text.
  const openEdit = useCallback<OpenPassage>(
    (passage, edit) =>
      openPassage(
        pagesUnavailable ? { ...passage, page: undefined } : passage,
        edit,
      ),
    [openPassage, pagesUnavailable],
  );
  const readerSettings = useReaderSettingsState(
    !!review || !!edits || !!pangram,
  );
  const paperTitle =
    report && isPaperOrientation(report.orientation)
      ? (report.orientation.metadata?.title ?? "")
      : "";
  const legacyReport = isLegacyReport(report);
  const presentation = useMemo(
    () =>
      splitUnexpectedPreamble(
        readableStructuredReport(markdown, report),
        paperTitle,
        legacyReport,
      ),
    [legacyReport, markdown, paperTitle, report],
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
            readableStructuredReport(full, report),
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
  const knownTitle = report || summary ? title : null;
  useEffect(() => {
    onTitle?.(knownTitle);
    return () => onTitle?.(null);
  }, [onTitle, knownTitle]);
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
    ...(issues ? ["issues" as const] : []),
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
    clearReturn();
    setTab("sources");
  };
  const noticeNotes = Array.from(
    new Set([
      ...(loadProblem ? ["The report is incomplete. " + loadProblem] : []),
      ...(report?.failed_steps ?? []).map(
        (failure) => failure.step_label + " did not complete. " + failure.error,
      ),
      ...(edits
        ? [
            ...(edits.brief.not_read ?? []).map((section) =>
              edits.sections
                ? `${section} weren’t read.`
                : `The editors did not read ${section}.`,
            ),
            ...editLimitations(
              report?.quality?.limitations ?? [],
              !!edits.sections,
            ),
          ]
        : (report?.quality?.limitations ?? [])),
      ...(report?.quality?.coverage_notes ?? []),
      ...(report?.quality?.extraction_notes ?? []),
    ]),
  );
  // An incomplete report keeps its notices in view; the rest open from the
  // header so the report itself starts higher.
  const incomplete = Boolean(loadProblem || report?.failed_steps?.length);
  const headerNotices = {
    notes: noticeNotes,
    critical: Boolean(
      edits ? noticeNotes.length : report?.quality?.limitations?.length,
    ),
    onSources: runId ? openAgentReports : undefined,
  };
  const runFacts = provenance
    ? [
        provenance.model_summary,
        formatRunDuration(provenance.duration_secs),
        provenance.started ? dateLabel(provenance.started) : "",
      ].filter((fact) => fact && fact !== "—")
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

  // Memoized so the reader, which is memoized too, skips unrelated renders.
  const loadRemainingRef = useRef(loadRemaining);
  loadRemainingRef.current = loadRemaining;
  const readingNotice = useMemo(
    () => (
      <ReadingNotice
        outputView={outputView}
        setOutputView={setOutputView}
        preamble={!!presentation.preamble}
        truncated={markdownTruncated}
        fullLoading={fullLoading}
        fullError={fullError}
        loadRemaining={() => void loadRemainingRef.current()}
      />
    ),
    [
      outputView,
      presentation.preamble,
      markdownTruncated,
      fullLoading,
      fullError,
    ],
  );
  const reportViewer = (
    <ReaderSettingsContext.Provider value={readerSettings}>
      <ReportViewer
        markdown={visibleMarkdown}
        review={review}
        hideLeadingTitle={outputView === "clean"}
        notice={readingNotice}
      />
    </ReaderSettingsContext.Provider>
  );

  // Find and the reading settings sit in the tab row, so they appear only
  // while a report is on screen to apply them to.
  const readableReport =
    !!edits || !!pangram || (!reportProblem && !!markdown.trim());
  // The Sources tab, or the compact pane beside the findings.
  const sourcesView = (
    request: ArtifactSelectionRequest | null,
    compact: boolean,
  ) =>
    runId ? (
      <ArtifactExplorer
        runId={runId}
        fallbackMarkdown={markdown}
        stepOutputs={report?.step_outputs}
        selectionRequest={request}
        compact={compact}
        returnTo={compact ? null : returnTo}
      />
    ) : report ? (
      <LocalSources
        ReportViewer={ReportViewer}
        extractedText={extractedText ?? ""}
        report={report}
        selectionRequest={request}
        compact={compact}
        returnTo={compact ? null : returnTo}
      />
    ) : (
      <EmptyState
        title="No source material."
        description="This report has no saved document or responses to show."
      />
    );
  const panelContent = (id: WorkspaceTab) => {
    if (id === "issues")
      return (
        issues && (
          <FindingsWithSource
            openInSources={openEvidence}
            findingNumber={(issue) => findingNumbers.get(issue.id)}
            renderSource={(request) => sourcesView(request, true)}
            table={(onOpenEvidence) => (
              <IssuesTable
                quoteRequest={quoteRequest}
                documentPath={runManifest?.input_path}
                initialFindingId={findingId}
                exportEnabled={exportEnabled}
                issues={issues}
                runId={runId ?? null}
                onOpenEvidence={canOpenEvidence ? onOpenEvidence : undefined}
                pagesUnavailable={pagesUnavailable}
                paperOrder={paperOrder}
                focusRequest={findingFocus}
              />
            )}
          />
        )
      );
    if (id === "provenance")
      return (
        provenance && (
          <div className="h-full">
            <ProvenancePanel
              report={report ?? undefined}
              runManifest={runManifest}
              onOpenSource={openSavedSource}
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
            onOpenSource={openSavedSource}
          />
        </div>
      );
    if (id === "sources")
      return <div className="h-full">{sourcesView(sourceRequest, false)}</div>;
    return (
      <div
        className="h-full min-h-0 overflow-hidden"
        data-review-view={outputView}
      >
        {edits ? (
          <ReaderSettingsContext.Provider value={readerSettings}>
            <EditsReader
              key={runId}
              set={edits}
              runId={runId ?? null}
              onOpen={canOpenEvidence ? openEdit : undefined}
              loadSource={latex.loadSource}
              onSource={latex.openSource}
              initialEditId={origin?.sourceEdit?.id}
              latexControl={latex.control}
            />
          </ReaderSettingsContext.Provider>
        ) : pangram ? (
          <ReaderSettingsContext.Provider value={readerSettings}>
            <PangramReader
              key={runId}
              report={pangram}
              onOpen={canOpenEvidence ? openEdit : undefined}
            />
          </ReaderSettingsContext.Provider>
        ) : reportProblem ? (
          <MissingReport
            alert
            title="No final report was produced."
            description={canonicalProblemMessage(reportProblem)}
            onSources={openAgentReports}
          />
        ) : markdown.trim() ? (
          runId ? (
            <RunMarkdown
              runId={runId}
              onOpen={(location) =>
                openSource({
                  key: Date.now(),
                  relPath: location.path,
                  ...location,
                })
              }
            >
              {reportViewer}
            </RunMarkdown>
          ) : (
            reportViewer
          )
        ) : (
          <MissingReport
            title="The final report is unavailable."
            description="Open the saved outputs to read every response, including attempts that failed checks."
            onSources={runId ? openAgentReports : undefined}
          />
        )}
      </div>
    );
  };

  if (loading) {
    return (
      <div className="ui-layout-workspace flex h-full flex-col">
        <Spinner label="Loading report…" />
      </div>
    );
  }

  if (!runId && (!report || !provenance)) {
    return (
      <div role="alert" className="flex h-full items-center justify-center p-8">
        <EmptyState
          title="Couldn't open this report."
          description="The structured report is unavailable."
          action={
            onBack && (
              <Button size="sm" onClick={onBack}>
                Back to Review history
              </Button>
            )
          }
        />
      </div>
    );
  }

  const revisionRunId =
    issues?.length &&
    (origin?.projectId ||
      summary?.input_identity?.review_handoff_id ||
      runManifest?.input_identity?.review_handoff_id)
      ? (runId ?? undefined)
      : undefined;
  return (
    <ArtifactLabelsContext.Provider value={artifactLabels}>
      <ReportRevisions projectId={origin?.projectId} runId={revisionRunId}>
        <div className="ui-layout-workspace flex h-full min-h-0 flex-col bg-surface text-ink">
          {findingId &&
            !loading &&
            report &&
            !issues?.some((issue) => issue.id === findingId) && (
              <Notice
                tone="warning"
                role="status"
                className="rounded-none border-x-0 border-t-0"
              >
                This finding is no longer in the saved report.
              </Notice>
            )}
          {notice?.(activeTab)}
          <ReportHeader
            projectId={origin?.projectId}
            onQuotes={issues?.length ? showQuotesToCheck : undefined}
            findings={issues ? { issues, paperOrder } : null}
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
                label={edits ? "Edits" : TAB_LABELS.report}
                count={edits ? (editNumbers(edits).at(-1) ?? 0) : undefined}
              />
              {issues && (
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
              {provenance ? (
                <Tooltip
                  label={[
                    provenance.workflow,
                    provenance.provider_summary,
                    provenance.model_summary,
                  ].join(" · ")}
                >
                  <span className="ml-auto min-w-0 truncate pl-2 text-ui-meta text-ink-muted">
                    {runFacts.join(" · ")}
                  </span>
                </Tooltip>
              ) : (
                <span className="ml-auto min-w-0 truncate pl-2 text-ui-meta text-ink-muted">
                  Report details unavailable · saved outputs are still
                  accessible
                </span>
              )}
            </div>
            {activeTab === "report" && readableReport && (
              <div className="flex shrink-0 items-center gap-1">
                <ReaderSettingsButtons settings={readerSettings} />
              </div>
            )}
          </div>

          <ReportRevisionNotice tab={activeTab} />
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
      </ReportRevisions>
    </ArtifactLabelsContext.Provider>
  );
}
