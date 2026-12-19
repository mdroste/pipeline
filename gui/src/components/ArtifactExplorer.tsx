import { Icon } from "../ui/icons";
// Manifest-driven Workflow artifact surface, shown to researchers as the
// review's saved outputs. Reads stay behind the run-owned client.
// A compact explorer is the source pane beside the findings: it shows only the
// requested file, never the file list or file tabs.
import { lazy, Suspense, useCallback, useMemo, useState } from "react";
import type { ArtifactExplorerProps } from "../lib/artifactTypes";
export type {
  ArtifactContent,
  ArtifactExplorerPreload,
  ArtifactSelectionRequest,
  ArtifactSelectionTarget,
  RunManifest,
  SourceReturn,
} from "../lib/artifactTypes";
import { artifactFileAdapter } from "../lib/fileWorkspaceClient";
import RunMarkdown from "./file-workspace/RunMarkdown";
import ReportViewer from "./ReportViewer";
import ArtifactTree from "./artifact-explorer/ArtifactTree";
import { Viewer } from "./artifact-explorer/ArtifactViewer";
import useArtifactSelection from "./artifact-explorer/useArtifactSelection";
import { PAGE_SELECTION_PREFIX } from "./artifact-explorer/navigation";
import ReportIssueLink from "./ReportIssueLink";
import { Button, Notice, Spinner } from "../ui";
import { QuoteBar, ReturnToFinding } from "./artifact-explorer/SourceBars";
const FileWorkspace = lazy(() => import("./file-workspace/FileWorkspace"));

export default function ArtifactExplorer({
  runId,
  fallbackMarkdown,
  deferInitialArtifact = false,
  preload = null,
  selectionRequest = null,
  compact = false,
  returnTo = null,
}: ArtifactExplorerProps) {
  const {
    fileTab,
    setFileTab,
    manifest,
    manifestError,
    retryManifest,
    selected,
    selectionHistory,
    selectionNotice,
    content,
    loadError,
    navigationOpen,
    setNavigationOpen,
    artifactsByGroup,
    selectArtifact,
    goBack,
    entry,
    quote,
  } = useArtifactSelection({
    runId,
    deferInitialArtifact,
    preload,
    selectionRequest,
    compact,
  });
  // Whether the text on screen contains the quotation; null until a text
  // view has looked, and for views that cannot mark it.
  const [quoteFound, setQuoteFound] = useState<{
    key: number;
    found: boolean;
  } | null>(null);
  const onQuoteResult = useCallback(
    (found: boolean) => quote && setQuoteFound({ key: quote.key, found }),
    [quote],
  );
  const fileAdapter = useMemo(
    () =>
      artifactFileAdapter(
        runId,
        manifest?.artifacts.map((a) => a.rel_path) ?? [],
      ),
    [runId, manifest],
  );
  // A choice in the file list or a preview shows that file, so it leaves the
  // file tabs, which would otherwise cover it.
  const showArtifact = useCallback(
    (next: string) => {
      setFileTab(null);
      selectArtifact(next);
    },
    [selectArtifact, setFileTab],
  );

  // Graceful degradation: no manifest → plain report view.
  if (manifestError) {
    return (
      <div className="h-full overflow-y-auto">
        <Notice
          tone="error"
          role="alert"
          className="m-4"
          title="Couldn’t load this review’s saved outputs."
          action={
            <Button size="sm" onClick={retryManifest}>
              Retry
            </Button>
          }
        >
          <p>{manifestError}</p>
          <ReportIssueLink />
        </Notice>
        {fallbackMarkdown && (
          <section aria-label="Saved report text">
            <p className="mx-4 text-xs text-ink-muted">
              Showing the fallback report.
            </p>
            <ReportViewer markdown={fallbackMarkdown} />
          </section>
        )}
      </div>
    );
  }
  if (!manifest) return <Spinner label="Loading saved outputs…" />;
  // Back steps through this explorer's own history of figures and pages.
  const showHistory =
    !fileTab &&
    !compact &&
    !!content &&
    (content.kind === "image" || content.kind === "pdf");
  const showFileTabsToggle =
    !compact &&
    (!!fileTab || (!!selected && !selected.startsWith(PAGE_SELECTION_PREFIX)));

  return (
    <div className="flex h-full min-h-0">
      {!compact && (
        <ArtifactTree
          navigationOpen={navigationOpen}
          setNavigationOpen={setNavigationOpen}
          manifest={manifest}
          artifactsByGroup={artifactsByGroup}
          selected={selected}
          selectArtifact={showArtifact}
        />
      )}
      {/* Viewer */}
      <div className="flex min-w-0 flex-1 flex-col">
        {(returnTo || showHistory || showFileTabsToggle) && (
          <div className="file-toolbar bg-surface">
            {returnTo && <ReturnToFinding returnTo={returnTo} />}
            {showHistory && (
              <>
                <button
                  type="button"
                  onClick={goBack}
                  disabled={selectionHistory.length === 0}
                  className="inline-flex items-center gap-1.5 font-medium"
                >
                  <Icon name="chevron-left" className="h-3.5 w-3.5" />
                  Back
                </button>
                <span className="min-w-0 truncate text-ui-meta text-ink-muted">
                  {entry?.label ?? "Figure"}
                </span>
              </>
            )}
            {showFileTabsToggle && (
              <button
                className={showHistory ? "ml-auto" : undefined}
                onClick={() => setFileTab(fileTab ? null : { path: selected })}
              >
                {fileTab ? "Return to file preview" : "Open in tabs"}
              </button>
            )}
          </div>
        )}
        {selectionNotice && (
          <Notice tone="warning" role="status" className="mx-4 my-2 shrink-0">
            {selectionNotice}
          </Notice>
        )}
        {quote && (
          <QuoteBar
            quote={quote.quote}
            found={quoteFound?.key === quote.key ? quoteFound.found : null}
          />
        )}
        {fileTab && (
          <div className="min-h-0 flex-1">
            <Suspense fallback={<Spinner label="Loading files…" />}>
              <FileWorkspace
                key={runId}
                adapter={fileAdapter}
                paths={manifest.artifacts.map((a) => a.rel_path)}
                initial={fileTab}
              />
            </Suspense>
          </div>
        )}
        <div className={fileTab ? "hidden" : "flex min-h-0 flex-1 flex-col"}>
          <div className="min-h-0 flex-1 overflow-auto">
            {loadError ? (
              <Notice tone="error" className="m-6">
                Couldn’t read this file. {loadError}
              </Notice>
            ) : !selected ? (
              <div className="flex h-full items-center justify-center p-8 text-center text-sm text-ink-muted">
                Select a file to preview it.
              </div>
            ) : content ? (
              <RunMarkdown
                runId={runId}
                path={selected}
                onOpen={(location) => setFileTab(location)}
              >
                <Viewer
                  runId={runId}
                  entry={entry}
                  content={content}
                  artifacts={manifest.artifacts}
                  pageArtifacts={manifest.page_artifacts}
                  onSelectArtifact={showArtifact}
                  highlightQuote={quote}
                  onQuoteResult={onQuoteResult}
                />
              </RunMarkdown>
            ) : (
              <Spinner label={`Loading ${entry?.label ?? "file"}…`} />
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
