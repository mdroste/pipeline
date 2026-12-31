import { expect, it } from "vitest";
import type { FileTable } from "../../../lib/fileWorkspaceClient";
import { explore } from "./ExploreTable";

const column = (values: (string | null)[]): FileTable => ({
  columns: ["wage"],
  rows: values.map((value) => [value]),
  start: 0,
  pageSize: 200,
  totalRows: values.length,
  sheet: null,
  sheets: [],
});
const sorted = (table: FileTable, sort: "ascending" | "descending") =>
  explore(table, { column: 0, filter: "contains", text: "", sort }).indices.map(
    (index) => table.rows[index][0],
  );

it("sorts numbers by value when a cell in the column is text", () => {
  const table = column([
    "0.5",
    "0.25",
    "-10",
    null,
    "-5",
    "NA",
    "1e3",
    "(D)",
    "2.5",
  ]);
  const text = (values: (string | null)[]) => values.slice(6, 8).sort();
  const up = sorted(table, "ascending");
  expect(up.slice(0, 6)).toEqual(["-10", "-5", "0.25", "0.5", "2.5", "1e3"]);
  // Descending puts the largest number first, not the text.
  const down = sorted(table, "descending");
  expect(down.slice(0, 6)).toEqual(["1e3", "2.5", "0.5", "0.25", "-5", "-10"]);
  for (const values of [up, down]) {
    expect(text(values)).toEqual(["(D)", "NA"]);
    expect(values[8]).toBeNull();
  }
});

it("still sorts a text column as a reader would", () => {
  const table = column(["w10", "w9", null, "w1"]);
  expect(sorted(table, "ascending")).toEqual(["w1", "w9", "w10", null]);
  expect(sorted(table, "descending")).toEqual(["w10", "w9", "w1", null]);
});
