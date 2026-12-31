import Notice from "../../ui/Notice";
import { lazy, Suspense, memo } from "react";
import { artifactClient } from "../../lib/artifactClient";
import type {
  ArtifactEntry,
  ArtifactContent,
  PageArtifactIndex,
} from "../../lib/artifactTypes";
import ReportViewer from "../ReportViewer";
import { IMAGE_MIME, ext } from "./format";
import { BinaryCard, CodeView, CsvView } from "./ArtifactPreviews";
import { PdfView } from "./PdfArtifactPreview";
import { DocumentBundleView } from "./DocumentBundleView";
import { SourceReader } from "./SourceReading";
import type { QuoteRequest } from "../report-viewer/quoteHighlight";
import Spinner from "../../ui/Spinner";
import { formatBytes } from "../../lib/format";
const PdfReader = lazy(() => import("../file-workspace/PdfReader"));
export const Viewer = memo(function Viewer({
  runId,
  entry,
  content,
  artifacts,
  pageArtifacts,
  onSelectArtifact,
  highlightQuote = null,
  onQuoteResult,
}: {
  runId: string;
  entry: ArtifactEntry | null;
  content: ArtifactContent;
  artifacts: ArtifactEntry[];
  pageArtifacts?: PageArtifactIndex | null;
  onSelectArtifact: (relPath: string) => void;
  /** A cited quotation to mark, where the file is shown as text. */
  highlightQuote?: QuoteRequest | null;
  onQuoteResult?: (found: boolean) => void;
}) {
  if (content.kind === "image") {
    if (!content.base64)
      return <BinaryCard runId={runId} entry={entry} content={content} />;
    const mime = IMAGE_MIME[ext(entry?.rel_path ?? "")] ?? "image/png";
    return (
      <div className="p-4 flex justify-center">
        <img
          src={`data:${mime};base64,${content.base64}`}
          alt={entry?.label ?? "Saved image"}
          className="max-w-full h-auto"
        />
      </div>
    );
  }
  if (content.kind === "pdf") {
    return (
      <Suspense fallback={<Spinner label="Loading PDF reader…" />}>
        <PdfReader
          documentKey={`${runId}:${entry?.rel_path}`}
          title={entry?.label ?? "PDF"}
          load={() => artifactClient.pdfRaw(runId, entry?.rel_path)}
          fallback={
            <PdfView
              key={`${runId}:${entry?.rel_path}`}
              runId={runId}
              entry={entry}
              content={content}
            />
          }
        />
      </Suspense>
    );
  }
  if (content.kind === "binary" || content.text === null) {
    return <BinaryCard runId={runId} entry={entry} content={content} />;
  }

  const truncBanner = content.truncated && (
    <Notice tone="warning" className="mb-3">
      Large file. Showing the first {formatBytes(1_000_000)} of{" "}
      {formatBytes(content.bytes)}.
    </Notice>
  );

  switch (content.kind) {
    case "markdown":
      return (
        <div className="h-full flex flex-col">
          {truncBanner && <div className="px-4 pt-3">{truncBanner}</div>}
          <div className="flex-1 min-h-0 overflow-auto">
            <SourceReader>
              <ReportViewer
                markdown={content.text}
                initialContentsOpen={false}
                highlightQuote={highlightQuote}
                onQuoteResult={onQuoteResult}
              />
            </SourceReader>
          </div>
        </div>
      );
    case "json": {
      if (
        entry?.rel_path === "context/document_bundle.json" &&
        !content.truncated
      ) {
        return (
          <DocumentBundleView
            text={content.text}
            artifacts={artifacts}
            pageArtifacts={pageArtifacts}
            onSelectArtifact={onSelectArtifact}
          />
        );
      }
      let pretty = content.text;
      if (!content.truncated) {
        try {
          pretty = JSON.stringify(JSON.parse(content.text), null, 2);
        } catch {
          // leave as-is
        }
      }
      return (
        <div className="p-4">
          {truncBanner}
          <CodeView text={pretty} relPath="artifact.json" />
        </div>
      );
    }
    case "csv":
      return (
        <div className="p-4">
          {truncBanner}
          <CsvView text={content.text} relPath={entry?.rel_path ?? ""} />
        </div>
      );
    case "code":
      return (
        <div className="p-4">
          {truncBanner}
          <CodeView text={content.text} relPath={entry?.rel_path ?? ""} />
        </div>
      );
    default:
      return (
        <div className="p-4">
          {truncBanner}
          <pre className="text-ui-meta font-mono leading-relaxed whitespace-pre-wrap text-ink">
            {content.text}
          </pre>
        </div>
      );
  }
});
