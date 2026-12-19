// Marks report table columns whose body cells are all numbers, so they align
// right with tabular figures (`.report-number` in App.css): coefficients,
// standard errors in parentheses, significance stars, percentages and
// thousands separators. A column the author aligned explicitly keeps it.

interface HastNode {
  type: string;
  tagName?: string;
  value?: string;
  properties?: Record<string, unknown>;
  children?: HastNode[];
}

const NUMBER =
  /^[([]?[+\u2212-]?(?:\d{1,3}(?:,\d{3})+|\d+)?(?:\.\d+)?(?:e[+\u2212-]?\d+)?%?[)\]]?(?:\*{1,3}|[\u2020\u2021])?$/i;
const PLACEHOLDERS = new Set(["", "-", "\u2013", "\u2014", "\u2212", "."]);

/** Whether a cell's text reads as one number. */
export function isNumericCell(value: string): boolean {
  const text = value.replace(/\s+/g, "");
  return /\d/.test(text) && NUMBER.test(text);
}

function text(node: HastNode): string {
  if (node.type === "text") return node.value ?? "";
  return (node.children ?? []).map(text).join("");
}

function elements(node: HastNode, tag: string): HastNode[] {
  const found: HastNode[] = [];
  for (const child of node.children ?? []) {
    if (child.type !== "element") continue;
    if (child.tagName === tag) found.push(child);
    else if (child.tagName !== "table") found.push(...elements(child, tag));
  }
  return found;
}

function aligned(cell: HastNode): boolean {
  const { align, style } = cell.properties ?? {};
  return !!align || (typeof style === "string" && /text-align/i.test(style));
}

function markTable(table: HastNode) {
  const rows = elements(table, "tr").map((row) =>
    (row.children ?? []).filter(
      (cell) =>
        cell.type === "element" &&
        (cell.tagName === "td" || cell.tagName === "th"),
    ),
  );
  const body = rows.filter((row) => row.some((cell) => cell.tagName === "td"));
  const width = Math.max(0, ...rows.map((row) => row.length));
  for (let column = 0; column < width; column++) {
    const values = body
      .map((row) => row[column])
      .filter((cell): cell is HastNode => !!cell)
      .map((cell) => text(cell).trim())
      .filter((value) => !PLACEHOLDERS.has(value));
    if (!values.length || !values.every(isNumericCell)) continue;
    for (const row of rows) {
      const cell = row[column];
      if (!cell || aligned(cell)) continue;
      const properties = (cell.properties ??= {});
      const existing = properties.className;
      properties.className = [
        ...(Array.isArray(existing) ? existing : existing ? [existing] : []),
        "report-number",
      ];
    }
  }
}

function walk(node: HastNode) {
  if (node.type === "element" && node.tagName === "table") markTable(node);
  for (const child of node.children ?? []) walk(child);
}

/** A rehype plugin; see the header comment. */
export default function rehypeNumericColumns() {
  return (tree: HastNode) => walk(tree);
}
