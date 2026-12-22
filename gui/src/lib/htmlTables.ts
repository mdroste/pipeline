// Tables the PDF parser saves as HTML, rewritten as Markdown tables so the
// report viewer can show them. Markdown on screen drops raw HTML tags, which
// would run a table's cells together.

const TABLE = /<table\b[\s\S]*?<\/table>/gi;
const MAX_COLUMNS = 60;

function cellText(cell: Element): string {
  return (cell.textContent ?? "")
    .replace(/\s+/g, " ")
    .trim()
    .replace(/\|/g, "\\|");
}

/** One HTML table as Markdown, or null when it has no cells. */
function markdownTable(html: string): string | null {
  // A parsed document is inert: it runs no scripts and loads nothing.
  const document = new DOMParser().parseFromString(html, "text/html");
  const rows: string[][] = [];
  Array.from(document.querySelectorAll("tr")).forEach((row, index) => {
    const cells = (rows[index] ??= []);
    let column = 0;
    for (const cell of Array.from(row.children)) {
      while (cells[column] !== undefined) column += 1;
      const span = (name: string) =>
        Math.min(
          MAX_COLUMNS,
          Math.max(1, Number(cell.getAttribute(name)) || 1),
        );
      const [across, down] = [span("colspan"), span("rowspan")];
      for (let r = 0; r < down; r += 1) {
        const target = (rows[index + r] ??= []);
        for (let c = 0; c < across; c += 1)
          target[column + c] = r === 0 && c === 0 ? cellText(cell) : "";
      }
      column += across;
    }
  });
  const width = Math.max(0, ...rows.map((row) => row.length));
  if (!width || width > MAX_COLUMNS) return null;
  const line = (cells: string[]) =>
    `| ${Array.from({ length: width }, (_, i) => cells[i] ?? "").join(" | ")} |`;
  return [
    line(rows[0]),
    `|${" --- |".repeat(width)}`,
    ...rows.slice(1).map(line),
  ].join("\n");
}

/** The extracted text for reading: tables as tables, and its page markers as
 * page numbers, since Markdown would print the marker itself. The first one
 * goes, so the text opens on its title. */
export const readableDocument = (markdown: string) =>
  htmlTablesToMarkdown(markdown)
    .replace(/^\s*<!--\s*PAGE\s+\d+\s*-->\s*/i, "")
    .replace(/^<!--\s*PAGE\s+(\d+)\s*-->[ \t]*$/gim, "\n*Page $1*\n");

/** Every HTML table in `markdown` as a Markdown table. */
export function htmlTablesToMarkdown(markdown: string): string {
  if (!/<table\b/i.test(markdown)) return markdown;
  return markdown.replace(TABLE, (html) => {
    const table = markdownTable(html);
    return table ? `\n\n${table}\n\n` : html;
  });
}
