// How one accepted edit reads: its words marked in place when most of the
// passage survives, and the two versions in full when it was rewritten, where
// a word-by-word diff only shreds both. Also what accepting or skipping one
// edit means for the edits it depends on. Pure, so the reader stays a view.
import type { DocumentEdit, EditChange, EditVersion } from "./reviewTypes";

export interface EditPiece {
  type: "same" | "add" | "del";
  text: string;
}

/** Past this many word pairs the table is too large; show both versions. */
const MAX_CELLS = 1_000_000;
/** The share of words that must survive for an in-place diff to read well. */
const MIN_KEPT = 0.6;
/** A short passage reads well in place however much of it changed. */
const SHORT_WORDS = 25;
/** Fewer unchanged words than this between two changes join them. */
const MIN_RUN = 3;

/** Words with their trailing space. A formula is one word, so a change never
 *  splits its LaTeX. */
function words(text: string): string[] {
  return text.match(/(?:\$[^$\n]+\$|\S)+\s*|\s+/g) ?? [];
}

/** Longest common subsequence of two word lists, as runs. */
function runs(before: string[], after: string[]): EditPiece[] {
  const width = after.length + 1;
  const table = new Uint32Array((before.length + 1) * width);
  const same = (i: number, j: number) => before[i].trim() === after[j].trim();
  for (let i = before.length - 1; i >= 0; i--)
    for (let j = after.length - 1; j >= 0; j--)
      table[i * width + j] = same(i, j)
        ? table[(i + 1) * width + j + 1] + 1
        : Math.max(table[(i + 1) * width + j], table[i * width + j + 1]);
  const pieces: EditPiece[] = [];
  const push = (type: EditPiece["type"], text: string) => {
    const last = pieces[pieces.length - 1];
    if (last?.type === type) last.text += text;
    else pieces.push({ type, text });
  };
  let i = 0;
  let j = 0;
  while (i < before.length || j < after.length) {
    if (i < before.length && j < after.length && same(i, j)) {
      push("same", after[j]);
      i++;
      j++;
    } else if (
      j >= after.length ||
      (i < before.length &&
        table[(i + 1) * width + j] >= table[i * width + j + 1])
    )
      push("del", before[i++]);
    else push("add", after[j++]);
  }
  return pieces;
}

const count = (text: string) => text.split(/\s+/).filter(Boolean).length;

/** Join changes that only a word or two separates, so edits read as phrases. */
function joined(pieces: EditPiece[]): EditPiece[] {
  const result: EditPiece[] = [];
  let removed = "";
  let added = "";
  const flush = () => {
    if (removed.trim()) result.push({ type: "del", text: removed });
    if (added.trim()) result.push({ type: "add", text: added });
    else if (added && !removed) result.push({ type: "same", text: added });
    removed = "";
    added = "";
  };
  pieces.forEach((piece, index) => {
    if (piece.type === "del") removed += piece.text;
    else if (piece.type === "add") added += piece.text;
    else if (
      (removed || added) &&
      index < pieces.length - 1 &&
      count(piece.text) < MIN_RUN
    ) {
      removed += piece.text;
      added += piece.text;
    } else {
      flush();
      result.push(piece);
    }
  });
  flush();
  return result;
}

/** The passage with its changes marked, or null when it was rewritten and the
 *  original and the suggestion should be shown in full. */
export function editPieces(
  edit: Pick<EditChange, "original" | "replacement">,
): EditPiece[] | null {
  if (!edit.replacement) return [{ type: "del", text: edit.original }];
  const before = words(edit.original);
  const after = words(edit.replacement);
  if (before.length * after.length > MAX_CELLS) return null;
  const pieces = runs(before, after);
  const kept = pieces
    .filter((piece) => piece.type === "same")
    .map((piece) => count(piece.text))
    .filter((size) => size >= MIN_RUN)
    .reduce((total, size) => total + size, 0);
  const longest = Math.max(count(edit.original), count(edit.replacement));
  return longest < SHORT_WORDS || kept / longest >= MIN_KEPT
    ? joined(pieces)
    : null;
}

