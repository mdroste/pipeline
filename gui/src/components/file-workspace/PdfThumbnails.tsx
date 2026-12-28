import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEventHandler,
  type MouseEventHandler,
} from "react";
import type { PDFDocumentProxy } from "pdfjs-dist/legacy/build/pdf.mjs";
import type { ReaderDocument } from "./pdfDocument";
import { ContextMenu, useContextMenu } from "../../ui/ContextMenu";
import { MenuGroups, MenuItem } from "../../ui/Menu";
import { copyPageTextItem, usePageText } from "./PdfMenuItems";

// Fixed slots keep scrolling stable as pages of different sizes finish rendering.
const ROW_HEIGHT = 176;
const OVERSCAN = 3;

function Thumbnail({
  pdf,
  onRendered,
  page,
  label,
  active,
  onOpen,
  onContextMenu,
  onKeyDown,
}: {
  pdf: PDFDocumentProxy;
  onRendered?: ReaderDocument["thumbnailRendered"];
  page: number;
  label: string;
  active: boolean;
  onOpen: () => void;
  onContextMenu?: MouseEventHandler<HTMLButtonElement>;
  onKeyDown?: KeyboardEventHandler<HTMLButtonElement>;
}) {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    let live = true;
    let task:
      | ReturnType<Awaited<ReturnType<PDFDocumentProxy["getPage"]>>["render"]>
      | undefined;
    void pdf
      .getPage(page)
      .then(async (p) => {
        if (!live || !canvas.current) return;
        const original = p.getViewport({ scale: 1 });
        const viewport = p.getViewport({
          scale: Math.min(110 / original.width, 140 / original.height),
        });
        const element = canvas.current;
        // Crisp previews on high-density screens, with a bounded rendering cost.
        const density = Math.min(window.devicePixelRatio || 1, 2);
        element.width = Math.floor(viewport.width * density);
        element.height = Math.floor(viewport.height * density);
        element.style.width = `${viewport.width}px`;
        element.style.height = `${viewport.height}px`;
        try {
          task = p.render({
            canvas: element,
            viewport,
            transform: [density, 0, 0, density, 0, 0],
          });
          await task.promise;
        } finally {
          onRendered?.(p);
        }
      })
      .catch(() => {
        // A thumbnail failure must not prevent navigation or main-page rendering.
      });
    return () => {
      live = false;
      task?.cancel();
    };
  }, [pdf, page, onRendered]);
  return (
    <button
      type="button"
      className="pdf-thumbnail"
      aria-label={`Open page ${label}`}
      aria-current={active ? "page" : undefined}
      onClick={onOpen}
      onContextMenu={onContextMenu}
      onKeyDown={onKeyDown}
    >
      <span className="pdf-thumbnail-sheet">
        <canvas ref={canvas} />
      </span>
      <span className="pdf-thumbnail-label">{label}</span>
    </button>
  );
}

export default function PdfThumbnails({
  pdf,
  onRendered,
  page,
  labels,
  onPage,
}: {
  pdf: PDFDocumentProxy;
  onRendered?: ReaderDocument["thumbnailRendered"];
  page: number;
  labels: string[];
  onPage: (page: number) => void;
}) {
  const scroll = useRef<HTMLDivElement>(null);
  const [viewport, setViewport] = useState({ top: 0, height: 528 });
  const menu = useContextMenu<number>();
  const menuText = usePageText(pdf, menu.target ?? null);
  useLayoutEffect(() => {
    const element = scroll.current;
    if (!element) return;
    const measure = () =>
      setViewport({
        top: element.scrollTop,
        height: element.clientHeight || 528,
      });
    measure();
    const observer =
      typeof ResizeObserver === "undefined"
        ? null
        : new ResizeObserver(measure);
    observer?.observe(element);
    return () => observer?.disconnect();
  }, []);
  useEffect(() => {
    const element = scroll.current;
    if (!element) return;
    const top = (page - 1) * ROW_HEIGHT;
    const height = element.clientHeight || 528;
    if (
      top < element.scrollTop ||
      top + ROW_HEIGHT > element.scrollTop + height
    ) {
      element.scrollTop = Math.max(0, top - (height - ROW_HEIGHT) / 2);
      setViewport({ top: element.scrollTop, height });
    }
  }, [page]);
  const start = Math.max(0, Math.floor(viewport.top / ROW_HEIGHT) - OVERSCAN);
  const end = Math.min(
    pdf.numPages,
    Math.ceil((viewport.top + viewport.height) / ROW_HEIGHT) + OVERSCAN,
  );
  return (
    <>
      <div
        ref={scroll}
        className="pdf-thumbnail-scroll"
        tabIndex={0}
        aria-label="Page thumbnails"
        onScroll={(event) => {
          const element = event.currentTarget;
          setViewport({
            top: element.scrollTop,
            height: element.clientHeight || 528,
          });
        }}
        onKeyDown={(event) => {
          const target =
            event.target instanceof Element
              ? event.target.closest<HTMLElement>("[data-thumbnail-page]")
              : null;
          const current = target ? Number(target.dataset.thumbnailPage) : page;
          const next =
            event.key === "ArrowDown"
              ? Math.min(pdf.numPages, current + 1)
              : event.key === "ArrowUp"
                ? Math.max(1, current - 1)
                : event.key === "Home"
                  ? 1
                  : event.key === "End"
                    ? pdf.numPages
                    : null;
          if (next !== null) {
            event.preventDefault();
            // Keep focus on a stable element while the thumbnail window changes.
            scroll.current?.focus();
            onPage(next);
          }
        }}
      >
        <div
          className="pdf-thumbnail-track"
          style={{ height: pdf.numPages * ROW_HEIGHT }}
        >
          {Array.from({ length: Math.max(0, end - start) }, (_, index) => {
            const number = start + index + 1;
            return (
              <div
                key={number}
                className="pdf-thumbnail-slot"
                data-thumbnail-page={number}
                style={{ top: (number - 1) * ROW_HEIGHT, height: ROW_HEIGHT }}
              >
                <Thumbnail
                  pdf={pdf}
                  onRendered={onRendered}
                  page={number}
                  label={labels[number - 1] ?? String(number)}
                  active={number === page}
                  onOpen={() => onPage(number)}
                  onContextMenu={menu.onContextMenu(number)}
                  onKeyDown={(event) => menu.onMenuKey(number, event)}
                />
              </div>
            );
          })}
        </div>
      </div>
      {/* Outside the list, whose arrow keys would otherwise turn pages. */}
      <ContextMenu
        menu={menu}
        label={`Page ${labels[(menu.target ?? 1) - 1] ?? menu.target} actions`}
      >
        {menu.target !== undefined && (
          <MenuGroups
            groups={[
              [
                <MenuItem
                  onSelect={() => {
                    if (menu.target !== undefined) onPage(menu.target);
                  }}
                >
                  Go to page
                </MenuItem>,
              ],
              [copyPageTextItem(menuText)],
            ]}
          />
        )}
      </ContextMenu>
    </>
  );
}
