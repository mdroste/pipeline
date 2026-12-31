// The reviewed document: its original pages, or the text the reviewers read.
// The original is the saved PDF or, if it cannot open, the saved page images.
import {
  lazy,
  Suspense,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import { artifactClient } from "../../lib/artifactClient";
import type { ArtifactEntry, RunManifest } from "../../lib/artifactTypes";
import { Button, PaneToolbar, SegmentedControl, Spinner } from "../../ui";
import { PageBrowser } from "./PageNavigator";
import { SourceReadingButtons } from "./SourceReading";
import {
  paperPdf,
  paperSelection,
  paperText,
  type SourcesPlace,
} from "./sources";

const PdfReader = lazy(() => import("../file-workspace/PdfReader"));

export default function PaperView({
  runId,
  manifest,
  place,
  selected,
  visit,
  previews,
  canRetry,
  onPdfFailure,
  hidden,
  onSelect,
  children,
}: {
  runId: string;
  manifest: RunManifest;
  /** Where the paper was last shown; kept while another source is open. */
  place: Extract<SourcesPlace, { kind: "paper" }>;
  selected: string;
  visit: number;
  previews: boolean;
  canRetry: boolean;
  onPdfFailure: (pdf: ArtifactEntry | null) => void;
  hidden: boolean;
  onSelect: (selection: string) => void;
  /** The page image or text the selection opened. */
  children: ReactNode;
}) {
  const pdf = paperPdf(manifest);
  const text = paperText(manifest);
  const original = paperSelection(manifest);
  const page = place.mode === "original" ? place.page : null;
  // One object per visit, so a link to the same page goes back to it.
  const reveal = useMemo(
    () => (page && !hidden ? { page } : null),
    [page, hidden, visit],
  );
  const load = useMemo(
    () => () =>
      artifactClient.pdfRaw(runId, pdf?.rel_path).catch((error) => {
        onPdfFailure(pdf);
        throw error;
      }),
    [pdf, runId, onPdfFailure],
  );
  const modes = text && original && original !== text && (
    <SegmentedControl
      label="Show the paper as"
      value={place.mode}
      onChange={(mode) => onSelect(mode === "text" ? text : original)}
      options={[
        { value: "original", label: "Original" },
        { value: "text", label: "Extracted text" },
      ]}
    />
  );
  const showPdf = !!pdf && !previews && place.mode === "original";
  const [visitedPdf, setVisitedPdf] = useState(false);
  useEffect(() => {
    if (showPdf && !hidden) setVisitedPdf(true);
  }, [showPdf, hidden]);
  const pages: ArtifactEntry[] = manifest.artifacts.filter(
    ({ group }) => group === "pages",
  );
  return (
    <div
      className={hidden ? "hidden" : "flex h-full min-h-0 flex-col"}
      aria-hidden={hidden || undefined}
    >
      {pdf && !previews && (visitedPdf || (showPdf && !hidden)) && (
        // Kept while the text is shown, so the reader holds its place.
        <div className={showPdf ? "min-h-0 flex-1" : "hidden"}>
          <Suspense fallback={<Spinner label="Loading PDF reader…" />}>
            <PdfReader
              documentKey={`${runId}:${pdf.rel_path}`}
              title={pdf.label}
              initialPage={page ?? undefined}
              load={load}
              reveal={reveal}
              toolbarExtra={modes}
            />
          </Suspense>
        </div>
      )}
      {!showPdf && !hidden && (
        <>
          <PaneToolbar>
            {place.mode === "original" &&
              (pages.length > 0 || !!manifest.page_artifacts?.count) && (
                <div className="w-40">
                  <PageBrowser
                    items={pages}
                    index={manifest.page_artifacts}
                    selected={selected}
                    onSelect={onSelect}
                  />
                </div>
              )}
            <span className="flex-1" />
            {canRetry && place.mode === "original" && (
              <Button size="sm" onClick={() => onPdfFailure(null)}>
                Retry PDF
              </Button>
            )}
            <SourceReadingButtons />
            {modes}
          </PaneToolbar>
          <div className="min-h-0 flex-1 overflow-auto">{children}</div>
        </>
      )}
    </div>
  );
}
