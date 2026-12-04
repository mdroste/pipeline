import { describe, expect, it } from "vitest";
import { splitReport } from "./reportChunks";

describe("report paging", () => {
  it("keeps every character when dividing a large report", () => {
    const text =
      "# Review\n\n" +
      Array.from(
        { length: 30 },
        (_, i) => `## Finding ${i}\n\nEvidence ${i}.\n\n`,
      ).join("");
    const chunks = splitReport(text, 90);
    expect(chunks.length).toBeGreaterThan(1);
    expect(chunks.map((chunk) => chunk.markdown).join("")).toBe(text);
    expect(chunks.at(-1)?.markdown).toContain("Evidence 29");
  });
  it("keeps fences intact and makes oversized blocks readable as source text", () => {
    const text =
      "# Report\n\n```js\n" +
      "const x = 1;\n".repeat(20) +
      "```\n\n## End\n\nLast sentence.";
    const chunks = splitReport(text, 100);
    expect(chunks.map((chunk) => chunk.markdown).join("")).toBe(text);
    expect(chunks.filter((chunk) => chunk.plain).length).toBeGreaterThan(1);
    expect(chunks.at(-1)).toMatchObject({ plain: false, title: "End" });
  });
  it("carries link definitions across parts", () => {
    const chunks = splitReport(
      "# First\n\nSee [the source][ref].\n\n" +
        "A paragraph.\n\n".repeat(10) +
        "[ref]: https://example.com\n",
      80,
    );
    expect(
      chunks.find((chunk) => chunk.markdown.includes("See [the source]"))
        ?.markdown,
    ).toContain("[ref]: https://example.com");
  });
  it("carries only the definitions a part refers to", () => {
    const chunks = splitReport(
      "# First\n\nA claim.[^a]\n\n" +
        "A paragraph.\n\n".repeat(6) +
        "## Second\n\nAnother claim, see [src].\n\n" +
        "A paragraph.\n\n".repeat(6) +
        "## Notes\n\n[^a]: Zanzibar footnote with [src].\n\n[src]: https://example.com\n",
      120,
    );
    const holding = (text: string) =>
      chunks.filter((chunk) => chunk.markdown.includes(text));
    expect(holding("Zanzibar").map((chunk) => chunk.title)).toEqual([
      "First",
      "Notes",
    ]);
    const first = holding("A claim.")[0].markdown;
    expect(first).toContain("[src]: https://example.com");
    expect(holding("[src]: https://example.com")).toHaveLength(3);
    expect(holding("Another claim")[0].markdown).not.toContain("Zanzibar");
  });
});

it.each([
  ["$$", "$$"],
  [String.raw`\[`, String.raw`\]`],
])("keeps a %s display together at a part boundary", (open, close) => {
  const equation = `${open}\n\\hat{\\sigma}_K = 0.67\n${close}`;
  const chunks = splitReport(
    "# First\n\nA paragraph.\n\n" + equation + "\n\n## End",
    48,
  );
  expect(
    chunks.some((chunk) => !chunk.plain && chunk.markdown.includes(equation)),
  ).toBe(true);
});
