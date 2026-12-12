import { describe, expect, it, vi, afterEach } from "vitest";
import {
  capturedPdfHash,
  locatePassage,
  mapPdfPassage,
  newCitations,
  quoteRanges,
  revisionChecks,
  sourceAnchor,
  sourceLineEndings,
  sourceKey,
} from "./passageReview";
import { studioClient, type BuildReceipt } from "./studioClient";

describe("source and PDF passage review", () => {
  afterEach(() => vi.restoreAllMocks());
  it("preserves original UTF-16 and CRLF boundaries when text moves", () => {
    const original = "𝛽\r\nThe effect may be 2%.\r\n";
    const a = sourceAnchor(original, 4, original.length - 2);
    expect(a.line).toBe(2);
    expect(sourceLineEndings(original, "Line one\nLine two")).toBe(
      "Line one\r\nLine two",
    );
    expect(sourceAnchor("First\rSecond", 6, 12).line).toBe(2);
    expect(locatePassage("prefix\r\n" + original, a)).toBe(12);
    expect(locatePassage(original.replace("may", "must"), a)).toBeNull();
    expect(sourceKey("main.tex", "draft")).not.toBe(sourceKey("main.tex"));
  });
  it("refuses ambiguous quotations and preserves source whitespace in PDF matches", () => {
    const phrase = "The   estimate\r\nvaries.";
    const matches = quoteRanges(phrase + "\n" + phrase, "The estimate varies.");
    expect(matches.map((m) => [m.quote, m.line])).toEqual([
      [phrase, 1],
      [phrase, 3],
    ]);
    expect(
      locatePassage("aaaa", {
        ...sourceAnchor("a", 0, 1),
        before: "",
        after: "",
      }),
    ).toBeNull();
    expect(quoteRanges("Use (x+y) here.", "(x+y)")).toHaveLength(1);
  });
  it("checks numbers, qualifications and reference keys independently", () => {
    expect(revisionChecks("It may yield 2%.", "It yields 3%.")).toEqual([
      "numbers",
      "qualifiers",
    ]);
    expect(
      newCitations(
        "See \\citep{old,study} or [@other].",
        "\\textcite{study,missing} [@other]",
      ),
    ).toEqual(["missing"]);
  });
  it("matches only the recorded input bytes in the recorded Quarto copy", async () => {
    const content = "Results\r\nThe estimate\r\nvaries.";
    const editor = vi
      .spyOn(studioClient, "editor")
      .mockImplementation(async (_ws, path, cp) => ({
        path,
        checkpointId: cp,
        hash: path.endsWith("old.qmd") ? "changed" : "a",
        content,
      }));
    const build = {
      sourceScope: { directory: "paper", checkpointId: "copy1" },
      sourceManifest: {
        files: [
          { path: "main.qmd", contentHash: "a" },
          { path: "old.qmd", contentHash: "b" },
        ],
      },
    } as BuildReceipt;
    const matches = await mapPdfPassage("ws", build, {
      page: 2,
      region: null,
      quote: "The estimate varies.",
    });
    expect(editor).toHaveBeenCalledWith("ws", "paper/main.qmd", "copy1");
    expect(
      matches.map((m) => [m.source.path, m.anchor.line, m.method]),
    ).toEqual([["paper/main.qmd", 2, "Text match"]]);
    expect(capturedPdfHash({ files: [{ contentHash: "bytes" }] })).toBe(
      "bytes",
    );
  });
  it("can find a source line for a PDF region with no extracted text", async () => {
    const build = {
      executionId: "build",
      mappingArtifactId: "sync",
      sourceScope: { directory: "", checkpointId: null },
      sourceManifest: { files: [{ path: "main.tex", contentHash: "a" }] },
    } as BuildReceipt;
    vi.spyOn(studioClient, "editor").mockResolvedValue({
      path: "main.tex",
      checkpointId: null,
      hash: "a",
      content: "Before\r\n\\input{data}\r\nEnd",
    });
    const sync = vi.spyOn(studioClient, "sync").mockResolvedValue({
      result: "mapped",
      scope: "build",
      candidates: [{ sourcePath: "main.tex", line: 2 }],
    });
    const found = await mapPdfPassage("ws", build, {
      page: 3,
      region: null,
      point: { x: 81, y: 201 },
      quote: "",
    });
    expect(sync).toHaveBeenCalledWith("ws", "build", {
      page: 3,
      x: 81,
      y: 201,
    });
    expect(found[0].anchor.quote).toBe("\\input{data}");
    expect(found[0].method).toBe("SyncTeX");
  });
});
