import { EditorState } from "@codemirror/state";
import { languages } from "@codemirror/language-data";
import { expect, it } from "vitest";
import type { FileTable } from "../../lib/fileWorkspaceClient";
import { suggestOutputs } from "../research-panel/ScriptSuggestions";
import { diagnostics } from "../project-surface/scriptContext";
import { blockAt, formatEdits, scriptLint, symbols } from "./scriptTools";
import { explore, scatterPairs } from "./viewers/ExploreTable";

it("maps the selection, current cell and whole editor to original line numbers", () => {
  const doc = "old=1\n# %% start\nx=5\nprint(x)\n# %%\nnext=3";
  const state = EditorState.create({
    doc,
    selection: { anchor: doc.indexOf("print"), head: doc.indexOf("print") + 5 },
  });
  expect(blockAt(state, "a.py", "line")).toEqual({
    path: "a.py",
    line: 4,
    code: "print",
  });
  expect(blockAt(state, "a.py", "cell")).toMatchObject({
    line: 3,
    code: "x=5\nprint(x)",
  });
  expect(blockAt(state, "a.py", "all")).toMatchObject({ line: 1, code: doc });
  const stata = EditorState.create({ doc: "* %%\nsummarize x\n// %%\ny" });
  expect(blockAt(stata, "a.do", "cell")).toMatchObject({
    line: 2,
    code: "summarize x",
  });
  expect(blockAt(stata, "a.do", "line").code).toBe("* %%");
});
it("links only exact Python locations and unambiguous Stata commands", () => {
  expect(
    diagnostics(
      "x/a.py",
      "/root",
      'File "/other/x/a.py", line 2\nFile "/root/x/a.py", line 3\nValueError: input\nx/a.py:4: UserWarning: short',
    ),
  ).toMatchObject([
    { line: 3, severity: "error" },
    { line: 4, severity: "warning" },
  ]);
  const source = { path: "a.do", line: 10, code: "clear\nsum x" };
  expect(
    diagnostics("a.do", "", ". sum x\nvariable x not found\nr(111);", source)[0]
      .line,
  ).toBe(11);
  expect(
    diagnostics("a.do", "", ". sum x\nr(111);", {
      ...source,
      code: "sum x\nsum x",
    }),
  ).toEqual([]);
});
it("formats assignments without touching strings, indexes definitions and flags syntax", async () => {
  const extension = await languages.find((l) => l.name === "Python")!.load();
  const python = EditorState.create({
    doc: "x='a,b'\ny=[1,2]",
    extensions: [extension],
  });
  expect(
    python.update({ changes: formatEdits(python, false) }).state.doc.toString(),
  ).toBe("x = 'a,b'\ny = [1, 2]\n");
  expect(
    scriptLint(
      EditorState.create({ doc: "def f(:", extensions: [extension] }),
      false,
      [],
    ).length,
  ).toBeGreaterThan(0);
  expect(
    scriptLint(EditorState.create({ doc: "gen y == x" }), true, []),
  ).toMatchObject([{ severity: "warning" }]);
  expect(symbols("class Model:\n  def fit(self):", false)).toEqual([
    { line: 1, name: "Model" },
    { line: 2, name: "fit" },
  ]);
  expect(symbols("program define estimate\nlocal y 3", true)).toMatchObject([
    { name: "estimate" },
    { name: "y" },
  ]);
});
it("only suggests relative literal output names and removes duplicates", () => {
  expect(
    suggestOutputs(
      "analysis.py",
      'plt.savefig("results/chart.png", dpi=300)\nfig.savefig("results/chart.png")\nfig.savefig(f"{root}/img.png")\nfig.savefig("/tmp/img.png")\nx.to_csv("../table.csv")\n# x.to_csv("ignored.csv")',
    ),
  ).toEqual(["results/chart.png"]);
  expect(
    suggestOutputs(
      "a.do",
      'graph export "output/chart 1.pdf", replace\nsave results.dta, replace\ngraph export "$out/plot.png"',
    ),
  ).toEqual(["output/chart 1.pdf", "results.dta"]);
});
it("keeps row identity and excludes missing codes and clipped cells from numeric summaries", () => {
  const table = {
    columns: ["x"],
    rows: [["10"], [null], ["2"], ["123"]],
    start: 20,
    missingCodes: [{ row: 1, column: 0, code: ".a" }],
    valueLabels: { 0: { "2": "Low" } },
    pageSize: 4,
    totalRows: 24,
    sheet: null,
    sheets: [],
    preview: {
      clipped: [[23, 0]],
      nextOffset: null,
      endReached: true,
      columnCount: 1,
      approximate: false,
      stamp: "version",
    },
  } satisfies FileTable;
  const query = {
    column: 0,
    filter: "contains" as const,
    text: "",
    sort: "ascending" as const,
  };
  const result = explore(table, query);
  expect(result).toMatchObject({
    indices: [2, 0, 3, 1],
    n: 2,
    missing: 1,
    mean: 6,
    min: 2,
    max: 10,
    excluded: 1,
  });
  const paired = {
    ...table,
    columns: ["x", "y"],
    rows: [
      ["10", "1"],
      [null, "2"],
      ["2", "3"],
      ["123", "4"],
    ],
  };
  expect(scatterPairs(paired, result.indices, 0, 1)).toEqual([
    { a: 2, b: 3 },
    { a: 10, b: 1 },
  ]);
  expect(result.sd).toBeCloseTo(Math.sqrt(32));
  expect(result.bars.reduce((sum, bar) => sum + bar.count, 0)).toBe(2);
  expect(explore(table, { ...query, text: "low" }).indices).toEqual([2]);
  expect(explore(table, { ...query, filter: "missing" }).indices).toEqual([1]);
  expect(
    explore(table, { ...query, filter: "above", text: "3" }).indices,
  ).toEqual([0]);
});
