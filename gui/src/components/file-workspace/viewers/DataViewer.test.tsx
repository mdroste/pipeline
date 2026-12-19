import { fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import * as clipboard from "../../../lib/clipboard";
import DataViewer from "./DataViewer";
import type {
  DataDictionary,
  FileAdapter,
  FileTable,
} from "../../../lib/fileWorkspaceClient";

afterEach(() => vi.restoreAllMocks());

const survey: DataDictionary = {
  format: "stata",
  release: "118",
  rows: 101,
  variableCount: 3,
  label: "Household survey",
  timestamp: "28 Oct 2026 09:30",
  variables: [
    { name: "id", storageType: "long", displayFormat: "%12.0g" },
    {
      name: "sex",
      label: "Sex of respondent",
      storageType: "byte",
      displayFormat: "%8.0g",
      valueLabels: "sexlbl",
    },
    { name: "income", storageType: "double", displayFormat: "%10.2f" },
  ],
  valueLabels: [
    {
      name: "sexlbl",
      labels: [
        { value: "1", label: "Male" },
        { value: "2", label: "Female" },
        { value: ".a", label: "Refused" },
      ],
      omitted: 2,
    },
  ],
  notes: [],
  rowsReadable: true,
};

function page(
  rows: (string | null)[][],
  start: number,
  extra: Partial<FileTable>,
): FileTable {
  const next = start + rows.length;
  return {
    columns: ["id", "sex", "income"],
    rows,
    start,
    pageSize: 100,
    totalRows: next,
    sheet: null,
    sheets: [],
    preview: {
      nextOffset: next < 101 ? next : null,
      endReached: next >= 101,
      columnCount: 3,
      clipped: [],
      approximate: false,
      stamp: "1",
    },
    ...extra,
  };
}

it("shows a Stata file's header and variables without reading rows", async () => {
  const table = vi.fn();
  const dictionary = vi.fn(async () => survey);
  const adapter: FileAdapter = { id: "w", read: vi.fn(), table, dictionary };
  render(
    <DataViewer
      adapter={adapter}
      path="panel.dta"
      version="1"
      fallback={null}
    />,
  );
  const variables = await screen.findByRole("table", {
    name: "Variables: panel.dta",
  });
  expect(
    screen.getByText("Stata 118 · 101 observations · 3 variables"),
  ).toBeVisible();
  expect(
    screen.getByText("Household survey · Saved 28 Oct 2026 09:30"),
  ).toBeVisible();
  const sex = within(variables).getByRole("row", { name: /sex/ });
  expect(sex).toHaveTextContent("Sex of respondent");
  expect(sex).toHaveTextContent("byte");
  expect(sex).toHaveTextContent("%8.0g");
  expect(within(sex).getByText("sexlbl")).toHaveAttribute(
    "title",
    "1 Male · 2 Female · .a Refused · and 2 more",
  );
  expect(
    within(screen.getByRole("region", { name: "Value labels" })).getByText(
      "1 Male · 2 Female · .a Refused · and 2 more",
    ),
  ).toBeVisible();
  expect(dictionary).toHaveBeenCalledWith("panel.dta");
  expect(table).not.toHaveBeenCalled();
});

it("pages a Stata file's rows with value labels and missing codes", async () => {
  const table = vi.fn(
    async (
      _path: string,
      _sheet: string | null,
      start: number,
      resume?: { offset: number },
    ) =>
      !resume
        ? page(
            [
              ["1", "1", "1234.5"],
              ["2", null, null],
              ...Array.from({ length: 98 }, (_, i) => [`${i + 3}`, "2", "1"]),
            ],
            0,
            {
              missingCodes: [
                { row: 1, column: 1, code: ".a" },
                { row: 1, column: 2, code: ".z" },
              ],
              valueLabels: {
                "1": { "1": "Male", "2": "Female", ".a": "Refused" },
              },
            },
          )
        : page([["101", null, "7"]], start, {
            missingCodes: [{ row: 0, column: 1, code: "." }],
          }),
  );
  const adapter: FileAdapter = {
    id: "w",
    read: vi.fn(),
    table,
    dictionary: vi.fn(async () => survey),
  };
  render(
    <DataViewer
      adapter={adapter}
      path="panel.dta"
      version="1"
      fallback={null}
    />,
  );
  fireEvent.click(await screen.findByRole("radio", { name: "Rows" }));
  expect(await screen.findByText("First 100 rows · 3 columns")).toBeVisible();
  expect(table).toHaveBeenCalledWith("panel.dta", null, 0);
  const rows = within(screen.getByRole("table", { name: "Table: panel.dta" }));
  expect(rows.getAllByText("Male")[0]).toHaveAttribute(
    "title",
    "Male (stored as 1)",
  );
  expect(rows.getByText("Refused")).toHaveAttribute("data-missing", "true");
  expect(rows.getByText(".z")).toHaveAttribute("data-missing", "true");
  fireEvent.click(screen.getByRole("button", { name: "Load more" }));
  expect(await screen.findByText("101 rows · 3 columns")).toBeVisible();
  expect(table).toHaveBeenLastCalledWith("panel.dta", null, 100, {
    offset: 100,
    stamp: "1",
  });
  // The second page's codes land on its own rows; earlier labels still apply.
  const last = rows.getByRole("row", { name: /^101/ });
  expect(within(last).getByText(".")).toHaveAttribute("data-missing", "true");
  expect(rows.getByText("Refused")).toBeVisible();
  fireEvent.click(screen.getByRole("radio", { name: "Variables" }));
  expect(
    await screen.findByRole("table", { name: "Variables: panel.dta" }),
  ).toBeVisible();
});

it("lists a Parquet file's columns, and says how many are not listed", async () => {
  const adapter: FileAdapter = {
    id: "w",
    read: vi.fn(),
    table: vi.fn(),
    dictionary: vi.fn(async () => ({
      format: "parquet" as const,
      writtenBy: "parquet-cpp-arrow version 14.0.2",
      rows: 1_000_000,
      variableCount: 5_002,
      variables: [
        { name: "id", storageType: "int64" },
        { name: "tags", storageType: "list of string" },
      ],
      valueLabels: [],
      notes: [],
      rowsReadable: false,
    })),
  };
  render(
    <DataViewer
      adapter={adapter}
      path="big.parquet"
      version="1"
      fallback={null}
    />,
  );
  const columns = await screen.findByRole("table", {
    name: "Columns: big.parquet",
  });
  expect(
    screen.getByText("Parquet · 1,000,000 rows · 5,002 columns"),
  ).toBeVisible();
  expect(
    screen.getByText("Written by parquet-cpp-arrow version 14.0.2"),
  ).toBeVisible();
  expect(
    screen.getByText("Showing the first 2 columns of 5,002."),
  ).toBeVisible();
  expect(
    within(columns)
      .getAllByRole("columnheader")
      .map((h) => h.textContent),
  ).toEqual(["#", "Name", "Type"]);
  expect(within(columns).getByText("list of string")).toBeVisible();
  fireEvent.change(
    screen.getByRole("searchbox", { name: "Search column names" }),
    { target: { value: "TAGS" } },
  );
  expect(screen.getByRole("row", { name: /tags/ })).toHaveTextContent(/^2tags/);
  expect(screen.queryByRole("button", { name: "Copy name id" })).toBeNull();
  expect(adapter.table).not.toHaveBeenCalled();
  expect(screen.queryByRole("radio", { name: "Rows" })).toBeNull();
});

it("says why a data file cannot be read, above the fallback", async () => {
  const adapter: FileAdapter = {
    id: "w",
    read: vi.fn(),
    dictionary: vi.fn(async () => {
      throw { message: "Stata release 105 is not supported." };
    }),
  };
  render(
    <DataViewer
      adapter={adapter}
      path="old.dta"
      version="1"
      fallback={<p>Data file · 2.0 KB</p>}
    />,
  );
  expect(
    await screen.findByText(
      "Couldn't read this data file. Stata release 105 is not supported.",
    ),
  ).toBeVisible();
  expect(screen.getByText("Data file · 2.0 KB")).toBeVisible();
});

it("searches the dictionary beyond the preview, keeps source positions and copies the stored name", async () => {
  const table = vi.fn();
  const copy = vi.spyOn(clipboard, "copyText").mockResolvedValue(true);
  const dictionary = vi.fn(async () => ({
    ...survey,
    variables: [
      ...survey.variables.slice(0, 2),
      {
        name: "w_hr",
        label: "Hourly earnings",
        storageType: "double",
        valueLabels: "pay",
      },
    ],
    valueLabels: [
      ...survey.valueLabels,
      {
        name: "pay",
        labels: [
          ...Array.from({ length: 12 }, (_, i) => ({
            value: String(i),
            label: "standard",
          })),
          { value: "13", label: "Piece rate" },
        ],
        omitted: 3,
      },
    ],
  }));
  render(
    <DataViewer
      adapter={{ id: "w", read: vi.fn(), dictionary, table }}
      path="wages.dta"
      version="1"
      fallback={null}
    />,
  );
  const search = await screen.findByRole("searchbox");
  const find = (value: string) =>
    fireEvent.change(search, { target: { value } });
  for (const term of [" hourly EARNINGS ", "w_hr", "piece rate", "pay"]) {
    find(term);
    expect(screen.getAllByRole("row")).toHaveLength(2);
    expect(screen.getByRole("row", { name: /w_hr/ })).toHaveTextContent(
      /^3w_hr/,
    );
  }
  find("piece rate");
  expect(screen.getByText("13 Piece rate")).toBeVisible();
  expect(screen.getByText("3 value labels omitted")).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Copy name w_hr" }));
  expect(copy).toHaveBeenCalledWith("w_hr", "w_hr");
  find("nonexistent");
  expect(screen.getByText("No matching variables")).toBeVisible();
  expect(screen.getByText("5 value labels omitted from search.")).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Clear" }));
  expect(screen.getAllByRole("row")).toHaveLength(4);
  expect(dictionary).toHaveBeenCalledTimes(1);
  expect(table).not.toHaveBeenCalled();
});
