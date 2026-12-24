// The LaTeX an author starts from when they write a paragraph themselves, with
// the choices they made about its sentences put in, and which of those choices
// their text doesn't have. LaTeX writes some characters another way than the
// paper prints them, so passages are compared by what they print. A passage
// that still can't be found, such as one with a citation command, is left as it
// is, and the box says so.
import { chosenVersion, type Decisions, type ReadingCard } from "./reading";
import type { DocumentEdit } from "./reviewTypes";

type Paragraph = Pick<ReadingCard, "paragraph" | "sentences" | "whole">;

/** What prints as one character, in LaTeX or in the paper's own text. */
const PRINTED = /(?:\s|~|\\[ ,])+|``|''|-{2,3}|\\[%&#_$]|[^]/g;

function print(written: string): string {
  if (/^(?:\s|~|\\[ ,])/.test(written)) return " ";
  if (/^(?:``|''|[“”„«»])$/.test(written)) return '"';
  if (/^[‘’‚`]$/.test(written)) return "'";
  if (/^(?:-+|[–—‐‑−])$/.test(written)) return "-";
  const character = written.slice(-1);
  const lower = character.toLowerCase();
  return lower.length === 1 ? lower : character;
}

interface Printed {
  /** One character for each stretch of the text that prints one. */
  text: string;
  /** Where each stretch starts, and where the last one ends. */
  at: number[];
}

function printed(text: string): Printed {
  const parts = [...text.matchAll(PRINTED)];
  return {
    text: parts.map(([part]) => print(part)).join(""),
    at: [...parts.map((part) => part.index), text.length],
  };
}

const words = (text: string) => printed(text.trim()).text;

/** Whether `text` has `wording`, whichever of the two is LaTeX. */
export function hasWording(text: string, wording: string): boolean {
  // The two marks that `toLatex` writes as a formula or a command.
  const [own, wanted] = [text, wording].map((part) =>
    words(part.replace(/\$-\$/g, "−").replace(/\\ldots\{\}/g, "…")),
  );
  return own.includes(wanted);
}

const flat = (text: string) => text.replace(/\s+/g, " ").trim();

const copies = (text: string, passage: string) =>
  passage ? text.split(passage).length - 1 : 0;

/** The accepted choices about a paragraph's sentences, in its order. */
const choices = ({ sentences }: Paragraph, decisions: Decisions) =>
  sentences.flatMap((edit) => {
    const decision = decisions[edit.id];
    if (decision?.status !== "accept") return [];
    const version = decision.text ? undefined : chosenVersion(edit, decision);
    return [
      {
        edit,
        passage: version?.original || edit.original,
        /** "" when it deletes the sentence. */
        wording: decision.text ?? version?.text ?? "",
      },
    ];
  });

/** A formula. "$5" opens none. */
const FORMULA = /(\$(?!\d[\d,.]*[KMB]?(?:[\s,;:)\]–—-]|$))[^$]+\$)/;
const IN_LATEX: Record<string, string> = {
  "“": "``",
  "”": "''",
  "‘": "`",
  "’": "'",
  "—": "---",
  "–": "--",
  "−": "$-$",
  "…": "\\ldots{}",
};

/** The paper's plain text as LaTeX, or null when only the author can say how
 *  `source` would write it. */
function toLatex(text: string, source: string): string | null {
  let out = "";
  for (const [index, part] of text.split(FORMULA).entries()) {
    const formula = index % 2 === 1;
    if (formula ? !source.includes(part) : /[\\^~{}]/.test(part)) return null;
    out += formula
      ? part
      : part
          .replace(/[%&#_$]/g, "\\$&")
          .replace(/(^|[\s([])"/g, "$1``")
          .replace(/"/g, "''")
          .replace(/[“”‘’—–−…]/g, (mark) => IN_LATEX[mark]);
  }
  return out;
}

/** `text` with `wording` in place of what is from `start` to `end`. A sentence
 *  that goes takes the space on one side with it. Null when it can't go alone,
 *  because a footnote or a bracket hangs from it. */
function put(
  text: string,
  start: number,
  end: number,
  wording: string,
): string | null {
  if (wording) return text.slice(0, start) + wording + text.slice(end);
  const before = text.slice(0, start).trimEnd();
  const after = text.slice(end).trimStart();
  if (!before || !after) return before + after;
  const lead = text.slice(before.length, start);
  const trail = text.slice(end, text.length - after.length);
  if (!lead || !trail) return null;
  const lines = (space: string) => space.split("\n").length;
  return before + (lines(trail) > lines(lead) ? trail : lead) + after;
}

/** Where a sentence is in a text, both as they print. "It rose." isn't in
 *  "Profit rose.", and one that starts a sentence comes before one that ends a
 *  longer one. The next from `from` on is the one meant. -1 when it isn't there. */
function place(prints: string, wanted: string, from: number): number {
  const word = /[\p{L}\p{N}]/u;
  const whole = (at: number) =>
    !(word.test(prints[at - 1] ?? "") && word.test(wanted[0])) &&
    !(
      word.test(prints[at + wanted.length] ?? "") &&
      word.test(wanted[wanted.length - 1])
    );
  const opens = (at: number) =>
    /(?:^|[.?!:;)\]}"']\s*)$/.test(prints.slice(0, at));
  const all: number[] = [];
  for (
    let at = wanted ? prints.indexOf(wanted) : -1;
    at >= 0;
    at = prints.indexOf(wanted, at + 1)
  )
    if (whole(at)) all.push(at);
  const next = all.filter((at) => at >= from);
  return next.find(opens) ?? all.find(opens) ?? next[0] ?? all[0] ?? -1;
}

/** A paragraph's LaTeX with the accepted choices about its sentences put in. */
export function withChoices(
  card: Paragraph,
  decisions: Decisions,
  source: string,
): string {
  // Where the review itself read LaTeX, its wording is LaTeX already.
  const isLatex = flat(source) === flat(card.whole?.original ?? "");
  const { text: prints, at } = printed(source);
  const places: { start: number; end: number; wording: string }[] = [];
  let from = 0;
  for (const { passage, wording } of choices(card, decisions)) {
    const wanted = words(passage);
    const found = place(prints, wanted, from);
    const latex = isLatex
      ? wording.replace(/\\?%/g, "\\%")
      : toLatex(wording, source);
    if (!wanted || found < 0 || latex === null) continue;
    from = found + wanted.length;
    places.push({ start: at[found], end: at[from], wording: latex });
  }
  // From the end, so that the places before stay where they are.
  let text = source;
  let last = source.length;
  for (const { start, end, wording } of places.sort(
    (a, b) => b.start - a.start,
  )) {
    if (end > last) continue;
    text = put(text, start, end, wording) ?? text;
    last = start;
  }
  return text;
}

export interface AbsentChoice {
  edit: DocumentEdit;
  cut: boolean;
  /** The sentence to cut, or the wording to put in. */
  words: string;
  /** False when the LaTeX writes the passage in a way Pipeline can't find. */
  found: boolean;
}

/** The accepted choices that the author's text doesn't have: their passage
 *  still stands in it, or was never found in the LaTeX it started from. */
export function absentChoices(
  card: Paragraph,
  decisions: Decisions,
  text: string,
  source = card.paragraph.text,
): AbsentChoice[] {
  const made = choices(card, decisions);
  if (!made.length) return [];
  const [now, was] = [words(text), words(source)];
  return made.flatMap(({ edit, passage, wording }) => {
    if (wording && hasWording(text, wording)) return [];
    const before = copies(was, words(passage));
    if (before && copies(now, words(passage)) < before) return [];
    return [
      { edit, cut: !wording, words: wording || passage, found: before > 0 },
    ];
  });
}
