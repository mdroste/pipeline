// Right-click menus for the PDF reader: a page, a page thumbnail, and a link
// on a page. They repeat the toolbar's controls and add copying.
import { useEffect, useState } from "react";
import type { PDFDocumentProxy } from "pdfjs-dist/legacy/build/pdf.mjs";
import { copyText } from "../../lib/clipboard";
import { isMac } from "../../lib/platform";
import { MenuGroups, MenuItem, MenuLabel } from "../../ui";

/**
 * A page's text, read when its menu opens so that copying needs no wait
 * inside the click: WebKit refuses a clipboard write after one. Undefined
 * while reading; empty for a page without a text layer, such as a scan.
 */
export function usePageText(pdf: PDFDocumentProxy | null, page: number | null) {
  const [read, setRead] = useState<{
    pdf: PDFDocumentProxy;
    page: number;
    text: string;
  } | null>(null);
  useEffect(() => {
    if (!pdf || page === null) return;
    if (read?.pdf === pdf && read.page === page) return;
    let live = true;
    void pdf
      .getPage(page)
      .then((proxy) => proxy.getTextContent())
      .then(
        (content) =>
          content.items
            .map((item) =>
              "str" in item ? `${item.str}${item.hasEOL ? "\n" : ""}` : "",
            )
            .join("")
            .trim(),
        () => "",
      )
      .then((text) => {
        if (live) setRead({ pdf, page, text });
      });
    return () => {
      live = false;
    };
  }, [pdf, page]);
  return read && read.pdf === pdf && read.page === page ? read.text : undefined;
}

/** Copy page text, shown while the page's text loads and hidden without one. */
export function copyPageTextItem(text: string | undefined) {
  return (
    text !== "" && (
      <MenuItem
        disabled={text === undefined}
        description={text === undefined ? "Reading the page…" : undefined}
        onSelect={() => {
          if (text) void copyText(text, "page text");
        }}
      >
        Copy page text
      </MenuItem>
    )
  );
}

const PAGE_SIZES = [
  ["page-width", "Fit width"],
  ["page-fit", "Fit page"],
  ["1", "100%"],
] as const;

export interface PdfPageMenuActions {
  find: () => void;
  /** Switches between selecting text and selecting a region. */
  region?: { active: boolean; toggle: () => void };
  zoom: (direction: number) => void;
  /** The toolbar's zoom value, such as "page-width" or "1.25". */
  scale: string;
  onScale: (scale: string) => void;
  rotate: () => void;
}

export function PdfPageMenuItems({
  text,
  actions,
}: {
  text: string | undefined;
  actions: PdfPageMenuActions;
}) {
  const { find, region, zoom, scale, onScale, rotate } = actions;
  return (
    <MenuGroups
      groups={[
        [
          <MenuItem shortcut={isMac ? "⌘F" : "Ctrl+F"} onSelect={find}>
            Find…
          </MenuItem>,
          region && (
            <MenuItem
              onSelect={region.toggle}
              description={
                region.active
                  ? "Return to normal text selection"
                  : "Drag over a figure, table, or passage"
              }
            >
              {region.active ? "Select text" : "Select region"}
            </MenuItem>
          ),
        ],
        [copyPageTextItem(text)],
        [
          <MenuItem onSelect={() => zoom(1)}>Zoom in</MenuItem>,
          <MenuItem onSelect={() => zoom(-1)}>Zoom out</MenuItem>,
          <MenuItem onSelect={rotate}>Rotate clockwise</MenuItem>,
        ],
        [
          <MenuLabel>Page size</MenuLabel>,
          ...PAGE_SIZES.map(([value, label]) => (
            <MenuItem
              key={value}
              checked={scale === value}
              onSelect={() => onScale(value)}
            >
              {label}
            </MenuItem>
          )),
        ],
      ]}
    />
  );
}

export function PdfLinkMenuItems({
  href,
  open,
}: {
  href: string;
  open: () => void;
}) {
  return (
    <MenuGroups
      groups={[
        [<MenuItem onSelect={open}>Open link</MenuItem>],
        [
          <MenuItem onSelect={() => void copyText(href, "link")}>
            Copy link
          </MenuItem>,
        ],
      ]}
    />
  );
}
