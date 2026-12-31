// The line endings of the file in the source editor. CodeMirror holds lines
// without their endings and joins them all with one, which would rewrite every
// line of a file that mixes them. Text and positions that leave the editor go
// through here, so each line keeps its own ending until it is edited.
import { invertedEffects } from "@codemirror/commands";
import {
  StateEffect,
  StateField,
  type EditorState,
  type Extension,
  type Transaction,
} from "@codemirror/state";

/** One ending for the whole file, or the ending of each line in a mixed one. */
type LineEndings = string | readonly string[];

function endingsOf(text: string, fallback = "\n"): LineEndings {
  const found: string[] = text.match(/\r\n|\r|\n/g) ?? [];
  return found.every((ending) => ending === found[0])
    ? (found[0] ?? fallback)
    : found;
}

/** Endings to put in place. With `instead`, only while those are still there:
 *  one that was changed outside since then, as by a conversion, stays. */
const replaceEndings = StateEffect.define<{
  endings: LineEndings;
  instead?: LineEndings;
}>();

/** `endings` after an edit. The same object when no line was joined or split. */
function carried(
  endings: LineEndings,
  { changes, startState }: Transaction,
): LineEndings {
  if (typeof endings === "string") return endings;
  const { doc, lineBreak } = startState;
  const next: string[] = [];
  let kept = 0;
  let same = true;
  changes.iterChanges((from, to, _newFrom, _newTo, inserted) => {
    const first = doc.lineAt(from).number - 1;
    const last = doc.lineAt(to).number - 1;
    const added = inserted.lines - 1;
    if (first === last && !added) return;
    same = false;
    for (; kept < first; kept++) next.push(endings[kept]);
    // A new line ends the way the line it was typed in does.
    const near = endings[first] ?? endings[first - 1] ?? lineBreak;
    for (let i = 0; i < added; i++)
      next.push(first + i < last ? endings[first + i] : near);
    kept = last;
  });
  return same ? endings : [...next, ...endings.slice(kept)];
}

const lineEndings = StateField.define<LineEndings>({
  create: () => "\n",
  update(endings, edit) {
    let next = edit.docChanged ? carried(endings, edit) : endings;
    // Edits undone in one step have an effect each, the latest edit's first.
    let reached = endings;
    for (const effect of edit.effects) {
      if (!effect.is(replaceEndings)) continue;
      const { endings: wanted, instead } = effect.value;
      if (instead !== undefined && instead !== reached) break;
      reached = wanted;
      if (typeof wanted === "string" || wanted.length === edit.newDoc.lines - 1)
        next = wanted;
    }
    return next;
  },
});

/** Keeps the endings of `text`, the source the editor starts with. */
export const keepLineEndings = (text: string): Extension => [
  lineEndings.init(() => endingsOf(text)),
  // Undo brings back the endings of the lines it restores.
  invertedEffects.of((edit) => {
    if (!edit.docChanged) return [];
    const before = edit.startState.field(lineEndings);
    return edit.effects.some((effect) => effect.is(replaceEndings)) ||
      carried(before, edit) !== before
      ? [
          replaceEndings.of({
            endings: before,
            instead: edit.state.field(lineEndings),
          }),
        ]
      : [];
  }),
];

/** Takes the endings of `text`, which the owner put in place of the source. */
export const takeLineEndings = (text: string, state: EditorState) =>
  replaceEndings.of({ endings: endingsOf(text, state.lineBreak) });

/** The position in the file of a position in the editor. */
export function sourceOffset(state: EditorState, position: number) {
  const endings = state.field(lineEndings);
  const above = state.doc.lineAt(position).number - 1;
  if (typeof endings === "string")
    return position + above * (endings.length - 1);
  let offset = position;
  for (let line = 0; line < above; line++) offset += endings[line].length - 1;
  return offset;
}

/** The file's text between two positions in the editor, with its own endings. */
export function sourceText(
  state: EditorState,
  from = 0,
  to = state.doc.length,
) {
  const endings = state.field(lineEndings);
  if (typeof endings === "string")
    return state.doc.sliceString(from, to, endings);
  return state.doc
    .toJSON()
    .map((line, index) => line + (endings[index] ?? ""))
    .join("")
    .slice(sourceOffset(state, from), sourceOffset(state, to));
}

/** The position in the editor of a position in the file. */
export const editorPosition = (state: EditorState, offset: number) =>
  sourceText(state).slice(0, offset).replace(/\r\n?/g, "\n").length;