/** Where an edit is, as its link reads: "p. 14 · Section 2.2.3". */
export function editPlace(edit: { page?: number; section?: string }): string {
  return [edit.page ? `p. ${edit.page}` : "", edit.section ?? ""]
    .filter(Boolean)
    .join(" · ");
}

/** An edit's name in the contents: its title, the words that give a marked
 *  sentence away, or where it is. */
export function editName(edit: DocumentEdit): string {
  return (
    edit.title ||
    (edit.words?.length ? `“${edit.words[0]}”` : "") ||
    editPlace(edit) ||
    edit.location
  );
}

/** "$250,000" opens no formula. Its sign is masked so the rest still pair. */
const formulas = (text: string) =>
  text.replace(/\\\$|\$(?=\d[\d,.]*[KMB]?(?:[\s,;:)\]–—-]|$))/g, (sign) =>
    " ".repeat(sign.length),
  );

const inFormula = (masked: string, at: number) =>
  masked.slice(0, at).split("$").length % 2 === 0;

/** A marked sentence with its giveaway words told apart from the rest. A
 *  formula is marked whole or not at all, so its LaTeX still typesets. */
export function markedPieces(
  original: string,
  words: readonly string[],
): { text: string; marked: boolean }[] {
  const sentence = original.replace(/\s+/g, " ");
  const masked = formulas(sentence);
  const ranges = words
    .map((text) => {
      let start = sentence.indexOf(text);
      let end = start + text.length;
      if (start < 0 || !text) return null;
      if (inFormula(masked, start)) start = masked.lastIndexOf("$", start - 1);
      if (inFormula(masked, end)) end = masked.indexOf("$", end) + 1 || end;
      return [start, end] as const;
    })
    .filter((range) => range !== null)
    .sort(([a], [b]) => a - b);
  const pieces: { text: string; marked: boolean }[] = [];
  let from = 0;
  for (const [start, end] of ranges) {
    if (start < from) continue;
    if (start > from)
      pieces.push({ text: sentence.slice(from, start), marked: false });
    pieces.push({ text: sentence.slice(start, end), marked: true });
    from = end;
  }
  if (from < sentence.length)
    pieces.push({ text: sentence.slice(from), marked: false });
  return pieces;
}

/** What a version does, as its row is labeled. */
export function versionName(kind: string): string {
  return kind ? kind[0].toUpperCase() + kind.slice(1) : "";
}

/** Which neighbor a version also replaces, or nothing for the usual one. */
export function versionReach(
  edit: Pick<DocumentEdit, "original">,
  version: EditVersion,
): string {
  const both = version.original?.trim();
  if (!both) return "";
  return both.startsWith(edit.original.trim())
    ? "Also replaces the sentence after it"
    : "Also replaces the sentence before it";
}

export type EditVerdict = "accept" | "reject" | "";

/**
 * Every edit whose verdict changes when one does. An accepted edit brings the
 * edits it requires, and an edit can't stay accepted once one it requires is
 * skipped or reopened.
 */
export function editDecision(
  edits: readonly DocumentEdit[],
  verdictOf: (id: string) => EditVerdict,
  id: string,
  verdict: EditVerdict,
): Map<string, EditVerdict> {
  const changes = new Map<string, EditVerdict>([[id, verdict]]);
  const byId = new Map(edits.map((edit) => [edit.id, edit]));
  const queue = [id];
  for (let at = 0; at < queue.length; at++) {
    if (verdict === "accept") {
      for (const required of byId.get(queue[at])?.requires ?? []) {
        if (changes.has(required) || !byId.has(required)) continue;
        changes.set(required, "accept");
        queue.push(required);
      }
    } else {
      for (const edit of edits) {
        if (changes.has(edit.id) || !edit.requires?.includes(queue[at]))
          continue;
        if (verdictOf(edit.id) !== "accept") continue;
        changes.set(edit.id, verdict);
        queue.push(edit.id);
      }
    }
  }
  return changes;
}
