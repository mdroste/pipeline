import { beforeEach, expect, it } from "vitest";
import { savedPaper, savePaper } from "./latexPaper";

beforeEach(() => localStorage.clear());

const paper = { projectId: "p1", root: "draft/schools.tex" };

it("keeps one choice for each report", () => {
  expect(savedPaper("a")).toBeNull();
  savePaper("a", paper);
  savePaper("b", { projectId: "p2", root: "main.tex" });
  savePaper("a", { ...paper, root: "old/schools.tex" });
  expect(savedPaper("a")).toEqual({ ...paper, root: "old/schools.tex" });
  savePaper("a", null);
  expect(savedPaper("a")).toBeNull();
  expect(savedPaper("b")).toEqual({ projectId: "p2", root: "main.tex" });
});

it("forgets the oldest of very many", () => {
  for (let run = 0; run < 101; run++) savePaper(`run-${run}`, paper);
  expect(savedPaper("run-0")).toBeNull();
  expect(savedPaper("run-1")).toEqual(paper);
  expect(savedPaper("run-100")).toEqual(paper);
});

it("starts over when the saved choices can't be read", () => {
  localStorage.setItem("pipeline.ui.latexPapers", '{"a":1}');
  expect(savedPaper("a")).toBeNull();
  localStorage.setItem(
    "pipeline.ui.latexPapers",
    '[["a",1],["b","p1","x.tex"]',
  );
  savePaper("a", paper);
  expect(savedPaper("a")).toEqual(paper);
});
