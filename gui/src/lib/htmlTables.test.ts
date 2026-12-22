import { describe, expect, it } from "vitest";
import { htmlTablesToMarkdown, readableDocument } from "./htmlTables";

describe("htmlTablesToMarkdown", () => {
  it("keeps cells apart, spans and formulas included", () => {
    const html =
      '<table border=1><tr><td colspan="2">Wages | hours</td><td>N</td></tr><tr><td rowspan="2">$\\Delta w$</td><td>1.2</td><td>40</td></tr><tr><td>(0.3)</td><td></td></tr></table>';
    expect(htmlTablesToMarkdown(`Before\n\n${html}\n\nAfter`)).toBe(
      [
        "Before\n\n\n",
        "| Wages \\| hours |  | N |",
        "| --- | --- | --- |",
        "| $\\Delta w$ | 1.2 | 40 |",
        "|  | (0.3) |  |",
        "\n\n\nAfter",
      ].join("\n"),
    );
  });

  it("leaves text without a table as it is", () => {
    expect(htmlTablesToMarkdown("a < b and <tablet>")).toBe(
      "a < b and <tablet>",
    );
    expect(htmlTablesToMarkdown("<table></table>")).toBe("<table></table>");
  });

  it("prints page markers as page numbers", () => {
    expect(
      readableDocument("<!-- PAGE 1 -->\n\n# Title\n<!-- PAGE 2 -->\nText"),
    ).toBe("# Title\n\n*Page 2*\n\nText");
  });
});
