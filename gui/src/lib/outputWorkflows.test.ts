import { describe, expect, it, vi } from "vitest";
import { assembleDeck, deckFrames } from "./deckVariant";
import { compareFrames, recordOrigins, updateFrames } from "./deckOrigins";
import { placeExhibit } from "./exhibitPlacement";
import { placeEstimate } from "./estimatePlacement";
import { stageOutputEdits } from "./stageOutputEdits";
import { projectClient } from "./projectClient";
import { studioClient } from "./studioClient";
import { scriptSetup } from "./analysisSetup";
import { suggestBuild } from "../components/research-studio/ManuscriptBuildSheet";
import type { ResearchResultV1 } from "./workbench/executionTypes";

function file(path: string, content: string) {
  return { path, content, hash: "hash", checkpointId: null };
}
const root = "\\documentclass{beamer}\r\n\\begin{document}\r\n";
const a =
  "\\begin{frame}<1-2>{Intro}\r\n\\only<2>{β}\r\n\\note{Speak slowly}\r\n\\end{frame}\r\n";
const b = "\\begin{frame}{Model}\r\n\\input{model}\r\n\\end{frame}\r\n";
const c = "\\begin{frame}{Findings}\r\nResults\r\n\\end{frame}\r\n";
const end = "\\end{document}\r\n";
const parent = file("talks/seminar.tex", root + a + b + c + end);
const result: ResearchResultV1 = {
  resultId: "att",
  sourceExecutionId: "run-1",
  estimate: 0.545,
  units: "points",
  sampleId: "sample",
  specificationId: "ols",
  estimand: "ATT",
  transformation: null,
  artifactLocator: "out.json",
  n: 200,
  confidenceInterval: null,
  standardError: null,
  uncertaintyMethod: null,
};

describe("source-preserving output workflows", () => {
  it("forks selected Beamer frames with overlays, notes and relative includes intact", async () => {
    const frames = deckFrames(parent.content);
    const deck = assembleDeck(
      parent.content,
      frames,
      [1, 0, 2],
      new Set([0, 1]),
    );
    expect(deck).toBe(root + b + a + end);
    const local = file(
      "talks/conference.tex",
      await recordOrigins(deck, parent, [frames[1], frames[0]]),
    );
    const changed = { ...parent, content: parent.content.replace("β", "γ") };
    const { updates, conflicts } = await compareFrames(local, changed);
    expect(updates.map((u) => u.title)).toEqual(["Intro"]);
    expect(conflicts).toEqual([]);
    const refreshed = { ...local, content: updateFrames(local, updates) };
    expect(refreshed.content).toContain("\\only<2>{γ}");
    expect((await compareFrames(refreshed, changed)).updates).toHaveLength(0);
    const conflict = await compareFrames(
      { ...local, content: local.content.replace("β", "δ") },
      changed,
    );
    expect(conflict.updates).toHaveLength(0);
    expect(conflict.conflicts).toEqual(["Intro"]);
  });
  it("refuses to isolate one-line and verbatim frame boundaries", () => {
    expect(() =>
      deckFrames(root + "\\begin{frame}X\\end{frame}\n" + end),
    ).toThrow();
    expect(() =>
      deckFrames(root + a.replace("β", "\\begin{verbatim}") + end),
    ).toThrow();
  });
  it("repoints only the tagged exhibit and rejects a manually changed placement", () => {
    const article = file(
      "paper/main.tex",
      "\\documentclass{article}\r\n\\begin{document}\r\n\\includegraphics{../fig/a.pdf}\r\n" +
        end,
    );
    const placed = placeExhibit(article, "fig/a.pdf");
    const second = placeExhibit(
      { ...article, content: placed.content },
      "fig/a.pdf",
      "fig/b.pdf",
    );
    expect(second.content).toContain("\\includegraphics{../fig/a.pdf}");
    expect(second.content).toContain("\\includegraphics{../fig/b.pdf}");
    expect(() =>
      placeExhibit(
        {
          ...article,
          content: placed.content.replace("% Pipeline exhibit", "% Changed"),
        },
        "fig/a.pdf",
        "fig/b.pdf",
      ),
    ).toThrow();
    expect(
      placeExhibit(file("talks/talk.qmd", "## Results\n"), "fig/a.png").content,
    ).toContain("![](<../fig/a.png>)");
  });
  it.each(["paper.tex", "paper.qmd"])(
    "updates a verified estimate in %s without matching an unrelated number",
    async (path) => {
      const first = await placeEstimate(
        file(path, "Other: 0.55.\r\nOur estimate is {{estimate}} points.\r\n"),
        result,
        2,
      );
      const revised = {
        ...result,
        sourceExecutionId: "run-2",
        estimate: 0.612,
      };
      const update = await placeEstimate(
        file(path, first.content),
        revised,
        3,
        result,
      );
      expect(update.after).toBe("Our estimate is 0.612 points.");
      expect(update.content).toContain("Other: 0.55.");
      await expect(
        placeEstimate(
          file(path, first.content.replace("Our estimate", "Another estimate")),
          revised,
          3,
          result,
        ),
      ).rejects.toThrow();
      await expect(
        placeEstimate(
          file(path, first.content),
          { ...revised, sampleId: "placebo" },
          3,
          result,
        ),
      ).rejects.toThrow();
    },
  );
  it("stops before creating a task when a preview is stale", async () => {
    const source = file("paper.tex", "before");
    const editor = vi
      .spyOn(studioClient, "editor")
      .mockResolvedValue({ ...source, hash: "changed" });
    const mutate = vi.spyOn(projectClient, "mutate");
    try {
      await expect(
        stageOutputEdits("ws", "Update estimate", [
          { source, content: "after" },
        ]),
      ).rejects.toThrow("changed");
      expect(mutate).not.toHaveBeenCalled();
    } finally {
      editor.mockRestore();
      mutate.mockRestore();
    }
  });
  it("suggests document-owned builds in the source directory", () => {
    expect(scriptSetup("talks/new talk.typ", "windows").argv).toEqual([
      "typst",
      "compile",
      "talks/new talk.typ",
      "talks/new talk.pdf",
    ]);
    expect(suggestBuild("talks/new talk.typ")).toMatchObject({
      directory: "talks",
      engine: "typst",
      expectedPdf: "new talk.pdf",
      automaticDependencies: false,
    });
    expect(suggestBuild("grant/app.qmd")).toMatchObject({
      directory: "grant",
      engine: "quarto",
      rootDocument: "app.qmd",
    });
    expect(suggestBuild("main.tex").engine).toBe("latexmk");
    const loads = (line: string) => suggestBuild("main.tex", line).engine;
    expect(loads("\\usepackage[no-math]{amsmath, fontspec}")).toBe("xelatex");
    expect(loads("% \\usepackage{fontspec}")).toBe("latexmk");
  });
});
