import { expect, it, vi } from "vitest";
import {
  buildReferenceIndex,
  suggestedRoot,
  referencesAt,
  referencePreview,
} from "./manuscriptReferences";

function project(files: Record<string, string>) {
  return vi.fn(async (path: string) => {
    if (!(path in files)) throw new Error("missing");
    return { text: files[path] };
  });
}

it("follows a cyclic include graph once, preserving key positions and context", async () => {
  const main = String.raw`\input{parts/a}
\include{parts/a}
\bibliography{refs}`;
  const section = String.raw`\input{main}
See \eqref{eq:euler}, \citep[see][p. 3]{old, key}.
\begin{equation}
c = 42
\label{eq:euler}
\end{equation}`.replaceAll("\n", "\r\n");
  const read = project({
    "p/main.tex": main,
    "p/parts/a.tex": section,
    "p/refs.bib":
      "@book{key,\n title={Monetary policy}\n}\n@article{old, title={Other}}",
    "p/other.tex": "\\label{eq:euler}",
  });
  const index = await buildReferenceIndex("p/main.tex", "p/parts/a.tex", read);
  expect(index.warnings).toEqual([]);
  expect(read).toHaveBeenCalledTimes(3);
  const result = referencesAt(
    index,
    "p/parts/a.tex",
    section.indexOf("eqref"),
  )!;
  expect(result.uses).toHaveLength(1);
  expect(result.definitions).toHaveLength(1);
  const def = result.definitions[0];
  expect(def.line).toBe(5);
  expect(section.slice(def.start, def.end)).toBe("eq:euler");
  expect(referencePreview(index, def)).toBe(
    section.slice(section.indexOf("\\begin")),
  );
  const citation = referencesAt(
    index,
    "p/parts/a.tex",
    section.indexOf("key"),
  )!;
  expect(citation.definitions[0].path).toBe("p/refs.bib");
  expect(referencePreview(index, citation.definitions[0])).toBe(
    "@book{key,\n title={Monetary policy}\n}",
  );
  const include = referencesAt(index, "p/main.tex", main.indexOf("parts"))!;
  expect(include.definitions[0].path).toBe("p/parts/a.tex");
  expect(include.uses).toHaveLength(2);
});

it("preserves duplicate definitions, skips examples and reports unresolved or partial sources", async () => {
  const main = String.raw`% \label{r}
\begin{verbatim}
\input{example}
\label{r}
\end{verbatim}
\verb|\label{r}|
\label{r} \ref{r} \input{a} \input{missing}
\input{../outside} \input{.git/private} \input{\folder} \myref{r}`;
  const read = project({ "main.tex": main, "a.tex": "\\label{r}" });
  const index = await buildReferenceIndex(
    "main.tex",
    "main.tex",
    async (path) => ({ ...(await read(path)), partial: path === "a.tex" }),
  );
  expect(read.mock.calls.flat()).toEqual(["main.tex", "a.tex", "missing.tex"]);
  expect(referencesAt(index, "main.tex", main.indexOf("label"))).toBeNull();
  const hit = referencesAt(index, "main.tex", main.indexOf("ref{r}"))!;
  expect(hit.definitions.map((d) => d.path)).toEqual(["main.tex", "a.tex"]);
  expect(hit.uses).toHaveLength(1);
  expect(index.warnings.join("\n")).toContain("Partial source · a.tex");
  expect(index.warnings.join("\n")).toContain("Could not read missing.tex");
  expect(index.warnings.join("\n")).toContain("\\myref");
  expect(index.warnings.join("\n")).toContain("\\folder");
});

it("finds Quarto cross-references and bibliography keys outside examples", async () => {
  const main = [
    "---",
    "bibliography: refs.bib",
    "---",
    "{{< include child.qmd >}}",
    "See @fig-data, @sec-results and [@key].",
    "~~~{r}",
    "#| label: fig-data",
    'print("@key")',
    "~~~",
    "`@key` <!-- @key -->",
  ].join("\n");
  const read = project({
    "main.qmd": main,
    "child.qmd": "## Results {#sec-results}",
    "refs.bib": "@article{key, title={Title}}",
  });
  const index = await buildReferenceIndex("main.qmd", "main.qmd", read);
  for (const name of ["fig-data", "sec-results", "key"]) {
    const hit = referencesAt(index, "main.qmd", main.indexOf("@" + name))!;
    expect(hit.definitions).toHaveLength(1);
    expect(hit.uses).toHaveLength(1);
  }
});

it("bounds fan-out and stops reading an abandoned request", async () => {
  const read = vi.fn(async () => ({
    text: Array.from({ length: 80 }, (_, i) => `\\input{part${i}}`).join("\n"),
  }));
  const index = await buildReferenceIndex("main.tex", "main.tex", read);
  expect(read).toHaveBeenCalledTimes(40);
  expect(index.warnings).toContain("Only the first 40 files were checked.");
  await buildReferenceIndex("main.tex", "main.tex", read, () => true);
  expect(read).toHaveBeenCalledTimes(40);
});

it("suggests the closest main document without leaking between manuscripts", () => {
  const paths = [
    "talk/main.tex",
    "book/main.tex",
    "book/chapter/main.tex",
    "book/main.qmd",
  ];
  expect(suggestedRoot("book/chapter/appendix.tex", paths)).toBe(
    "book/chapter/main.tex",
  );
  expect(suggestedRoot("book/notes.qmd", paths)).toBe("book/main.qmd");
  expect(suggestedRoot("other/intro.tex", ["talk/main.tex"])).toBe(
    "other/intro.tex",
  );
  expect(
    suggestedRoot("book/second.tex", paths, "\\documentclass{article}"),
  ).toBe("book/second.tex");
});

it("previews a whole figure after a nested environment without treating graphics as an include", async () => {
  const text = String.raw`\begin{figure}
\begin{center}
\includegraphics{chart.pdf}
\end{center}
\caption{Dynamics}
\label{fig:chart}
\end{figure}`;
  const index = await buildReferenceIndex(
    "paper.tex",
    "paper.tex",
    project({ "paper.tex": text }),
  );
  const figure = referencesAt(index, "paper.tex", text.indexOf("chart}"))!;
  expect(index.warnings).toEqual([]);
  expect(referencePreview(index, figure.definitions[0])).toBe(text);
});

it("leaves out what \\iffalse hides, and keeps its \\else branch", async () => {
  const text = String.raw`\iffalse \label{gone} \ifdraft a \else b \fi $a \iff b$ \else
\label{kept} \fi
\label[appendix]{app:kept} \ref{app:kept}`;
  const index = await buildReferenceIndex(
    "main.tex",
    "main.tex",
    project({ "main.tex": text }),
  );
  expect(
    index.occurrences
      .filter((entry) => entry.kind === "label")
      .map((entry) => [entry.key, entry.line]),
  ).toEqual([
    ["kept", 2],
    ["app:kept", 3],
    ["app:kept", 3],
  ]);
});
