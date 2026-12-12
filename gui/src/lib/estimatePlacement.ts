import type { EditorFile } from "./studioClient";
import type { ResearchResultV1 } from "./workbench/executionTypes";

export const estimateToken = "{{estimate}}";
export const sameEstimate = (a: ResearchResultV1, b: ResearchResultV1) =>
  a.estimand === b.estimand &&
  a.sampleId === b.sampleId &&
  a.specificationId === b.specificationId &&
  a.units === b.units &&
  a.transformation === b.transformation;
const tag = "Pipeline estimate ";
interface Anchor {
  ref: string[];
  offset: number;
  digits: number;
  hash: string;
}

async function hash(text: string) {
  const bytes = await crypto.subtle.digest(
    "SHA-256",
    new TextEncoder().encode(text),
  );
  return Array.from(new Uint8Array(bytes), (b) =>
    b.toString(16).padStart(2, "0"),
  ).join("");
}

export async function placeEstimate(
  source: EditorFile,
  next: ResearchResultV1,
  digits: number,
  previous?: ResearchResultV1,
) {
  const tex = /\.tex$/i.test(source.path);
  if (!tex && !/\.(md|qmd|rmd)$/i.test(source.path))
    throw new Error("Choose a TeX or Markdown source.");
  if (
    !Number.isInteger(digits) ||
    digits < 0 ||
    digits > 12 ||
    !Number.isFinite(next.estimate)
  )
    throw new Error("Choose 0 to 12 decimal places.");
  if (previous && !sameEstimate(previous, next))
    throw new Error(
      "The estimand, sample, specification, transformation and units must match.",
    );
  const lines = source.content.split("\n");
  const matches: number[] = [];
  let oldAnchor: Anchor | undefined;
  let oldTag = "";
  for (const [i, line] of lines.entries()) {
    if (!previous) {
      if (line.includes(estimateToken)) matches.push(i);
    } else {
      const encoded = (
        tex
          ? /^% Pipeline estimate (\S+)\r?$/
          : /<!--Pipeline estimate ([^> ]+)-->/
      ).exec(line);
      if (!encoded) continue;
      let anchor: Anchor;
      try {
        anchor = JSON.parse(decodeURIComponent(encoded[1]));
      } catch {
        continue;
      }
      if (
        anchor?.ref?.[0] !== previous.sourceExecutionId ||
        anchor.ref[1] !== previous.resultId
      )
        continue;
      if (
        !Number.isInteger(anchor.digits) ||
        anchor.digits < 0 ||
        anchor.digits > 12 ||
        typeof anchor.hash !== "string"
      )
        throw new Error(
          "The saved placement metadata changed. Review the source manually.",
        );
      matches.push(tex ? i + 1 : i);
      oldAnchor = anchor;
      oldTag = encoded[0];
    }
  }
  if (matches.length !== 1 || lines[matches[0]] === undefined)
    throw new Error(
      previous
        ? "Choose a source with exactly one placement of the earlier estimate."
        : "Put {{estimate}} once in the saved source at the insertion point.",
    );
  const i = matches[0];
  const carriage = lines[i].endsWith("\r") ? "\r" : "";
  const before = lines[i].replace(/\r$/, "").replace(oldTag, "");
  const offset = oldAnchor?.offset ?? before.indexOf(estimateToken);
  const old =
    oldAnchor && previous
      ? previous.estimate.toFixed(oldAnchor.digits)
      : estimateToken;
  if (
    !Number.isSafeInteger(offset) ||
    offset < 0 ||
    before.slice(offset, offset + old.length) !== old ||
    (oldAnchor
      ? (await hash(before)) !== oldAnchor.hash
      : before.indexOf(estimateToken, offset + old.length) !== -1)
  )
    throw new Error(
      "The placement changed or is ambiguous. Review its source manually.",
    );
  const number = next.estimate.toFixed(digits);
  const after =
    before.slice(0, offset) + number + before.slice(offset + old.length);
  const anchor: Anchor = {
    ref: [next.sourceExecutionId, next.resultId],
    offset,
    digits,
    hash: await hash(after),
  };
  const marker =
    tag + encodeURIComponent(JSON.stringify(anchor)).replaceAll("-", "%2D");
  if (tex) {
    lines.splice(
      oldAnchor ? i - 1 : i,
      oldAnchor ? 2 : 1,
      "% " +
        marker +
        (carriage || (source.content.includes("\r\n") ? "\r" : "")),
      after + carriage,
    );
  } else
    lines[i] =
      before.slice(0, offset) +
      "<!--" +
      marker +
      "-->" +
      number +
      before.slice(offset + old.length) +
      carriage;
  return { source, before, after, line: i + 1, content: lines.join("\n") };
}
