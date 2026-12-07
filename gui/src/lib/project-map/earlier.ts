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
  label: string;
  line: number;
  column: string;
  before: string;
  after: string;
}

/** Cells of the same row and column whose text differs between readings. */
export function cellChanges(before: TableGrid, after: TableGrid): CellChange[] {
  const key = (row: TableGrid["rows"][number]) =>
    `${row.label}\u0000${row.line}`;
  const earlier = new Map(before.rows.map((row) => [key(row), row]));
  const found: CellChange[] = [];
  for (const row of after.rows) {
    const old = earlier.get(key(row));
    if (!old) continue;
    row.cells.forEach((cell, index) => {
      const was = old.cells[index];
      if (was !== undefined && was !== cell)
        found.push({
          label: row.label,
          line: row.line,
          column:
            after.columns[index] || before.columns[index] || `(${index + 1})`,
          before: was,
          after: cell,
        });
    });
  }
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
