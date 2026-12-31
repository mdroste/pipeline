import { ContextMenu, type ContextMenuController } from "../../ui/ContextMenu";
import type { PageAnchor } from "../../lib/passageReview";
import type { PassageRequest } from "./PassageReview";
// Right-click menus for the PDF reader: a page, a page thumbnail, and a link
// on a page. They repeat the toolbar's controls and add copying.
import { useEffect, useState } from "react";
import type { PDFDocumentProxy } from "pdfjs-dist/legacy/build/pdf.mjs";
import { copyText } from "../../lib/clipboard";
import { isMac } from "../../lib/platform";
import { MenuGroups, MenuItem, MenuLabel, MenuSeparator } from "../../ui";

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
  review?: () => void;
  find: () => void;
  /** Switches between selecting text and selecting a region. */
  region?: { active: boolean; toggle: () => void };
  zoom: (direction: number) => void;
  /** The toolbar's zoom value, such as "page-width" or "1.25". */
  scale: string;
  onScale: (scale: string) => void;
  rotate: () => void;
}

function PdfPageMenuItems({
  text,
  readOnly,
  actions,
}: {
  text: string | undefined;
  readOnly?: boolean;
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
          actions.review && (
            <MenuItem onSelect={actions.review}>
              {readOnly ? "View comments" : "Add note…"}
            </MenuItem>
          ),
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

function PdfLinkMenuItems({ href, open }: { href: string; open: () => void }) {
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

/** What a right-click on the pages is about. */
export type PdfMenuTarget =
  | {
      kind: "page";
      page: number;
      point?: { x: number; y: number };
      regionAnchor?: PageAnchor;
    }
  | { kind: "link"; href: string }
  | { kind: "selection"; anchor: PageAnchor; text: string };
export function PdfContextMenu({
  menu,
  page,
  pdf,
  readOnly,
  onOpenLink,
  onReview,
  actions,
}: {
  menu: ContextMenuController<PdfMenuTarget>;
  page: number;
  pdf: PDFDocumentProxy | null;
  readOnly?: boolean;
  onOpenLink: (href: string) => void;
  onReview?: (request: PassageRequest<PageAnchor>) => void;
  actions: PdfPageMenuActions;
}) {
  const target = menu.target;
  const text = usePageText(pdf, target?.kind === "page" ? target.page : null);
  const label =
    target?.kind === "selection"
      ? "Selected PDF text"
      : target?.kind === "link"
        ? "Link actions"
        : "Page " + (target?.page ?? page) + " actions";
  const review = (intent: PassageRequest["intent"]) => {
    if (target?.kind === "selection")
      onReview?.({ anchor: target.anchor, intent });
  };
  return (
    <ContextMenu menu={menu} label={label}>
      {target?.kind === "selection" ? (
        <>
          <MenuItem onSelect={() => void copyText(target.text, "selection")}>
            Copy
          </MenuItem>
          <MenuSeparator />
          {readOnly ? (
            <MenuItem onSelect={() => review("comment")}>
              View comments
            </MenuItem>
          ) : (
            <>
              <MenuItem onSelect={() => review("comment")}>Add note…</MenuItem>
              <MenuItem onSelect={() => review("revise")}>
                Suggest a revision…
              </MenuItem>
              <MenuItem onSelect={() => review("source")}>
                Find source…
              </MenuItem>
            </>
          )}
        </>
      ) : target?.kind === "link" ? (
        <PdfLinkMenuItems
          href={target.href}
          open={() => onOpenLink(target.href)}
        />
      ) : target?.kind === "page" ? (
        <PdfPageMenuItems
          text={text}
          readOnly={readOnly}
          actions={{
            ...actions,
            review: onReview
              ? () =>
                  onReview({
                    intent: "comment",
                    anchor: target.regionAnchor ?? {
                      page: target.page,
                      region: null,
                      quote: "",
                      point: target.point,
                    },
                  })
              : undefined,
          }}
        />
      ) : null}
    </ContextMenu>
  );
}
