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
export default function useArtifactSelection({
  runId,
  deferInitialArtifact = false,
  preload = null,
  selectionRequest = null,
  compact = false,
}: Pick<
  ArtifactExplorerProps,
  "runId" | "deferInitialArtifact" | "preload" | "selectionRequest" | "compact"
>) {
  const [fileTab, setFileTab] = useState<FileLocation | null>(null);
  const [manifest, setManifest] = useState<RunManifest | null>(null);
  const [manifestError, setManifestError] = useState<string | null>(null);
  const [manifestAttempt, setManifestAttempt] = useState(0);
  const [selected, setSelected] = useState<string>(
    deferInitialArtifact ? "" : "report.md",
  );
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

  useEffect(() => {
    let live = true;
    // Clear every run-scoped value before requesting the next manifest. This
    // also prevents the content effect from combining a new run ID with the
    // previous run's selection.
    appliedRequestKey.current = null;
    setManifest(null);
    setManifestError(null);
    setSelected(deferInitialArtifact ? "" : "report.md");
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
          const initial = deferInitialArtifact
            ? ""
            : m.artifacts.some((artifact) => artifact.rel_path === "report.md")
              ? "report.md"
              : (m.artifacts[0]?.rel_path ?? "");
          setSelected(initial);
          setManifest(m);
        }
      })
      .catch((e) => {
        console.error("Failed to load run manifest:", e);
        if (live) setManifestError(e instanceof Error ? e.message : String(e));
      });
    return () => {
      live = false;
    };
  }, [deferInitialArtifact, preload, runId, manifestAttempt]);

  useEffect(() => {
    if (!manifest || !selected) return;
    let live = true;
    setContent(null);
    setLoadError(null);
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
          setLoadError(e instanceof Error ? e.message : String(e));
        }
      });
    return () => {
      live = false;
    };
  }, [manifest, preload, runId, selected]);

  const artifactsByGroup = useMemo(() => {
    const grouped = new Map<string, ArtifactEntry[]>();
    for (const artifact of manifest?.artifacts ?? []) {
      const items = grouped.get(artifact.group);
      if (items) {
        items.push(artifact);
      } else {
        grouped.set(artifact.group, [artifact]);
      }
    }
    return grouped;
  }, [manifest]);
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
    if (selectionRequest.relPath) {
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
  const goBack = useCallback(() => {
    const previous = selectionHistory[selectionHistory.length - 1];
    if (!previous) return;
    setSelectionHistory((history) => history.slice(0, -1));
    setSelectionNotice(null);
    setSelected(previous);
  }, [selectionHistory]);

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
    setFileTab,
    manifest,
    manifestError,
    retryManifest: () => setManifestAttempt((attempt) => attempt + 1),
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
    quote: requestedQuote?.selection === selected ? requestedQuote : null,
  };
}
