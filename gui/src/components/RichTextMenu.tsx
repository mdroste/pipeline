// Right-click menus for typeset math, tables and report headings in rendered
// Markdown, such as a message or a report. One handler on the text's container
// finds what was clicked, so KaTeX's many spans and every table cell stay plain
// elements. Links, code blocks and images have their own menus, which open
// first; a handler around this one opens only when nothing here did.
import { type MouseEvent } from "react";
import { keepsNativeMenu } from "../lib/nativeContextMenu";
import { copyText } from "../lib/clipboard";
import { ContextMenu, MenuItem, useContextMenu } from "../ui";

/** A report heading or finding card: its text and its section's Markdown. */
export interface RichTextSection {
  text: string;
  /** Null when the section's source is not at hand. */
  markdown: string | null;
}

type RichTarget =
  | { kind: "math"; tex: string; display: boolean }
  | { kind: "table"; rows: string[][]; markdown: string[][] }
  | ({ kind: "heading" } & RichTextSection);

/** Headings, and the numbered finding cards a report draws as headings. */
const HEADINGS = "h1, h2, h3, h4, h5, h6, .comment-header, .reader-finding";

/** An element's text as read, without KaTeX's hidden MathML copy. */
function readableText(element: Element) {
  const copy = element.cloneNode(true) as Element;
  copy.querySelectorAll(".katex-mathml").forEach((node) => node.remove());
  return (copy.textContent ?? "").replace(/\s+/g, " ").trim();
}

/** An element's text with its math as LaTeX, for Markdown. */
function markdownText(element: Element) {
  const copy = element.cloneNode(true) as Element;
  copy.querySelectorAll(".katex").forEach((math) => {
    const tex = math.querySelector("annotation")?.textContent;
    if (tex) math.replaceWith(`$${tex}$`);
  });
  return readableText(copy);
}

/** A table's cells as text, one array per row, header first. */
export function tableRows(
  table: HTMLTableElement,
  text: (cell: Element) => string = readableText,
): string[][] {
  return [...table.rows].map((row) => [...row.cells].map(text));
}

/** Tab-separated rows, which spreadsheets paste into cells. */
export function tableAsTsv(rows: string[][]) {
  return rows.map((cells) => cells.join("\t")).join("\n");
}

export function tableAsMarkdown(rows: string[][]) {
  const [header = [], ...body] = rows;
  const line = (cells: string[]) =>
    `| ${cells.map((cell) => cell.replace(/\|/g, "\\|")).join(" | ")} |`;
  return [line(header), line(header.map(() => "---")), ...body.map(line)].join(
    "\n",
  );
}

/**
 * With `sections`, headings get a menu too. It receives a heading's source
 * anchor (`data-source-anchor`) and returns its text and section, or null.
 */
export function useRichTextMenu(
  sections?: (anchor: string) => RichTextSection | null,
) {
  const menu = useContextMenu<RichTarget>();
  const onContextMenu = (event: MouseEvent<HTMLElement>) => {
    if (event.defaultPrevented) return;
    if (keepsNativeMenu(event.target, document.getSelection())) return;
    const node = event.target as Node;
    const element =
      node.nodeType === Node.ELEMENT_NODE
        ? (node as Element)
        : node.parentElement;
    if (!element || !event.currentTarget.contains(element)) return;
    const point = { x: event.clientX, y: event.clientY };
    const math = element.closest<HTMLElement>(".katex");
    const tex = math
      ?.querySelector('annotation[encoding="application/x-tex"]')
      ?.textContent?.trim();
    if (math && tex) {
      event.preventDefault();
      const display = Boolean(math.closest(".katex-display"));
      menu.open({ kind: "math", tex, display }, math, point);
      return;
    }
    const table = element.closest("table");
    if (table && event.currentTarget.contains(table)) {
      event.preventDefault();
      menu.open(
        {
          kind: "table",
          rows: tableRows(table),
          markdown: tableRows(table, markdownText),
        },
        table,
        point,
      );
      return;
    }
    if (!sections) return;
    const heading = element.closest<HTMLElement>(HEADINGS);
    if (!heading || !event.currentTarget.contains(heading)) return;
    const anchor = heading.dataset.sourceAnchor;
    const section = anchor ? sections(anchor) : null;
    const text =
      section?.text ||
      readableText(
        heading.querySelector(".comment-title, .reader-title") ?? heading,
      );
    if (!text) return;
    event.preventDefault();
    menu.open(
      { kind: "heading", text, markdown: section?.markdown ?? null },
      heading,
      point,
    );
  };
  const target = menu.target;
  const node = (
    <ContextMenu
      menu={menu}
      label={
        target?.kind === "table"
          ? "Table actions"
          : target?.kind === "heading"
            ? "Heading actions"
            : "Math actions"
      }
    >
      {target?.kind === "math" && (
        <>
          <MenuItem onSelect={() => void copyText(target.tex, "LaTeX")}>
            Copy LaTeX
          </MenuItem>
          <MenuItem
            onSelect={() =>
              void copyText(
                target.display ? `$$\n${target.tex}\n$$` : `$${target.tex}$`,
                "math as Markdown",
              )
            }
          >
            Copy as Markdown
          </MenuItem>
        </>
      )}
      {target?.kind === "table" && (
        <>
          <MenuItem
            description="Pastes into spreadsheet cells"
            onSelect={() => void copyText(tableAsTsv(target.rows), "table")}
          >
            Copy table
          </MenuItem>
          <MenuItem
            onSelect={() =>
              void copyText(
                tableAsMarkdown(target.markdown),
                "table as Markdown",
              )
            }
          >
            Copy as Markdown
          </MenuItem>
        </>
      )}
      {target?.kind === "heading" && (
        <>
          <MenuItem onSelect={() => void copyText(target.text, "heading")}>
            Copy heading text
          </MenuItem>
          {target.markdown && (
            <MenuItem
              onSelect={() =>
                void copyText(target.markdown ?? "", "section as Markdown")
              }
            >
              Copy section as Markdown
            </MenuItem>
          )}
        </>
      )}
    </ContextMenu>
  );
  return { onContextMenu, menu: node };
}
