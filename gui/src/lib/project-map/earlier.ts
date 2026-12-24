// Compare with an earlier copy: what changed in a file since its last change,
// as changed lines with a little context, and, for a table the map reads, as
// the cells whose values moved.

import { lineDiff, type DiffOp } from "../diff";
import type { EarlierCopy, TableGrid } from "./types";

export type LineRow =
  | {
      kind: "same" | "add" | "del";
      text: string;
      before?: number;
      after?: number;
    }
  | { kind: "gap"; count: number };

/** Changed lines with `context` unchanged lines around each run of changes. */
export function changedLines(
  before: string,
  after: string,
  context = 2,
): LineRow[] {
  const ops: DiffOp[] = lineDiff(before, after);
  const numbered: Extract<LineRow, { text: string }>[] = [];
  let a = 1;
  let b = 1;
  for (const op of ops) {
    if (op.type === "same")
      numbered.push({ kind: "same", text: op.text, before: a++, after: b++ });
    else if (op.type === "del")
      numbered.push({ kind: "del", text: op.text, before: a++ });
    else numbered.push({ kind: "add", text: op.text, after: b++ });
  }
  const near = numbered.map((_, index) =>
    numbered
      .slice(Math.max(0, index - context), index + context + 1)
      .some((row) => row.kind !== "same"),
  );
  const rows: LineRow[] = [];
  let skipped = 0;
  numbered.forEach((row, index) => {
    if (near[index]) {
      if (skipped) rows.push({ kind: "gap", count: skipped });
      skipped = 0;
      rows.push(row);
    } else skipped++;
  });
  if (skipped && rows.length) rows.push({ kind: "gap", count: skipped });
  return rows;
}

export interface CellChange {
  /** The row's place in the later reading. */
  row: number;
  /** The row's label, with its panel when the table repeats the label. */
  label: string;
  line: number;
  column: string;
  before: string;
  after: string;
}

type Row = TableGrid["rows"][number];

const HAS_LETTER = /\p{L}/u;
const COUNTED = /^\(\d+\)$/;
const isNumber = (cell: string) =>
  /^[+−-]?(\d+\.?\d*|\.\d+)$/.test(cell.replace(/[*$, ()[\]%]/g, ""));

/** What heads each column: its heading, and the text above the first row of
 * numbers when a label starts those rows. A column's number, "(1)", counts
 * only when it is all there is. */
function headings(grid: TableGrid): string[] {
  const first = grid.rows.findIndex((row) =>
    row.cells.some((cell) => isNumber(cell) && !COUNTED.test(cell)),
  );
  const above = first < 0 ? grid.rows : grid.rows.slice(0, first);
  return grid.columns.map((column, at) => {
    const words = [
      column === `column ${at + 1}` ? "" : column,
      ...above.map((row) => row.cells[at] ?? ""),
    ]
      .join(" ")
      .split(/\s+/)
      .filter(Boolean);
    const named = words.filter((word) => !COUNTED.test(word));
    return (named.length ? named : words).join(" ");
  });
}

/** Where each column of one reading is in another. Where the headings are not
 * the same, a column is the one of its heading. */
function columnsIn(before: TableGrid, after: TableGrid) {
  const was = headings(before);
  const now = headings(after);
  const same =
    was.length === now.length && was.every((name, at) => name === now[at]);
  return (at: number): number | undefined => {
    if (same) return at;
    const name = now[at];
    const once = (names: string[]) =>
      names.indexOf(name) >= 0 &&
      names.indexOf(name) === names.lastIndexOf(name);
    return name && HAS_LETTER.test(name) && once(was) && once(now)
      ? was.indexOf(name)
      : undefined;
  };
}

/** Rows by name, each with the heading above it, such as "Panel A": the last
 * row that holds a label or one text cell and nothing else. `Rows` in the
 * map's `tables.rs` holds the same rules. */
function namedRows(grid: TableGrid) {
  const panels: string[] = [];
  const named = new Map<string, number[]>();
  let panel = "";
  grid.rows.forEach((row, index) => {
    const filled = row.cells.filter(Boolean);
    if (!row.line && !filled.length) panel = row.label;
    else if (row.line && filled.length === 1 && HAS_LETTER.test(filled[0]))
      panel = filled[0];
    panels.push(panel);
    const name = `${row.label}\u0000${row.line}`;
    named.set(name, [...(named.get(name) ?? []), index]);
  });
  const like = (row: Row) => named.get(`${row.label}\u0000${row.line}`) ?? [];
  /** How many lines the labelled row that this row belongs to has. */
  const lines = (at: number) => {
    const first = Math.max(0, at - grid.rows[at].line);
    let count = 0;
    while (grid.rows[first + count]?.line === count) count++;
    return count;
  };
  return { panels, like, lines };
}

/** Cells of the same row and column whose text differs between readings. A
 * label the table repeats is told apart by its panel, then by its order there;
 * where that doesn't say which row or column it was, nothing is reported. */
export function cellChanges(before: TableGrid, after: TableGrid): CellChange[] {
  const was = namedRows(before);
  const now = namedRows(after);
  const column = columnsIn(before, after);
  const found: CellChange[] = [];
  after.rows.forEach((row, at) => {
    let earlier = was.like(row);
    let later = now.like(row);
    const repeats = earlier.length > 1 || later.length > 1;
    const panel = now.panels[at];
    if (repeats) {
      earlier = earlier.filter((index) => was.panels[index] === panel);
      later = later.filter((index) => now.panels[index] === panel);
    }
    if (!earlier.length || earlier.length !== later.length) return;
    const place = earlier[later.indexOf(at)];
    const then = was.panels[place];
    // From one panel to another, or a line among more or fewer of them.
    if (
      then !== panel &&
      (now.panels.includes(then) || was.panels.includes(panel))
    )
      return;
    if (row.line && was.lines(place) !== now.lines(at)) return;
    const old = before.rows[place];
    row.cells.forEach((cell, index) => {
      const from = column(index);
      const text = from === undefined ? undefined : old.cells[from];
      if (text !== undefined && text !== cell)
        found.push({
          row: at,
          label:
            repeats && panel && panel !== row.label
              ? `${panel}, ${row.label}`
              : row.label,
          line: row.line,
          column: after.columns[index] || `(${index + 1})`,
          before: text,
          after: cell,
        });
    });
  });
  return found;
}

/** One sentence on where the earlier copy comes from. */
export function earlierSource(copy: EarlierCopy): string {
  if (!copy.repository)
    return "This folder is not in Git, so there is no earlier copy to compare with.";
  if (!copy.commit)
    return "Git has no earlier copy of this file: it has not changed since it was first committed.";
  const date = new Date(copy.commit.date).toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
    year: "numeric",
  });
  return copy.uncommitted
    ? `The folder’s copy, which is not committed, against the last commit: “${copy.commit.subject}” by ${copy.commit.author}, ${date}.`
    : `The folder’s copy against the one before its last commit: “${copy.commit.subject}” by ${copy.commit.author}, ${date}.`;
}
