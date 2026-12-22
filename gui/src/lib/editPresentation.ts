// How one accepted edit reads: its words marked in place when most of the
// passage survives, and the two versions in full when it was rewritten, where
// a word-by-word diff only shreds both. Also what accepting or skipping one
// edit means for the edits it depends on. Pure, so the reader stays a view.
import type { DocumentEdit, EditChange } from "./reviewTypes";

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

/** An edit's name in the contents: its title, or where it is. */
export function editName(edit: DocumentEdit): string {
  return edit.title || editPlace(edit) || edit.location;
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
