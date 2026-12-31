// A review's sources: the paper, its figures and tables, every saved file, and
// each reviewer's work. Reads stay behind the run-owned client, and what is on
// screen follows one selection (artifact-explorer/sources.ts).
// A compact explorer is the source pane beside the findings: it shows only the
// requested file, never the sources list or file tabs.
import { lazy, Suspense, useCallback, useMemo, useRef, useState } from "react";
import type { ArtifactExplorerProps, RunExhibit } from "../lib/artifactTypes";
export type {
  ArtifactContent,
  ArtifactExplorerPreload,
  ArtifactSelectionRequest,
  ArtifactSelectionTarget,
  RunManifest,
  SourceReturn,
} from "../lib/artifactTypes";
import { artifactFileAdapter } from "../lib/fileWorkspaceClient";
import { readableDocument } from "../lib/htmlTables";
import RunMarkdown from "./file-workspace/RunMarkdown";
import ReportViewer from "./ReportViewer";
import { Viewer } from "./artifact-explorer/ArtifactViewer";
import {
  ExhibitDetail,
  ExhibitGallery,
} from "./artifact-explorer/ExhibitViews";
import FilesView from "./artifact-explorer/FilesView";
import PaperView from "./artifact-explorer/PaperView";
import ReviewerView from "./artifact-explorer/ReviewerView";
import SourcesNav from "./artifact-explorer/SourcesNav";
import useArtifactSelection from "./artifact-explorer/useArtifactSelection";
import { useExhibits, usePictures } from "./artifact-explorer/useExhibits";
import { comparableProducer } from "./artifact-explorer/grouping";
import { pageSelection } from "./artifact-explorer/navigation";
import {
  FIGURES,
  FILES,
  TABLES,
  exhibitSelection,
  fileLabel,
  placeOf,
  resultCounts,
  reviewersOf,
  type SourcesPlace,
} from "./artifact-explorer/sources";
import { Button, Notice, PaneToolbar, Spinner } from "../ui";
import {
  BackButton,
  QuoteBar,
  SourceTitle,
} from "./artifact-explorer/SourceBars";
import {
  SourceReader,
  SourceReading,
  SourceReadingButtons,
} from "./artifact-explorer/SourceReading";
const FileWorkspace = lazy(() => import("./file-workspace/FileWorkspace"));

const NO_EXHIBITS: RunExhibit[] = [];
const NO_STEPS: NonNullable<ArtifactExplorerProps["stepOutputs"]> = [];

/** What a figure or reviewer is called in the way back to it. */
function placeName(place: SourcesPlace): string | null {
  if (place.kind === "exhibit")
    return place.exhibit.label || place.exhibit.title;
  return place.kind === "reviewer" ? place.reviewer.label : null;
}

