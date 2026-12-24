import { expect, it } from "vitest";
import { cellChanges } from "./earlier";
import type { TableGrid } from "./types";

const row = (label: string, line: number, ...cells: string[]) => ({
  label,
  line,
  cells,
});
const panels = (): TableGrid => ({
  columns: ["(1)", "(2)"],
  rows: [
    row("Panel A", 0, "", ""),
    row("Minimum wage", 0, "0.045", "0.021"),
    row("Minimum wage", 1, "(0.020)", "(0.013)"),
    row("Observations", 0, "48,210", "48,210"),
    row("Panel B", 0, "", ""),
    row("Minimum wage", 0, "0.112", "0.301"),
    row("Minimum wage", 1, "(0.043)", "(0.055)"),
    row("Observations", 0, "21,000", "21,000"),
  ],
});

it("compares each cell with its own panel's", () => {
  const after = panels();
  after.rows[5].cells[0] = "0.118";
  expect(cellChanges(panels(), after)).toEqual([
    {
      row: 5,
      label: "Panel B, Minimum wage",
      line: 0,
      column: "(1)",
      before: "0.112",
      after: "0.118",
    },
  ]);
});

it("tells repeated rows without headings apart by their order", () => {
  const plain = (grid: TableGrid) => ({
    ...grid,
    rows: grid.rows.filter((row) => !row.label.startsWith("Panel")),
  });
  const after = panels();
  after.rows[7].cells[1] = "21,001";
  expect(
    cellChanges(plain(panels()), plain(after)).map((change) => [
      change.label,
      change.before,
      change.after,
    ]),
  ).toEqual([["Observations", "21,000", "21,001"]]);
});

it("reports nothing for a repeated row it cannot place", () => {
  const after = panels();
  after.rows = after.rows.slice(4);
  after.rows[0].label = "Panel C";
  expect(cellChanges(panels(), after)).toEqual([]);
});

it("finds a row with a name of its own under a renamed heading", () => {
  const grid = (heading: string, value: string): TableGrid => ({
    columns: ["(1)"],
    rows: [row(heading, 0, ""), row("Effect", 0, value)],
  });
  expect(
    cellChanges(grid("Panel A", "0.1"), grid("Panel A. All", "0.2")),
  ).toMatchObject([{ label: "Effect", before: "0.1", after: "0.2" }]);
});

it("finds a column by its heading, and never by a number that moved", () => {
  const grid = (columns: string[], cells: string[]): TableGrid => ({
    columns,
    rows: [row("Effect", 0, ...cells)],
  });
  const changes = (before: TableGrid, after: TableGrid) =>
    cellChanges(before, after).map(({ column, before, after }) => [
      column,
      before,
      after,
    ]);
  // A column put in front renumbers the others.
  expect(
    changes(
      grid(["(1) OLS", "(2) IV"], ["0.1", "0.2"]),
      grid(["(1) Raw", "(2) OLS", "(3) IV"], ["0.7", "0.1", "0.3"]),
    ),
  ).toEqual([["(3) IV", "0.2", "0.3"]]);
  expect(
    changes(
      grid(["(1)", "(2)"], ["0.1", "0.2"]),
      grid(["(1)", "(2)", "(3)"], ["0.7", "0.1", "0.2"]),
    ),
  ).toEqual([]);
  // Headings in a row that starts with a label.
  const labelled = (names: string[], cells: string[]): TableGrid => ({
    columns: ["column 1", "column 2"],
    rows: [row("Dep. var.", 0, ...names), row("Effect", 0, ...cells)],
  });
  expect(
    cellChanges(
      labelled(["Entry", "Exit"], ["0.1", "0.2"]),
      labelled(["Exit", "Entry"], ["0.2", "0.1"]),
    ).filter((change) => change.label === "Effect"),
  ).toEqual([]);
});

it("reports nothing for a row that went to another panel or gained a line", () => {
  const grid = (...rows: TableGrid["rows"]): TableGrid => ({
    columns: ["(1)"],
    rows,
  });
  expect(
    cellChanges(
      grid(
        row("Panel A", 0, ""),
        row("Size", 0, "0.1"),
        row("Panel B", 0, ""),
        row("Age", 0, "0.2"),
      ),
      grid(
        row("Panel A", 0, ""),
        row("Age", 0, "0.3"),
        row("Panel B", 0, ""),
        row("Size", 0, "0.4"),
      ),
    ),
  ).toEqual([]);
  expect(
    cellChanges(
      grid(row("Size", 0, "0.1"), row("Size", 1, "(0.02)")),
      grid(
        row("Size", 0, "0.1"),
        row("Size", 1, "[0.03]"),
        row("Size", 2, "(0.02)"),
      ),
    ),
  ).toEqual([]);
  // Panels named in the middle of the table, the first of them dropped.
  const panel = (name: string, value: string) => [
    row("Size", 1, name),
    row("Size", 0, value),
  ];
  expect(
    cellChanges(
      grid(...panel("Men", "0.1"), ...panel("Women", "0.2")),
      grid(...panel("Women", "0.2"), ...panel("All", "0.3")),
    ),
  ).toEqual([]);
});
