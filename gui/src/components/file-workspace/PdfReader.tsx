import type { MouseEvent as ReactMouseEvent } from "react";
import { Icon } from "../../ui/icons";
import IconButton from "../../ui/IconButton";
import PdfToolbar from "./PdfToolbar";
import PdfThumbnails from "./PdfThumbnails";
import {
  PdfLinkMenuItems,
  PdfPageMenuItems,
  usePageText,
} from "./PdfMenuItems";
import { ContextMenu, useContextMenu } from "../../ui/ContextMenu";
import { pdfAssetOptions } from "../../lib/pdfAssets";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { useEffect, useRef, useState, type ReactNode } from "react";
import {
  getDocument,
  GlobalWorkerOptions,
  PDFDataRangeTransport,
  type PDFDocumentProxy,
} from "pdfjs-dist/legacy/build/pdf.mjs";
import {
  EventBus,
  PDFViewer,
  PDFLinkService,
  PDFFindController,
} from "pdfjs-dist/legacy/web/pdf_viewer.mjs";
import workerUrl from "pdfjs-dist/legacy/build/pdf.worker.min.mjs?url";
import { open as openExternal } from "@tauri-apps/plugin-shell";
import { safeExternalHref } from "../SafeMarkdownLink";
import useDraftText from "../../hooks/useDraftText";
import {
  fetchRange,
  streamUrl,
  ExpiredStream,
  type FileAdapter,
} from "../../lib/fileWorkspaceClient";
import "pdfjs-dist/web/pdf_viewer.css";
import "./pdf.css";
import ReportIssueLink from "../ReportIssueLink";
GlobalWorkerOptions.workerSrc = workerUrl;

export interface PdfSelection {
  page: number;
  region: [number, number, number, number];
  quote: string;
}
export interface PdfPosition {
  page: number;
  scale?: string;
  rotation?: number;
}
interface Props {
  /** A new value reloads the document, for example when its bytes change. */
  documentKey: string;
  /**
   * Where the reading position is saved, when it should outlive documentKey:
   * a file that is rebuilt keeps its place.
   */
  positionKey?: string;
  title: string;
  load?: () => Promise<string | Uint8Array>;
  capture?: FileAdapter;
  onDocument?: (document: PDFDocumentProxy | null) => void;
  /** Read pages on demand from a stream URL instead of calling `load`. */
  stream?: { url: string; size: number };
  initialPage?: number;
  /**
   * A request to show a page. Each new object is applied once, so following
   * the same page link again returns to that page. Keep the same object
   * between renders.
   */
  reveal?: { page?: number } | null;
  fallback?: ReactNode;
  highlight?: PdfSelection | null;
  onSelection?: (value: PdfSelection) => void;
  onSource?: (point: { page: number; x: number; y: number }) => void;
  position?: PdfPosition;
  onPosition?: (value: PdfPosition) => void;
  /** For a narrow panel: page and zoom controls, with Find on request. */
  compact?: boolean;
}
type OutlineEntry = {
  title: string;
  dest: string | unknown[] | null;
  depth: number;
};
/** What a right-click on the pages is about. */
type PdfMenuTarget =
  { kind: "page"; page: number } | { kind: "link"; href: string };
// Zoom values PDF.js derives from the container size.
const FITTED_SCALES = new Set([
  "page-width",
  "page-fit",
  "page-height",
  "auto",
]);
/** A whole page number within 1..count, or null for a value that is not a number. */
function pageWithin(value: unknown, count: number): number | null {
  const n = Math.round(Number(value));
  return Number.isFinite(n) ? Math.max(1, Math.min(count, n)) : null;
}
/** Serves PDF.js's byte requests from a stream URL, so a large file opens at once. */
function rangeTransport(
  size: number,
  latestUrl: () => string,
  signal: AbortSignal,
  onError: (error: unknown) => void,
  renew?: (url: string) => Promise<string>,
) {
  class StreamTransport extends PDFDataRangeTransport {
    // A touched file keeps its document but gets a new URL, and the old one
    // stops working, so each request takes the newest.
    requestDataRange(begin: number, end: number) {
      const attempt = (url: string, canRenew = true): void => {
        fetchRange(url, begin, end, signal).then(
          (bytes) => this.onDataRange(begin, bytes),
          (error) => {
            if (signal.aborted) return;
            if (latestUrl() !== url) attempt(latestUrl(), canRenew);
            else if (error instanceof ExpiredStream && renew && canRenew)
              void renew(url).then((next) => {
                if (!signal.aborted) attempt(next, false);
              }, onError);
            else onError(error);
          },
        );
      };
      attempt(latestUrl());
    }
  }
  return new StreamTransport(size, null);
}
export const pdfBytes = (pdf: string | Uint8Array) =>
  typeof pdf === "string" ? decodePdf(pdf) : pdf;
