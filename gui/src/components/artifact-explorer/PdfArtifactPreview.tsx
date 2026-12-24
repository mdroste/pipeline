import { useEffect, useRef, useState } from "react";
import { artifactClient } from "../../lib/artifactClient";
import type {
  ArtifactEntry,
  ArtifactContent,
  PdfArtifactPage,
  PdfArtifactPagePreview,
} from "../../lib/artifactTypes";
import { formatBytes } from "../../lib/format";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import ReportIssueLink from "../ReportIssueLink";
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";
import Spinner from "../../ui/Spinner";
export function PdfView({
  runId,
  entry,
  content,
}: {
  runId: string;
  entry: ArtifactEntry | null;
  content: ArtifactContent;
}) {
  const [page, setPage] = useState(1);
  const [preview, setPreview] = useState<PdfArtifactPage | null>(null);
  const [previewError, setPreviewError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  const previewCache = useRef(new Map<number, PdfArtifactPagePreview>());
  const relPath = entry?.rel_path ?? "";

  useEffect(() => {
    if (!relPath) return;
    const cached = previewCache.current.get(page);
    if (cached) {
      // Refresh LRU order without changing the cached value.
      previewCache.current.delete(page);
      previewCache.current.set(page, cached);
      setPreview(cached);
      setPreviewError(null);
      return;
    }
    let live = true;
    setPreview(null);
    setPreviewError(null);
    artifactClient
      .pdfPage(runId, relPath, page)
      .then((result) => {
        if (!live) return;
        const cache = previewCache.current;
        cache.set(result.page, result);
        if (result.prefetched_next) {
          cache.set(result.prefetched_next.page, result.prefetched_next);
        }
        while (cache.size > 6) {
          const oldest = cache.keys().next().value;
          if (oldest === undefined) break;
          cache.delete(oldest);
        }
        setPreview(result);
      })
      .catch((caught) => {
        if (!live) return;
        setPreviewError(workbenchErrorMessage(caught));
      });
    return () => {
      live = false;
    };
  }, [attempt, page, relPath, runId]);

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div
        className="flex shrink-0 items-center justify-between gap-3 border-b border-line
                      bg-surface px-4 py-2"
      >
        <div className="min-w-0">
          <p className="truncate text-xs font-medium text-ink">
            {entry?.label ?? "PDF"}
          </p>
          <p className="text-ui-meta text-ink-muted">
            {formatBytes(content.bytes)} · rendered in Pipeline
          </p>
        </div>
        <div className="flex shrink-0 items-center gap-2">
          <Button
            size="sm"
            onClick={() => setPage((value) => Math.max(1, value - 1))}
            disabled={!preview?.has_previous}
            aria-label="Previous PDF page"
          >
            Previous
          </Button>
          <span className="min-w-14 text-center text-xs text-ink-muted">
            Page {page}
          </span>
          <Button
            size="sm"
            onClick={() => setPage((value) => value + 1)}
            disabled={!preview?.has_next}
            aria-label="Next PDF page"
          >
            Next
          </Button>
        </div>
      </div>
      <div className="flex-1 min-h-0 overflow-auto bg-sunken p-4">
        {previewError ? (
          <Notice
            tone="error"
            role="alert"
            className="mx-auto mt-8 max-w-lg"
            title="Couldn’t render this PDF in Pipeline."
            action={
              <Button
                size="sm"
                onClick={() => {
                  previewCache.current.delete(page);
                  setAttempt((value) => value + 1);
                }}
              >
                Retry
              </Button>
            }
          >
            <p>{previewError}</p>
            <ReportIssueLink />
          </Notice>
        ) : preview ? (
          <img
            src={`data:image/jpeg;base64,${preview.base64}`}
            alt={`${entry?.label ?? "PDF"}, page ${preview.page}`}
            className="mx-auto h-auto max-w-full shadow-ui-1"
          />
        ) : (
          <Spinner label={`Rendering page ${page}…`} />
        )}
      </div>
    </div>
  );
}
