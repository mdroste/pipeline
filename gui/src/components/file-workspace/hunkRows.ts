// The rows of a file's Changes view. Each change carries the lines around it
// and where its added text starts, so a page of changes reads as one list.
import type { FileHunk } from "../../lib/fileDiff";
import type { DiffRow } from "../../lib/unifiedDiff";

/** Unchanged lines shown on each side of a change. */
const CONTEXT = 3;
/** The most of an unchanged line that is shown; a data file can be one line. */
const CONTEXT_CHARACTERS = 2_000;

/** A text's lines. Its last line break ends a line rather than starting one. */
export function textLines(text: string): string[] {
  if (!text) return [];
  const lines = text.split("\n");
  if (!lines[lines.length - 1]) lines.pop();
  return lines;
}

const context = (
  lines: string[],
  oldLine: number,
  newLine: number,
): DiffRow[] =>
  lines.map((text, index) => ({
    kind: "context",
    text:
      text.length > CONTEXT_CHARACTERS
        ? `${text.slice(0, CONTEXT_CHARACTERS)}…`
        : text,
    oldLine: oldLine + index,
    newLine: newLine + index,
  }));

const SKIPPED: DiffRow = {
  kind: "hunk",
  text: "",
  oldLine: null,
  newLine: null,
};

export interface HunkPlace {
  hunk: FileHunk;
  above: DiffRow[];
  below: DiffRow[];
  /** The line its added text starts on. */
  newLine: number;
}

/** The changes from `start` up to `end`, each with the rows around it. */
export function placeHunks(
  before: string,
  hunks: FileHunk[],
  start: number,
  end: number,
): HunkPlace[] {
  const places: HunkPlace[] = [];
  /** How far added and removed lines have moved the new numbers. */
  let shift = 0;
  for (let index = 0; index < Math.min(end, hunks.length); index++) {
    const hunk = hunks[index];
    const newLine = hunk.line + shift;
    const removed = textLines(hunk.before).length;
    const added = textLines(hunk.after).length;
    shift += added - removed;
    if (index < start) continue;
    const gap = textLines(
      before.slice(index ? hunks[index - 1].to : 0, hunk.from),
    );
    // Two changes this close share the lines between them.
    const joined = index > start && gap.length <= 2 * CONTEXT;
    const near = joined ? gap : gap.slice(-CONTEXT);
    const above = context(near, hunk.line - near.length, newLine - near.length);
    if (near.length < gap.length) above.unshift(SKIPPED);
    const next = textLines(
      before.slice(hunk.to, hunks[index + 1]?.from ?? before.length),
    );
    const last = index === end - 1 || index === hunks.length - 1;
    places.push({
      hunk,
      newLine,
      above,
      below:
        last || next.length > 2 * CONTEXT
          ? context(
              next.slice(0, CONTEXT),
              hunk.line + removed,
              newLine + added,
            )
          : [],
    });
  }
  return places;
}
