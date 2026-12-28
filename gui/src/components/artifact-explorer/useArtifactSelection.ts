import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { artifactClient } from "../../lib/artifactClient";
import type {
  ArtifactContent,
  ArtifactEntry,
  ArtifactExplorerProps,
  RunManifest,
} from "../../lib/artifactTypes";
import type { FileLocation } from "../../lib/fileLinks";
import {
  indexedPageForPath,
  pageNumber,
  pageSelection,
  selectedPage,
} from "./navigation";
import {
  FILES,
  PAPER,
  isView,
  pagePreview,
  paperPdf,
  paperSelection,
} from "./sources";
import { workbenchErrorMessage } from "../../lib/workbenchError";
// The checked raw PDF read in runs/artifacts.rs has this same budget.
const RAW_PDF_LIMIT = 32 * 1024 * 1024;
export default function useArtifactSelection({
  runId,
  preload = null,
  selectionRequest = null,
  compact = false,
}: Pick<
  ArtifactExplorerProps,
  "runId" | "preload" | "selectionRequest" | "compact"
>) {
  const [fileTab, setFileTab] = useState<FileLocation | null>(null);
  const [manifest, setManifest] = useState<RunManifest | null>(null);
  const [manifestError, setManifestError] = useState<string | null>(null);
  const [manifestAttempt, setManifestAttempt] = useState(0);
  const [target, setSelected] = useState("");
  const [visit, setVisit] = useState(0);
  const [failedPdf, setFailedPdf] = useState<ArtifactEntry | null>(null);
  const pdf = useMemo(
    () => (!compact && manifest ? paperPdf(manifest) : null),
    [compact, manifest],
  );
  const previews = !!pdf && (pdf.bytes > RAW_PDF_LIMIT || failedPdf === pdf);
  const page = selectedPage(target);
  const paperTarget =
    target === PAPER || target === pdf?.rel_path || page !== null;
  const selected = useMemo(
    () =>
      manifest && previews && paperTarget
        ? (pagePreview(manifest, page) ?? target)
        : target,
    [manifest, previews, paperTarget, page, target],
  );
  const missingPage =
    previews &&
    paperTarget &&
    (selected === PAPER ||
      selected === pdf?.rel_path ||
      (selectedPage(selected) ?? 0) > (manifest?.page_artifacts?.count ?? 0));
  const [selectionHistory, setSelectionHistory] = useState<string[]>([]);
  const [content, setContent] = useState<ArtifactContent | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [navigationOpen, setNavigationOpen] = useState(true);
  // Why the last selection request opened nothing, such as a cited page with
  // no saved image.
  const [selectionNotice, setSelectionNotice] = useState<string | null>(null);
  // The quotation the last request cited, for the file it opened.
  const [requestedQuote, setRequestedQuote] = useState<{
    key: number;
    selection: string;
    quote: string;
  } | null>(null);
  // A selection request is consumed once per key and manifest. Without this
  // every later navigation re-applied it, bouncing the user back to the
  // requested artifact.
  const appliedRequestKey = useRef<number | null>(null);
  const requested = useRef(selectionRequest);
  requested.current = selectionRequest;

  useEffect(() => {
    let live = true;
    // Clear every run-scoped value before requesting the next manifest. This
    // also prevents the content effect from combining a new run ID with the
    // previous run's selection.
    appliedRequestKey.current = null;
    setManifest(null);
    setFailedPdf(null);
    setManifestError(null);
    setSelected("");
    setSelectionHistory([]);
    setContent(null);
    setLoadError(null);
    setSelectionNotice(null);
    setRequestedQuote(null);
    const request =
      preload?.runId === runId
        ? preload.manifest.catch(() => artifactClient.manifest(runId))
        : artifactClient.manifest(runId);
    request
      .then((m) => {
        if (live) {
          // Sources opens on the paper, unless a link asked for something.
          setSelected(
            compact || requested.current ? "" : (paperSelection(m) ?? FILES),
          );
          setManifest(m);
        }
      })
      .catch((e) => {
        console.error("Failed to load run manifest:", e);
        if (live) setManifestError(workbenchErrorMessage(e));
      });
    return () => {
      live = false;
    };
  }, [compact, preload, runId, manifestAttempt]);

  useEffect(() => {
    if (!manifest || !selected) return;
    let live = true;
    setContent(null);
    setLoadError(null);
    // A list reads its own content, and the PDF reader draws its own pages.
    if (missingPage || isView(selected) || (pdf && !previews && paperTarget))
      return;
    const compactPage = manifest.page_artifacts ? selectedPage(selected) : null;
    const preloadedReadable =
      preload?.runId === runId && selected === "context/document.md"
        ? preload.readableDocument
        : null;
    const request = preloadedReadable
      ? preloadedReadable.catch(() => artifactClient.read(runId, selected))
      : compactPage === null
        ? artifactClient.read(runId, selected)
        : artifactClient.page(runId, compactPage);
    request
      .then((c) => {
        if (live) setContent(c);
      })
      .catch((e) => {
        console.error("Failed to read artifact:", e);
        if (live) {
          setContent(null);
          setLoadError(workbenchErrorMessage(e));
        }
      });
    return () => {
      live = false;
    };
  }, [
    manifest,
    preload,
    runId,
    selected,
    missingPage,
    pdf,
    previews,
    paperTarget,
  ]);

  const artifactsByPath = useMemo(
    () =>
      new Map(
        (manifest?.artifacts ?? []).map((artifact) => [
          artifact.rel_path,
          artifact,
        ]),
      ),
    [manifest],
  );
  const selectArtifact = useCallback(
    (next: string) => {
      setSelectionNotice(null);
      setVisit((n) => n + 1);
      if (!next || next === selected) return;
      if (selected) {
        setSelectionHistory((history) => [...history.slice(-99), selected]);
      }
      setSelected(next);
    },
    [selected],
  );
  useEffect(() => {
    if (!manifest || !selectionRequest) return;
    if (appliedRequestKey.current === selectionRequest.key) return;
    appliedRequestKey.current = selectionRequest.key;
    let next = "";
    // The paper's own pages open in its reader.
    const paper = compact ? null : paperPdf(manifest);
    const { page, relPath } = selectionRequest;
    if (paper && (!relPath || relPath === paper.rel_path)) {
      if (page && page > 0) next = pageSelection(page);
      else if (relPath) next = PAPER;
    }
    if (!next && selectionRequest.relPath) {
      const indexedPage = indexedPageForPath(
        selectionRequest.relPath,
        manifest.page_artifacts,
      );
      if (indexedPage !== null) {
        next = pageSelection(indexedPage);
      } else if (
        manifest.artifacts.some(
          (artifact) => artifact.rel_path === selectionRequest.relPath,
        )
      ) {
        next = selectionRequest.relPath;
      }
    }
    if (!next && selectionRequest.page && selectionRequest.page > 0) {
      if (
        manifest.page_artifacts &&
        selectionRequest.page <= manifest.page_artifacts.count
      ) {
        next = pageSelection(selectionRequest.page);
      } else {
        next =
          manifest.artifacts.find(
            (artifact) =>
              artifact.group === "pages" &&
              pageNumber(artifact) === selectionRequest.page,
          )?.rel_path ?? "";
      }
    }
    if (!next) {
      setRequestedQuote(null);
      setSelectionNotice(
        selectionRequest.page
          ? `Page ${selectionRequest.page} has no saved image.`
          : `${selectionRequest.relPath ?? "This file"} is not saved with this review.`,
      );
      return;
    }
    const quote = selectionRequest.quote?.trim() ?? "";
    setRequestedQuote(
      quote ? { key: selectionRequest.key, selection: next, quote } : null,
    );
    // A quoted Markdown file opens in the preview, which can mark the quote;
    // its source view cannot. A compact pane has no file tabs.
    const marksQuote = !!quote && /\.(?:md|markdown)$/i.test(next);
    // Open file tabs cover the preview, so a target they do not show closes
    // them.
    setFileTab(
      !compact &&
        !marksQuote &&
        selectionRequest.relPath &&
        (selectionRequest.line ||
          selectionRequest.fragment ||
          next.endsWith(".pdf"))
        ? {
            path: next,
            line: selectionRequest.line,
            page: selectionRequest.page,
            fragment: selectionRequest.fragment,
          }
        : null,
    );
    setNavigationOpen(true);
    selectArtifact(next);
  }, [compact, manifest, selectArtifact, selectionRequest]);
  /** Return to an earlier selection and forget what came after it. */
  const goBackTo = useCallback(
    (index: number) => {
      const earlier = selectionHistory[index];
      if (!earlier) return;
      setSelectionHistory((history) => history.slice(0, index));
      setSelectionNotice(null);
      setVisit((n) => n + 1);
      setSelected(earlier);
    },
    [selectionHistory],
  );

  const pageIndex = manifest?.page_artifacts ?? null;
  const compactPage = pageIndex ? selectedPage(selected) : null;
  const averagePageBytes =
    pageIndex && pageIndex.count > 0
      ? Math.round(pageIndex.total_bytes / pageIndex.count)
      : 0;
  const entry =
    compactPage === null
      ? (artifactsByPath.get(selected) ?? null)
      : {
          rel_path: `artifacts/pages/page-${compactPage}.${pageIndex?.extension ?? "jpg"}`,
          label: `Page ${compactPage}`,
          kind: "image",
          bytes: averagePageBytes,
          sha256: "",
          group: "pages",
        };

  return {
    fileTab,
    visit,
    previews,
    canRetry: !!pdf && failedPdf === pdf,
    setFailedPdf,
    setFileTab,
    manifest,
    manifestError,
    retryManifest: () => setManifestAttempt((attempt) => attempt + 1),
    selected,
    selectionHistory,
    selectionNotice,
    content,
    loadError: missingPage
      ? page
        ? `The PDF couldn’t be opened and page ${page} has no saved preview.`
        : "The PDF couldn’t be opened and this review has no saved page previews."
      : loadError,
    navigationOpen,
    setNavigationOpen,
    selectArtifact,
    goBackTo,
    entry,
    quote: requestedQuote?.selection === target ? requestedQuote : null,
  };
}