export function decodePdf(base64: string): Uint8Array {
  const value = atob(base64);
  // An indexed loop: `Uint8Array.from` with a map callback runs one callback
  // per byte through the iterator protocol, about 60 times slower.
  const bytes = new Uint8Array(value.length);
  for (let index = 0; index < value.length; index++)
    bytes[index] = value.charCodeAt(index);
  return bytes;
}
/** Earlier positions saved per version, under `pipeline.pdf.<positionKey>:<hash>`. */
function forgetVersionPositions(positionKey: string) {
  const prefix = `pipeline.pdf.${positionKey}:`;
  try {
    for (let index = localStorage.length - 1; index >= 0; index--) {
      const key = localStorage.key(index);
      if (key?.startsWith(prefix) && !key.slice(prefix.length).includes("/"))
        localStorage.removeItem(key);
    }
  } catch {
    /* Optional layout. */
  }
}
export default function PdfReader(props: Props) {
  const { documentKey, positionKey, title, fallback, initialPage } = props;
  const storageKey = `pipeline.pdf.${positionKey ?? documentKey}`;
  const container = useRef<HTMLDivElement>(null);
  const pages = useRef<HTMLDivElement>(null);
  const instance = useRef<{
    viewer: PDFViewer;
    bus: EventBus;
    links: PDFLinkService;
  } | null>(null);
  const callbacks = useRef(props);
  callbacks.current = props;
  const [pdf, setPdf] = useState<PDFDocumentProxy | null>(null);
  const [error, setError] = useState("");
  const [page, setPage] = useState(initialPage ?? 1);
  const [pageLabels, setPageLabels] = useState<string[]>([]);
  const [outline, setOutline] = useState<OutlineEntry[]>([]);
  const [sidebar, setSidebar] = useState<"none" | "outline" | "pages">("none");
  const [scale, setScale] = useState("page-width");
  const findButton = useRef<HTMLButtonElement>(null);
  const searchInput = useRef<HTMLInputElement>(null);
  const [finding, setFinding] = useState(false);
  const [renderEpoch, setRenderEpoch] = useState(0);
  const [query, setQuery] = useState("");
  const [matches, setMatches] = useState({ current: 0, total: 0 });
  const [regionMode, setRegionMode] = useState(false);
  const [fallbackMode, setFallbackMode] = useState(false);
  const [selectionNotice, setSelectionNotice] = useState("");
  const [selectionRect, setSelectionRect] = useState<{
    page: number;
    rect: number[];
  } | null>(null);
  const drag = useRef<{ page: number; x: number; y: number } | null>(null);
  const [attempt, setAttempt] = useState(0);
  const pageMenu = useContextMenu<PdfMenuTarget>();
  const pageMenuText = usePageText(
    pdf,
    pageMenu.target?.kind === "page" ? pageMenu.target.page : null,
  );
  const go = (number: number) => {
    const target = pdf && pageWithin(number, pdf.numPages);
    if (instance.current && target)
      instance.current.viewer.currentPageNumber = target;
  };
  const pageInput = useDraftText(
    pageLabels[page - 1] ?? String(page),
    (text) => {
      const labelIndex = pageLabels.indexOf(text.trim());
      const n = labelIndex >= 0 ? labelIndex + 1 : Number(text);
      if (Number.isInteger(n) && n > 0) go(n);
    },
  );
  useEffect(() => {
    if (fallbackMode || !container.current || !pages.current) return;
    let live = true;
    let loading: ReturnType<typeof getDocument> | undefined;
    setError("");
    setPdf(null);
    setOutline([]);
    setPageLabels([]);
    setSelectionRect(null);
    setScale("page-width");
    setQuery("");
    setMatches({ current: 0, total: 0 });
    setRegionMode(false);
    setSelectionNotice("");
    const bus = new EventBus();
    const links = new PDFLinkService({ eventBus: bus, externalLinkTarget: 0 });
    const find = new PDFFindController({ eventBus: bus, linkService: links });
    const lifetime = new AbortController();
    // PDF.js 6.3 supports abortSignal but omits it from PDFViewerOptions.
    const options: ConstructorParameters<typeof PDFViewer>[0] & {
      abortSignal: AbortSignal;
    } = {
      container: container.current,
      viewer: pages.current,
      eventBus: bus,
      linkService: links,
      findController: find,
      imageResourcesPath: "/pdf-assets/images/",
      textLayerMode: 1,
      annotationMode: 1,
      maxCanvasPixels: 8_000_000,
      abortSignal: lifetime.signal,
    };
    const viewer = new PDFViewer(options);
    links.setViewer(viewer);
    instance.current = { viewer, bus, links };
    let saved: PdfPosition | null = null;
    try {
      saved = JSON.parse(
        // Before positionKey, a position was saved per version of the file.
        localStorage.getItem(storageKey) ??
          localStorage.getItem(`pipeline.pdf.${documentKey}`) ??
          "null",
      );
    } catch {
      /* Optional layout. */
    }
    // The toolbar shows where the new document will open, not the old page.
    const opening =
      callbacks.current.position?.page ??
      callbacks.current.initialPage ??
      saved?.page;
    setPage(typeof opening === "number" && opening >= 1 ? opening : 1);
    const scrollArea = container.current;
    const applyInitialView = () => {
      viewer.currentScaleValue =
        callbacks.current.position?.scale ?? saved?.scale ?? "page-width";
      viewer.pagesRotation =
        callbacks.current.position?.rotation ?? saved?.rotation ?? 0;
      viewer.currentPageNumber =
        pageWithin(
          callbacks.current.position?.page ??
            callbacks.current.initialPage ??
            saved?.page,
          viewer.pagesCount,
        ) ?? 1;
    };
    // PDF.js computes fitted zoom from the container size only when a zoom
    // value is assigned. A reader inside a hidden pane has no size, so wait
    // until it is shown, and refit whenever the reading area changes size.
    let initialView: (() => void) | null = null;
    let frame = 0;
    const resize =
      typeof ResizeObserver === "undefined"
        ? null
        : new ResizeObserver(([entry]) => {
            if (!entry?.contentRect.width || !entry.contentRect.height) return;
            cancelAnimationFrame(frame);
            frame = requestAnimationFrame(() => {
              if (!live) return;
              if (initialView) {
                const apply = initialView;
                initialView = null;
                apply();
              } else if (FITTED_SCALES.has(viewer.currentScaleValue))
                viewer.currentScaleValue = viewer.currentScaleValue;
            });
          });
    resize?.observe(scrollArea);
    bus.on("pagesinit", () => {
      if (!live) return;
      if (resize && scrollArea.clientWidth === 0)
        initialView = applyInitialView;
      else applyInitialView();
    });
    const positionChanged = () => {
      if (!live) return;
      const position = {
        page: viewer.currentPageNumber,
        scale: viewer.currentScaleValue,
        rotation: viewer.pagesRotation,
      };
      setPage(position.page);
      setScale(position.scale);
      const requested = callbacks.current.position?.page;
      if (
        !requested ||
        requested <= viewer.pagesCount ||
        position.page !== viewer.pagesCount
      )
        callbacks.current.onPosition?.(position);
      try {
        localStorage.setItem(storageKey, JSON.stringify(position));
      } catch {
        /* Optional layout. */
      }
    };
    bus.on("pagechanging", positionChanged);
    bus.on("scalechanging", positionChanged);
    bus.on("rotationchanging", positionChanged);
    const updateMatches = (event: {
      matchesCount: { current: number; total: number };
    }) => {
      if (live) setMatches(event.matchesCount);
    };
    bus.on("updatefindmatchescount", updateMatches);
    // Moving to an existing match updates control state, not the total-count event.
    bus.on("updatefindcontrolstate", updateMatches);
    bus.on("pagerendered", (event: { error?: unknown }) => {
      if (live && event.error) setError(workbenchErrorMessage(event.error));
      // Only the highlight effect reads the epoch; without a highlight a
      // re-render of the whole reader would do nothing.
      else if (live && callbacks.current.highlight)
        setRenderEpoch((n) => n + 1);
    });
    const stream = callbacks.current.stream;
    const capture = callbacks.current.capture;
    const onDocument = callbacks.current.onDocument;
    let token: string | null = null;
    const capturedSource = async (adapter: FileAdapter) => {
      const file = await adapter.read("");
      token = file.streamToken ?? null;
      if (!live) {
        if (token) adapter.release?.(token);
        token = null;
        throw new Error("PDF reader closed");
      }
      if (!token) {
        if (!file.base64) throw new Error("PDF unavailable");
        return { data: pdfBytes(file.base64) };
      }
      const latestUrl = () => streamUrl(token!);
      if (!file.rangeCapture) {
        try {
          return {
            data: await fetchRange(latestUrl(), 0, file.bytes, lifetime.signal),
          };
        } finally {
          if (token) adapter.release?.(token);
          token = null;
        }
      }
      let renewal: Promise<string> | null = null;
      const renew = (previous: string) => {
        if (previous !== latestUrl()) return Promise.resolve(latestUrl());
        return (renewal ??= adapter
          .read("")
          .then((fresh) => {
            if (
              !live ||
              fresh.hash !== file.hash ||
              fresh.bytes !== file.bytes ||
              !fresh.streamToken
            ) {
              if (fresh.streamToken) adapter.release?.(fresh.streamToken);
              throw new Error("The captured PDF is unavailable.");
            }
            if (token) adapter.release?.(token);
            token = fresh.streamToken;
            return latestUrl();
          })
          .finally(() => {
            renewal = null;
          }));
      };
      return {
        range: rangeTransport(
          file.bytes,
          latestUrl,
          lifetime.signal,
          (e) => {
            if (live) setError(workbenchErrorMessage(e));
          },
          renew,
        ),
        disableAutoFetch: true,
        disableStream: true,
      };
    };
    const source = capture
      ? capturedSource(capture)
      : stream
        ? Promise.resolve({
            range: rangeTransport(
              stream.size,
              () => callbacks.current.stream?.url ?? stream.url,
              lifetime.signal,
              (e) => {
                if (live) setError(workbenchErrorMessage(e));
              },
            ),
            disableAutoFetch: true,
            disableStream: true,
          })
        : callbacks.current.load!().then((loaded) => ({
            data: pdfBytes(loaded),
          }));
    void source
      .then(async (bytes) => {
        if (!live) return;
        loading = getDocument({
          ...pdfAssetOptions,
          ...bytes,
          useSystemFonts: true,
          isOffscreenCanvasSupported: false,
        });
        const document = await loading.promise;
        if (!live) return;
        onDocument?.(document);
        if (document.numPages > 5000)
          throw new Error(
            "This PDF exceeds the interactive viewer's 5,000-page limit.",
          );
        setPdf(document);
        links.setDocument(document);
        viewer.setDocument(document);
        const [labels, tree] = await Promise.all([
          document.getPageLabels(),
          document.getOutline(),
        ]);
        if (!live) return;
        setPageLabels(labels ?? []);
        const flattened: OutlineEntry[] = [];
        const walk = (items: NonNullable<typeof tree>, depth: number) => {
          if (depth > 12 || flattened.length >= 2000) return;
          for (const item of items) {
            if (flattened.length >= 2000) break;
            flattened.push({ title: item.title, dest: item.dest, depth });
            walk(item.items, depth + 1);
          }
        };
        if (tree) walk(tree, 0);
        setOutline(flattened);
      })
      .catch((e) => {
        if (live) setError(workbenchErrorMessage(e));
      });
    return () => {
      live = false;
      resize?.disconnect();
      cancelAnimationFrame(frame);
      instance.current = null;
      lifetime.abort();
      onDocument?.(null);
      if (token) capture?.release?.(token);
      token = null;
      viewer.cleanup();
      // setDocument(null) is the implemented reset API; its declaration is narrower.
      (
        viewer as { setDocument(document: PDFDocumentProxy | null): void }
      ).setDocument(null);
      links.setDocument(null);
      void loading?.destroy().catch(() => {
        /* Teardown can reject after a worker has already stopped. */
      });
    };
  }, [documentKey, storageKey, attempt, fallbackMode]);
  useEffect(() => {
    if (positionKey) forgetVersionPositions(positionKey);
  }, [positionKey]);
  useEffect(() => {
    if (initialPage) go(initialPage);
  }, [initialPage, pdf]);
  useEffect(() => {
    if (props.reveal?.page) go(props.reveal.page);
  }, [props.reveal, pdf]);
  useEffect(() => {
    const viewer = instance.current?.viewer;
    if (!viewer || !pdf || !props.position) return;
    const position = props.position;
    const target = pageWithin(position.page, pdf.numPages);
    if (target && target !== viewer.currentPageNumber)
      viewer.currentPageNumber = target;
    if (position.scale && position.scale !== viewer.currentScaleValue)
      viewer.currentScaleValue = position.scale;
    if (
      position.rotation !== undefined &&
      position.rotation !== viewer.pagesRotation
    )
      viewer.pagesRotation = position.rotation;
  }, [props.position, pdf]);
  const search = (previous = false, again = false) =>
    instance.current?.bus.dispatch("find", {
      source: instance.current,
      type: again ? "again" : "",
      query,
      phraseSearch: true,
      caseSensitive: false,
      entireWord: false,
      highlightAll: true,
      findPrevious: previous,
      matchDiacritics: false,
    });
  const openFind = () => {
    setFinding(true);
    requestAnimationFrame(() => {
      searchInput.current?.focus();
      searchInput.current?.select();
    });
  };
  const closeFind = () => {
    setFinding(false);
    instance.current?.bus.dispatch("findbarclose", {
      source: instance.current,
    });
    findButton.current?.focus();
  };
  // The toolbar's controls, which the page menu repeats.
  const zoom = (direction: number) => {
    const v = instance.current?.viewer;
    if (v)
      v.currentScale = Math.max(
        0.25,
        Math.min(4, v.currentScale * 1.2 ** direction),
      );
  };
  const setScaleValue = (value: string) => {
    if (instance.current) instance.current.viewer.currentScaleValue = value;
  };
  const rotate = () => {
    const v = instance.current?.viewer;
    if (v) {
      setSelectionRect(null);
      v.pagesRotation = (v.pagesRotation + 90) % 360;
    }
  };
  const toggleRegion = props.onSelection
    ? () => setRegionMode(!regionMode)
    : undefined;
  const pageAt = (target: EventTarget | null) =>
    target instanceof Element
      ? target.closest<HTMLElement>(".page[data-page-number]")
      : null;
  /** A link to a web page, or else the page under the pointer. */
  const menuTarget = (target: EventTarget | null): PdfMenuTarget | null => {
    const href =
      target instanceof Element
        ? target.closest("a")?.getAttribute("href")
        : null;
    const safe = href && !href.startsWith("#") ? safeExternalHref(href) : null;
    if (safe) return { kind: "link", href: safe };
    const element = pageAt(target);
    return element
      ? { kind: "page", page: Number(element.dataset.pageNumber) }
      : null;
  };
  const openHref = (safe: string) =>
    void openExternal(safe).catch((e) => setError(workbenchErrorMessage(e)));
  const selection = (
    element: HTMLElement,
    rect: { left: number; top: number; right: number; bottom: number },
    quote: string,
  ) => {
    const pageNumber = Number(element.dataset.pageNumber);
    const pageView = instance.current?.viewer.getPageView(pageNumber - 1);
    if (!pageView?.viewport) return;
    const bounds = element.getBoundingClientRect();
    const viewport = pageView.viewport;
    const corners = [
      [rect.left, rect.top],
      [rect.right, rect.bottom],
    ].map(([x, y]) =>
      viewport.convertToPdfPoint(
        ((x - bounds.left) * viewport.width) / bounds.width,
        ((y - bounds.top) * viewport.height) / bounds.height,
      ),
    );
    const [x0, y0, x1, y1] = viewport.viewBox;
    const left = Math.max(
      0,
      (Math.min(corners[0][0], corners[1][0]) - x0) / (x1 - x0),
    );
    const top = Math.max(
      0,
      (y1 - Math.max(corners[0][1], corners[1][1])) / (y1 - y0),
    );
    const width = Math.min(
      1 - left,
      Math.abs(corners[1][0] - corners[0][0]) / (x1 - x0),
    );
    const height = Math.min(
      1 - top,
      Math.abs(corners[1][1] - corners[0][1]) / (y1 - y0),
    );
    if (width <= 0 || height <= 0) return;
    setSelectionRect({
      page: pageNumber,
      rect: [
        (rect.left - bounds.left) / bounds.width,
        (rect.top - bounds.top) / bounds.height,
        (rect.right - rect.left) / bounds.width,
        (rect.bottom - rect.top) / bounds.height,
      ],
    });
    callbacks.current.onSelection?.({
      page: pageNumber,
      region: [left, top, width, height],
      quote: quote.slice(0, 16000),
    });
  };
  useEffect(() => {
    pages.current
      ?.querySelectorAll(".pdf-research-selection")
      .forEach((e) => e.remove());
    if (!selectionRect) return;
    const pageElement = pages.current?.querySelector<HTMLElement>(
      `.page[data-page-number="${selectionRect.page}"]`,
    );
    if (!pageElement) return;
    const overlay = document.createElement("div");
    overlay.className = "pdf-research-selection";
    const [left, top, width, height] = selectionRect.rect;
    Object.assign(overlay.style, {
      left: `${left * 100}%`,
      top: `${top * 100}%`,
      width: `${width * 100}%`,
      height: `${height * 100}%`,
    });
    pageElement.append(overlay);
  }, [selectionRect]);
  useEffect(() => {
    const highlight = props.highlight;
    if (!highlight) return;
    const element = pages.current?.querySelector<HTMLElement>(
      `.page[data-page-number="${highlight.page}"]`,
    );
    const viewport = instance.current?.viewer.getPageView(
      highlight.page - 1,
    )?.viewport;
    if (!element || !viewport) return;
    const [x0, y0, x1, y1] = viewport.viewBox;
    const [left, top, width, height] = highlight.region;
    const rect = viewport.convertToViewportRectangle([
      x0 + left * (x1 - x0),
      y1 - (top + height) * (y1 - y0),
      x0 + (left + width) * (x1 - x0),
      y1 - top * (y1 - y0),
    ]);
    pages.current
      ?.querySelectorAll(".pdf-research-selection")
      .forEach((e) => e.remove());
    const overlay = document.createElement("div");
    overlay.className = "pdf-research-selection";
    Object.assign(overlay.style, {
      left: `${(100 * Math.min(rect[0], rect[2])) / viewport.width}%`,
      top: `${(100 * Math.min(rect[1], rect[3])) / viewport.height}%`,
      width: `${(100 * Math.abs(rect[2] - rect[0])) / viewport.width}%`,
      height: `${(100 * Math.abs(rect[3] - rect[1])) / viewport.height}%`,
    });
    element.append(overlay);
  }, [props.highlight, renderEpoch]);
  const openLink = (event: ReactMouseEvent<HTMLDivElement>) => {
    if (event.button === 2) return;
    const anchor =
      event.target instanceof Element ? event.target.closest("a") : null;
    if (!anchor) return;
    const href = anchor.getAttribute("href") ?? "";
    if (href.startsWith("#")) return;
    event.preventDefault();
    event.stopPropagation();
    const safe = safeExternalHref(href);
    if (safe) openHref(safe);
  };
  if (fallbackMode)
    return (
      <div className="file-workspace">
        <div className="file-toolbar">
          <button onClick={() => setFallbackMode(false)}>
            Return to interactive PDF
          </button>
        </div>
        {fallback}
      </div>
    );
  return (
    <section
      className={`pdf-reader${props.compact ? " pdf-reader-compact" : ""}`}
      aria-label={`${title} PDF reader`}
      onKeyDownCapture={(event) => {
        if (
          (event.metaKey || event.ctrlKey) &&
          event.key.toLowerCase() === "f"
        ) {
          event.preventDefault();
          event.stopPropagation();
          openFind();
        }
      }}
    >
      <div className="pdf-toolbars">
        <PdfToolbar
          key={documentKey}
          loaded={!!pdf}
          page={page}
          count={pdf?.numPages}
          pageInput={pageInput}
          scale={scale}
          sidebarOpen={sidebar !== "none"}
          onSidebar={() => setSidebar(sidebar === "none" ? "pages" : "none")}
          onPage={go}
          onZoom={zoom}
          onScale={setScaleValue}
          onRotate={rotate}
          finding={finding}
          findButton={findButton}
          onFind={() => {
            if (finding) closeFind();
            else openFind();
          }}
          regionMode={regionMode}
          onRegion={toggleRegion}
          onFallback={fallback ? () => setFallbackMode(true) : undefined}
        />
        {finding && (
          <form
            className="pdf-findbar"
            aria-label="Search PDF"
            onKeyDown={(event) => {
              if (event.key === "Escape") {
                event.preventDefault();
                event.stopPropagation();
                closeFind();
              } else if (event.key === "Enter" && event.shiftKey) {
                event.preventDefault();
                search(true, true);
              }
            }}
            onSubmit={(e) => {
              e.preventDefault();
              if (query.trim() && pdf) search(false, true);
            }}
          >
            <Icon name="search" className="h-4 w-4 shrink-0" />
            <input
              ref={searchInput}
              aria-label="Find in PDF"
              value={query}
              placeholder="Find text in PDF"
              onChange={(e) => setQuery(e.target.value)}
            />
            <button
              className="pdf-find-submit"
              disabled={!query.trim() || !pdf}
            >
              Find
            </button>
            <span
              className="pdf-find-count"
              role="status"
              aria-label="Search matches"
            >
              {query ? `${matches.current} / ${matches.total}` : ""}
            </span>
            <IconButton
              label="Previous match"
              tooltip="Previous match (Shift+Enter)"
              disabled={!query.trim() || !pdf}
              onClick={() => search(true, true)}
            >
              <Icon name="chevron-left" />
            </IconButton>
            <IconButton
              label="Next match"
              tooltip="Next match (Enter)"
              disabled={!query.trim() || !pdf}
              onClick={() => search(false, true)}
            >
              <Icon name="chevron-right" />
            </IconButton>
            <IconButton
              label="Close search"
              tooltip="Close search (Esc)"
              onClick={closeFind}
            >
              <Icon name="close" />
            </IconButton>
          </form>
        )}
      </div>
      {regionMode && (
        <div className="pdf-selection-mode" role="status">
          <span>Drag on the page to select a region.</span>
          <button type="button" onClick={() => setRegionMode(false)}>
            Done
          </button>
        </div>
      )}
      {error && (
        <div role="alert" className="file-error">
          {error}{" "}
          <button onClick={() => setAttempt((n) => n + 1)}>Retry</button>
          {fallback && (
            <button onClick={() => setFallbackMode(true)}>
              Use page images
            </button>
          )}
          <ReportIssueLink />
        </div>
      )}
      {!pdf && !error && <p className="file-status">Opening PDF…</p>}
      {selectionNotice && (
        <p role="status" className="file-status">
          {selectionNotice}
        </p>
      )}
      <div className="pdf-layout">
        {sidebar !== "none" && (
          <aside className="pdf-sidebar" aria-label="Document navigation">
            <div className="pdf-sidebar-header">
              <div
                className="pdf-sidebar-switch"
                role="group"
                aria-label="Navigation view"
              >
                <button
                  type="button"
                  aria-pressed={sidebar === "pages"}
                  onClick={() => setSidebar("pages")}
                >
                  Thumbnails
                </button>
                <button
                  type="button"
                  aria-pressed={sidebar === "outline"}
                  onClick={() => setSidebar("outline")}
                >
                  Outline
                </button>
              </div>
              <IconButton
                size="sm"
                label="Close document sidebar"
                onClick={() => setSidebar("none")}
              >
                <Icon name="close" className="h-4 w-4" />
              </IconButton>
            </div>
            {sidebar === "outline" ? (
              <div className="pdf-outline">
                {outline.length === 0 && <p>No document outline.</p>}
                {outline.map((entry, index) => (
                  <button
                    key={index}
                    style={{ paddingLeft: 8 + entry.depth * 10 }}
                    onClick={() => {
                      if (entry.dest)
                        void instance.current?.links.goToDestination(
                          entry.dest,
                        );
                    }}
                  >
                    {entry.title}
                  </button>
                ))}
              </div>
            ) : (
              pdf && (
                <PdfThumbnails
                  key={documentKey}
                  pdf={pdf}
                  page={page}
                  labels={pageLabels}
                  onPage={go}
                />
              )
            )}
          </aside>
        )}
        <div className="pdf-positioner">
          <div
            ref={container}
            className={`pdf-scroll-container${regionMode ? " pdf-region-mode" : ""}`}
            tabIndex={0}
            onClickCapture={openLink}
            onAuxClickCapture={openLink}
            onContextMenu={(event) => {
              const target = menuTarget(event.target);
              if (target) pageMenu.onContextMenu(target)(event);
            }}
            onKeyDown={(event) => {
              if (pdf) pageMenu.onMenuKey({ kind: "page", page }, event);
            }}
            onDoubleClick={(event) => {
              if (!props.onSource) return;
              const element = pageAt(event.target);
              if (!element) return;
              const n = Number(element.dataset.pageNumber);
              const v = instance.current?.viewer.getPageView(n - 1)?.viewport;
              if (!v) return;
              const bounds = element.getBoundingClientRect();
              const [x, y] = v.convertToPdfPoint(
                ((event.clientX - bounds.left) * v.width) / bounds.width,
                ((event.clientY - bounds.top) * v.height) / bounds.height,
              );
              props.onSource({
                page: n,
                x: x - v.viewBox[0],
                y: v.viewBox[3] - y,
              });
            }}
            onPointerDown={(event) => {
              if (!regionMode) return;
              const element = pageAt(event.target);
              if (!element) return;
              event.preventDefault();
              drag.current = {
                page: Number(element.dataset.pageNumber),
                x: event.clientX,
                y: event.clientY,
              };
              event.currentTarget.setPointerCapture(event.pointerId);
            }}
            onPointerUp={(event) => {
              setSelectionNotice("");
              if (regionMode && drag.current) {
                const start = drag.current;
                drag.current = null;
                const element = pages.current?.querySelector<HTMLElement>(
                  `.page[data-page-number="${start.page}"]`,
                );
                if (element)
                  selection(
                    element,
                    {
                      left: Math.min(start.x, event.clientX),
                      top: Math.min(start.y, event.clientY),
                      right: Math.max(start.x, event.clientX),
                      bottom: Math.max(start.y, event.clientY),
                    },
                    "",
                  );
                return;
              }
              const selected = window.getSelection();
              if (!selected?.rangeCount || selected.isCollapsed) return;
              const range = selected.getRangeAt(0);
              const first = pageAt(range.startContainer.parentElement);
              const last = pageAt(range.endContainer.parentElement);
              if (!first || !last) return;
              if (first !== last) {
                setSelectionNotice(
                  "Select a passage within one page to attach its exact location.",
                );
                return;
              }
              selection(
                first,
                range.getBoundingClientRect(),
                selected.toString(),
              );
            }}
          >
            <div ref={pages} className="pdfViewer" />
          </div>
          <ContextMenu
            menu={pageMenu}
            label={
              pageMenu.target?.kind === "link"
                ? "Link actions"
                : `Page ${pageMenu.target?.page ?? page} actions`
            }
          >
            {pageMenu.target?.kind === "link" ? (
              <PdfLinkMenuItems
                href={pageMenu.target.href}
                open={() => {
                  if (pageMenu.target?.kind === "link")
                    openHref(pageMenu.target.href);
                }}
              />
            ) : (
              pageMenu.target && (
                <PdfPageMenuItems
                  text={pageMenuText}
                  actions={{
                    find: openFind,
                    region: toggleRegion && {
                      active: regionMode,
                      toggle: toggleRegion,
                    },
                    zoom,
                    scale,
                    onScale: setScaleValue,
                    rotate,
                  }}
                />
              )
            )}
          </ContextMenu>
        </div>
      </div>
    </section>
  );
}
