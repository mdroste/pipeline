import { render, screen } from "@testing-library/react";
import { expect, it } from "vitest";
import ResearchTablePreview, {
  parseResearchTable,
} from "./ResearchTablePreview";
it("preserves quoted delimiters, multiline cells, escaped quotes, and numeric text", () => {
  expect(
    parseResearchTable(
      'name,value\r\n"a,b","1.00"\r\n"two\nlines","say ""yes"""',
      ",",
    ),
  ).toEqual({
    rows: [
      ["name", "value"],
      ["a,b", "1.00"],
      ["two\nlines", 'say "yes"'],
    ],
    truncated: false,
    error: null,
  });
});
it("bounds rows and exposes malformed input", () => {
  expect(parseResearchTable("a\nb\nc", ",", 2)).toMatchObject({
    rows: [["a"], ["b"]],
    truncated: true,
  });
  expect(parseResearchTable('"unfinished', ",").error).toBeTruthy();
});
it("shows the source text when the table cannot be parsed", () => {
  render(<ResearchTablePreview text={'size\n5" sample'} path="data.csv" />);
  expect(screen.getByText(/Couldn.t read a quoted field/)).toBeVisible();
  expect(screen.getByText(/5" sample/)).toBeVisible();
});
it("keeps the first record and labels a clipped table without changing its numbers", () => {
  render(
    <ResearchTablePreview
      path="trade.csv"
      text={Array(201).fill("goods,-1.20").join("\n")}
    />,
  );
  expect(screen.getByText("trade.csv")).toBeVisible();
  expect(screen.getByText(/Rows 1–200.*limited/)).toBeVisible();
  expect(screen.getAllByRole("columnheader")).toHaveLength(2);
  expect(screen.getAllByText("-1.20")).toHaveLength(200);
  expect(screen.getAllByText("-1.20")[0]).toHaveClass("tabular-nums");
});
