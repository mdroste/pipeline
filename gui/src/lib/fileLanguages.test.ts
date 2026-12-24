import { describe, expect, it } from "vitest";
import { completionFiles, REFERENCE_BEING_TYPED } from "./fileLanguages";

describe("completing references", () => {
  it("reads the bibliographies and the paper's folder before other tables", () => {
    const files = [
      ...Array.from({ length: 60 }, (_, n) => ({
        path: `output/tables/t${n}.tex`,
      })),
      { path: "paper/main.tex" },
      { path: "paper/refs.bib" },
      { path: "paper/figure.pdf" },
    ];
    const read = completionFiles(files, "paper/main.tex");
    expect(read).toHaveLength(40);
    expect(read.slice(0, 3).map((file) => file.path)).toEqual([
      "paper/refs.bib",
      "paper/main.tex",
      "output/tables/t0.tex",
    ]);
  });

  it.each([
    ["\\cite{", true],
    ["\\citep[see][p.~3]{old, ne", true],
    ["\\textcite{", true],
    ["\\parencite*{", true],
    ["\\cref{", true],
    ["\\Cref{fig:a,", true],
    ["\\cpageref{", true],
    ["\\section{", false],
    ["\\cite{done}", false],
  ])("%s", (text, typing) => {
    expect(REFERENCE_BEING_TYPED.test(text)).toBe(typing);
  });
});
