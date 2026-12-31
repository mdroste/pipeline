import type { EditorFile } from "./studioClient";
export interface Placement {
  source: EditorFile;
  content: string;
  before: string;
  after: string;
  line: number;
}

function reference(source: string, asset: string) {
  const folder = source.split("/").slice(0, -1);
  const parts = asset.split("/");
  if (
    parts.some(
      (p) => !/^[\p{L}\p{N} _.-]+$/u.test(p) || p === "." || p === "..",
    )
  )
    throw new Error(
      "Choose a file whose name has only letters, numbers, spaces and . _ - characters.",
    );
  while (folder.length && folder[0] === parts[0]) {
    folder.shift();
    parts.shift();
  }
  return [...folder.map(() => ".."), ...parts].join("/");
}

function snippet(source: string, asset: string, nl: string) {
  const relative = reference(source, asset);
  const key = encodeURIComponent(asset);
  if (/\.tex$/i.test(source)) {
    const cmd = /\.tex$/i.test(asset) ? "input" : "includegraphics";
    if (!/\.(pdf|png|jpe?g|tex)$/i.test(asset))
      throw new Error("Choose a PDF, PNG, JPEG or TeX table for this source.");
    return "% Pipeline exhibit " + key + nl + "\\" + cmd + "{" + relative + "}";
  }
  if (
    !/\.(md|qmd|rmd)$/i.test(source) ||
    !/\.(pdf|png|jpe?g|svg)$/i.test(asset)
  )
    throw new Error("Choose an image for a Markdown or Quarto source.");
  return (
    "<!-- Pipeline exhibit " + key + " -->" + nl + "![](<" + relative + ">)"
  );
}

/** Update only the exact, tagged reference emitted by the insertion command. */
export function placeExhibit(
  source: EditorFile,
  asset: string,
  replacement?: string,
): Placement {
  const text = source.content;
  const nl = text.includes("\r\n") ? "\r\n" : "\n";
  const prior = snippet(source.path, asset, nl);
  let after = snippet(source.path, replacement ?? asset, nl);
  let at = text.length;
  let before = "";
  const exactLines = (s: string) =>
    [...text.matchAll(/^.*$/gm)].filter(
      (m) =>
        text.startsWith(s, m.index) &&
        /^(?:\r?\n|$)/.test(text.slice(m.index! + s.length)),
    );
  if (replacement) {
    if (replacement === asset)
      throw new Error("Choose a different version of this file.");
    const matches = exactLines(prior);
    if (matches.length !== 1)
      throw new Error(
        "This source needs exactly one unchanged Pipeline placement to update.",
      );
    at = matches[0].index!;
    before = prior;
  } else {
    if (text.includes(prior))
      throw new Error("This source already contains this placement.");
    if (/\.tex$/i.test(source.path)) {
      const ends = [
        ...text.matchAll(/^[ \t]*\\end\{document\}[ \t]*(?:%[^\r\n]*)?\r?$/gm),
      ];
      if (ends.length !== 1)
        throw new Error("Choose the standalone TeX source of this output.");
      at = ends[0].index!;
      const environment = /\.tex$/i.test(asset) ? "table" : "figure";
      after =
        "\\begin{" +
        environment +
        "}" +
        nl +
        after +
        nl +
        "\\end{" +
        environment +
        "}";
      if (/^[ \t]*\\documentclass(?:\[[^\]]*\])?\{beamer\}/m.test(text)) {
        after = "\\begin{frame}" + nl + after + nl + "\\end{frame}";
      }
    }
    after =
      (at && !text.slice(0, at).endsWith("\n") ? nl : "") + nl + after + nl;
  }
  return {
    source,
    before,
    after,
    line: text.slice(0, at).split("\n").length,
    content: text.slice(0, at) + after + text.slice(at + before.length),
  };
}
