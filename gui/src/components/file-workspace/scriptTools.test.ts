import { EditorState, type Extension } from "@codemirror/state";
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

const at = (doc: string, text: string, extensions: Extension[] = []) =>
  EditorState.create({
    doc,
    selection: { anchor: doc.indexOf(text) },
    extensions,
  });
it("runs a whole Stata command from any of its lines", () => {
  const doc =
    "clear\nreg y x /// controls\n  , vce(cluster firm)\nsum x // see /// below\nuse /*\n*/ a.dta\ndi 1";
  const command = {
    path: "a.do",
    line: 2,
    code: "reg y x /// controls\n  , vce(cluster firm)",
  };
  expect(blockAt(at(doc, "reg"), "a.do", "line")).toEqual(command);
  expect(blockAt(at(doc, "vce"), "a.do", "line")).toEqual(command);
  expect(blockAt(at(doc, "sum"), "a.do", "line")).toMatchObject({
    line: 4,
    code: "sum x // see /// below",
  });
  expect(blockAt(at(doc, "a.dta"), "a.do", "line")).toMatchObject({
    line: 5,
    code: "use /*\n*/ a.dta",
  });
  expect(blockAt(at(doc, "di 1"), "a.do", "line").code).toBe("di 1");
  const path = 'save "C:/x///y.dta"\ndi 1';
  expect(blockAt(at(path, "save"), "a.do", "line").code).toBe(
    'save "C:/x///y.dta"',
  );
});
it("ends a Stata command at its semicolon and keeps the delimiter", () => {
  const doc =
    "#delimit ;\nreg y x\n  , robust;\n\n* %%\nsum x;\nlist;\n#delimit cr\ndi 1";
  expect(blockAt(at(doc, "robust"), "a.do", "line")).toEqual({
    path: "a.do",
    line: 1,
    code: "#delimit ;\nreg y x\n  , robust;",
  });
  const from = doc.indexOf("sum x");
  const selected = EditorState.create({
    doc,
    selection: { anchor: from, head: from + 5 },
  });
  expect(blockAt(selected, "a.do", "line").code).toBe("#delimit ;\nsum x\n;");
  expect(blockAt(at(doc, "list"), "a.do", "cell")).toEqual({
    path: "a.do",
    line: 5,
    code: "#delimit ;\nsum x;\nlist;\n#delimit cr\ndi 1",
  });
  expect(blockAt(at(doc, "di 1"), "a.do", "line")).toMatchObject({
    line: 9,
    code: "di 1",
  });
  expect(blockAt(at(doc, "di 1"), "a.do", "all")).toMatchObject({
    line: 1,
    code: doc,
  });
});
it("runs a whole Python statement and keeps a selection's indentation", async () => {
  const python = await languages.find((l) => l.name === "Python")!.load();
  const doc =
    "@cached\ndef f(x):\n    # note\n    y = g(\n        x,\n    )\n    return y\n\nif a:\n    b = 1\nelse:\n    b = 2\n";
  const run = (text: string) =>
    blockAt(at(doc, text, [python]), "a.py", "line");
  expect(run("x,\n")).toEqual({
    path: "a.py",
    line: 4,
    code: "    y = g(\n        x,\n    )",
  });
  expect(run("# note")).toMatchObject({ line: 3, code: "    # note" });
  expect(run("return")).toMatchObject({ line: 7, code: "    return y" });
  expect(run("def f")).toMatchObject({ line: 1 });
  expect(run("def f").code).toMatch(/^@cached\n[^]*return y$/);
  expect(run("else").code).toBe("if a:\n    b = 1\nelse:\n    b = 2");
  expect(run("\n\nif").code).toBe("    return y");
  const from = doc.indexOf("y = g(");
  const selected = EditorState.create({
    doc,
    selection: { anchor: from, head: doc.indexOf("return y") + 8 },
  });
  expect(blockAt(selected, "a.py", "line")).toMatchObject({
    line: 4,
    code: "    y = g(\n        x,\n    )\n    return y",
  });
});