export default function ArtifactExplorer({
  runId,
  fallbackMarkdown,
  preload = null,
  selectionRequest = null,
  compact = false,
  returnTo = null,
  stepOutputs = NO_STEPS,
}: ArtifactExplorerProps) {
  const {
    fileTab,
    visit,
    previews,
    canRetry,
    setFailedPdf,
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
    selectArtifact,
    goBackTo,
    entry,
    quote,
  } = useArtifactSelection({ runId, preload, selectionRequest, compact });
  const listed = useExhibits(
    runId,
    !compact || selected.startsWith("artifacts/figures/"),
  );
  const exhibits = listed ?? NO_EXHIBITS;
  const loadPicture = usePictures(runId, manifest);
  const reviewers = useMemo(() => {
    // A step its condition skipped wrote only a note that it was skipped.
    const skipped = stepOutputs
      .filter((step) => step.skipped)
      .map(({ step_id }) => comparableProducer(step_id));
    return manifest
      ? reviewersOf(manifest).filter(({ key }) => !skipped.includes(key))
      : [];
  }, [manifest, stepOutputs]);
  const counts = useMemo(() => resultCounts(stepOutputs), [stepOutputs]);
  const place = useMemo<SourcesPlace>(
    () =>
      manifest
        ? placeOf(selected, manifest, reviewers, exhibits)
        : { kind: "files" },
    [exhibits, manifest, reviewers, selected],
  );
  // The paper stays open behind the other sources, so coming back to it does
  // not read the PDF again.
  const paper = useRef<Extract<SourcesPlace, { kind: "paper" }> | null>(null);
  if (!manifest) paper.current = null;
  else if (place.kind === "paper") paper.current = place;
  const isPaper = place.kind === "paper";
  const shown = useMemo(
    () =>
      isPaper && content?.text
        ? { ...content, text: readableDocument(content.text) }
        : content,
    [content, isPaper],
  );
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
  // A choice in the list or a preview shows that source, so it leaves the
  // file tabs, which would otherwise cover it.
  const showArtifact = useCallback(
    (next: string) => {
      setFileTab(null);
      selectArtifact(next);
    },
    [selectArtifact, setFileTab],
  );
  const showPage = useCallback(
    (page: number) => showArtifact(pageSelection(page)),
    [showArtifact],
  );

  // Graceful degradation: no manifest → plain report view.
  if (manifestError) {
    return (
      <div className="flex h-full min-h-0 flex-col">
        <Notice
          tone="error"
          role="alert"
          className="m-4 shrink-0"
          title="Couldn’t load this review’s sources."
          action={
            <Button size="sm" onClick={retryManifest}>
              Retry
            </Button>
          }
        >
          <p>{manifestError}</p>
        </Notice>
        {fallbackMarkdown && (
          <SourceReading>
            <section
              aria-label="Saved report text"
              className="flex min-h-0 flex-1 flex-col"
            >
              <PaneToolbar>
                <SourceTitle>Saved report text</SourceTitle>
                {!compact && <SourceReadingButtons />}
              </PaneToolbar>
              <div className="min-h-0 flex-1">
                <SourceReader>
                  <ReportViewer
                    markdown={fallbackMarkdown}
                    initialContentsOpen={false}
                  />
                </SourceReader>
              </div>
            </section>
          </SourceReading>
        )}
      </div>
    );
  }
  if (!manifest) return <Spinner label="Loading sources…" />;

  // From a figure or a finding to its page, and back.
  const origin =
    place.kind === "paper" && !returnTo
      ? selectionHistory
          .map((earlier) => placeOf(earlier, manifest, reviewers, exhibits))
          .map(({ kind }) => kind !== "paper")
          .lastIndexOf(true)
      : -1;
  const originName =
    origin >= 0
      ? placeName(
          placeOf(selectionHistory[origin], manifest, reviewers, exhibits),
        )
      : null;
  const isFile = !compact && (place.kind === "file" || !!fileTab);
  const openName = entry && fileLabel(entry);

  const loaded = loadError ? (
    <Notice tone="error" className="m-6">
      Couldn’t read this file. {loadError}
    </Notice>
  ) : !selected ? null : content ? (
    <RunMarkdown
      runId={runId}
      path={selected}
      onOpen={(location) => setFileTab(location)}
    >
      {place.kind === "reviewer" && !compact ? (
        <ReviewerView
          key={place.reviewer.key}
          reviewer={place.reviewer}
          selected={selected}
          content={content}
          onSelect={showArtifact}
          onPage={showPage}
          highlightQuote={quote}
          onQuoteResult={onQuoteResult}
        />
      ) : (
        <Viewer
          runId={runId}
          entry={entry}
          content={shown ?? content}
          artifacts={manifest.artifacts}
          pageArtifacts={manifest.page_artifacts}
          onSelectArtifact={showArtifact}
          highlightQuote={quote}
          onQuoteResult={onQuoteResult}
        />
      )}
    </RunMarkdown>
  ) : (
    <Spinner label={`Loading ${openName ?? "file"}…`} />
  );

  const view = () => {
    if (place.kind === "gallery")
      return listed ? (
        <ExhibitGallery
          key={place.exhibits}
          exhibits={listed.filter(({ kind }) => kind === place.exhibits)}
          load={loadPicture}
          onOpen={({ id }) => showArtifact(exhibitSelection(id))}
        />
      ) : (
        <Spinner
          label={`Loading ${place.exhibits === "figure" ? "figures" : "tables"}…`}
        />
      );
    if (place.kind === "exhibit") {
      const { exhibit } = place;
      return (
        <ExhibitDetail
          exhibit={exhibit}
          siblings={exhibits.filter(({ kind }) => kind === exhibit.kind)}
          load={loadPicture}
          bare={compact}
          onOpen={({ id }) => showArtifact(exhibitSelection(id))}
          onList={() =>
            showArtifact(exhibit.kind === "figure" ? FIGURES : TABLES)
          }
          onPage={showPage}
        />
      );
    }
    if (place.kind === "files" && !compact)
      return (
        <FilesView
          runId={runId}
          manifest={manifest}
          reviewers={reviewers}
          onSelect={showArtifact}
        />
      );
    if (place.kind === "paper" && !compact) return null;
    return <div className="h-full overflow-auto">{loaded}</div>;
  };

  return (
    <SourceReading>
      <div className="flex h-full min-h-0">
        {!compact && (
          <SourcesNav
            open={navigationOpen}
            setOpen={setNavigationOpen}
            manifest={manifest}
            place={place}
            exhibits={listed}
            reviewers={reviewers}
            findingCounts={counts}
            onSelect={showArtifact}
          />
        )}
        <div className="flex min-w-0 flex-1 flex-col">
          {(returnTo || originName || isFile) && (
            <PaneToolbar>
              {returnTo && (
                <BackButton
                  label={returnTo.label}
                  onClick={returnTo.onReturn}
                />
              )}
              {originName && (
                <BackButton
                  label={`Back to ${originName}`}
                  onClick={() => goBackTo(origin)}
                />
              )}
              {isFile && (
                <>
                  <BackButton
                    label="All files"
                    onClick={() => showArtifact(FILES)}
                  />
                  <SourceTitle>{openName}</SourceTitle>
                  {!fileTab && <SourceReadingButtons />}
                  <Button
                    size="sm"
                    onClick={() =>
                      setFileTab(fileTab ? null : { path: selected })
                    }
                  >
                    {fileTab ? "Return to file preview" : "Open in tabs"}
                  </Button>
                </>
              )}
            </PaneToolbar>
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
          <div className={fileTab ? "hidden" : "min-h-0 flex-1"}>
            {!compact && paper.current && (
              <PaperView
                key={runId}
                runId={runId}
                manifest={manifest}
                place={paper.current}
                selected={selected}
                visit={visit}
                previews={previews}
                canRetry={canRetry}
                onPdfFailure={setFailedPdf}
                hidden={place.kind !== "paper"}
                onSelect={showArtifact}
              >
                {loaded}
              </PaperView>
            )}
            {view()}
          </div>
        </div>
      </div>
    </SourceReading>
  );
}
