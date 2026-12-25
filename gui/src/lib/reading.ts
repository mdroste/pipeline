// A Deslopify review whose reader judged every paragraph: the card each
// paragraph gets, the sections an author works through, what is decided, and
// the text a decision leaves. Pure, so the report's components stay views.
import { markedPieces } from "./editPresentation";
import type {
  DocumentEdit,
  EditReading,
  EditSet,
  EditVersion,
  ReadParagraph,
} from "./reviewTypes";

/** A saved decision on an edit, by the edit's id. */
export type Decisions = Readonly<
  Record<
    string,
    { status: string; version?: string; text?: string } | undefined
  >
>;

/** One paragraph to decide on, with the edits of its sentences. */
export interface ReadingCard {
  /** Its number on screen, which its edits share. */
  number: number;
  paragraph: ReadParagraph;
  /** For the author's own wording. A paragraph that only has something left
   *  over from a chat window doesn't read as AI and has none. */
  whole?: DocumentEdit;
  sentences: DocumentEdit[];
}

export interface ReadingSection {
  name: string;
  /** The notes, exhibits and appendices, which come last. */
  behind: boolean;
  ai: number;
  clear: number;
  cards: ReadingCard[];
}

/** How many sentences of a section have an edit. */
export const sentenceEdits = (section: Pick<ReadingSection, "cards">) =>
  section.cards.reduce((sum, card) => sum + card.sentences.length, 0);

/** What is known of a card's sentences, which is a separate matter from how
 *  its paragraph reads: some have an edit, a second reader found nothing in
 *  them, or none went through them. Null when the review doesn't say. */
export function sentenceState({
  paragraph,
  sentences,
}: Pick<ReadingCard, "paragraph" | "sentences">):
  "edits" | "none" | "unchecked" | null {
  if (sentences.length) return "edits";
  if (paragraph.checked === undefined) return null;
  return paragraph.checked ? "none" : "unchecked";
}

/** Of the paragraphs that read as AI, how many had their sentences checked.
 *  Null when the review doesn't say. */
export function sentencesChecked(
  reading: EditReading,
): { checked: number; ai: number } | null {
  const ai = reading.paragraphs.filter((row) => row.verdict === "ai");
  if (!ai.some((row) => row.checked !== undefined)) return null;
  return { checked: ai.filter((row) => row.checked).length, ai: ai.length };
}

/** A reason as the reader wrote it, with every paragraph it names by the
 *  reader's own number ("P12") set apart as that number. The author never sees
 *  those numbers. A paragraph with such a name in its own text keeps its reason
 *  whole, since the reader may be quoting it. */
export function reasonParts({
  reason = "",
  text,
}: Pick<ReadParagraph, "reason" | "text">): (string | number)[] {
  const named = /\bP(\d+)\b/;
  if (named.test(text)) return reason ? [reason] : [];
  return reason
    .split(named)
    .map((part, index) => (index % 2 ? Number(part) : part))
    .filter((part) => part !== "");
}

export const BEHIND = "Notes and appendices";

/** The number each edit has on screen, as `EditSet::numbers` in
 *  models/edits.rs gives it: with a reading, one for each paragraph. */
export function editNumbers(set: Pick<EditSet, "edits" | "reading">): number[] {
  let number = 0;
  let last: number | null | undefined = null;
  return set.edits.map(({ paragraph }) => {
    if (!set.reading || paragraph !== last) {
      number += 1;
      last = paragraph;
    }
    return number;
  });
}

export function readingCards(set: EditSet): ReadingCard[] {
  const paragraphs = new Map(
    set.reading?.paragraphs.map((row) => [row.number, row]),
  );
  const cards = new Map<number, ReadingCard>();
  const numbers = editNumbers(set);
  set.edits.forEach((edit, index) => {
    const paragraph = paragraphs.get(edit.paragraph ?? 0);
    if (!paragraph) return;
    const number = numbers[index];
    const card = cards.get(number) ?? { number, paragraph, sentences: [] };
    cards.set(number, card);
    if (edit.whole) card.whole = edit;
    else card.sentences.push(edit);
  });
  return [...cards.values()];
}

/** The paper's sections in its own order, then everything behind it as one. A
 *  section with nothing long enough to judge is left out. */
export function readingSections(set: EditSet): ReadingSection[] {
  const cards = new Map(
    readingCards(set).map((card) => [card.paragraph.number, card]),
  );
  const sections = new Map<string, ReadingSection>();
  const last: ReadingSection = {
    name: BEHIND,
    behind: true,
    ai: 0,
    clear: 0,
    cards: [],
  };
  for (const paragraph of set.reading?.paragraphs ?? []) {
    const name = paragraph.chapter;
    if (!paragraph.behind && !sections.has(name))
      sections.set(name, { name, behind: false, ai: 0, clear: 0, cards: [] });
    const section = paragraph.behind ? last : sections.get(name)!;
    if (paragraph.verdict === "ai") section.ai += 1;
    if (paragraph.verdict === "clear") section.clear += 1;
    const card = cards.get(paragraph.number);
    if (card) section.cards.push(card);
  }
  return [...sections.values(), last].filter(
    (section) => section.ai + section.clear + section.cards.length > 0,
  );
}

const FRONT =
  /^(?:opening|abstract(?: (?:and|&) introduction)?|introduction(?! (?:of|to) )(?: .*)?)?$/;
const END = /^(?:conclusions?|concluding)(?: |$)| conclusions?$/;

/** The words of a heading in lower case, without its number ("1." or "I."). */
function headingWords(name: string): string {
  const words = name.toLowerCase().match(/[\p{L}\p{N}]+|&/gu) ?? [];
  const first = words.findIndex((word) => !/^(?:\d+|[ivx]+)$/.test(word));
  return first < 0 ? "" : words.slice(first).join(" ");
}

/** The order to work in: the front, the conclusion, the body, and then what is
 *  behind the paper. The review picks what to write suggestions for in the same
 *  order (`importance` in editorial/v3/verdicts.rs), and reads a heading the
 *  same way: "The Introduction of the Euro" is no front. */
export function workOrder(
  sections: readonly ReadingSection[],
): ReadingSection[] {
  const rank = ({ name, behind }: ReadingSection) => {
    if (behind) return 3;
    const words = headingWords(name);
    return FRONT.test(words) ? 0 : END.test(words) ? 1 : 2;
  };
  return [...sections].sort((a, b) => rank(a) - rank(b));
}

/** The section each heading of the paper opens, in the paper's order. A chapter
 *  that is all notes and exhibits belongs to the ones behind it. */
export function paperOpenings(
  paragraphs: readonly Pick<ReadParagraph, "chapter" | "behind">[],
): string[] {
  const front = new Set(
    paragraphs.flatMap((row) => (row.behind ? [] : [row.chapter])),
  );
  return paragraphs.flatMap(({ chapter }, index) =>
    index > 0 && paragraphs[index - 1].chapter === chapter
      ? []
      : [front.has(chapter) ? chapter : BEHIND],
  );
}

export const countVerdict = (
  reading: EditReading,
  verdict: ReadParagraph["verdict"],
) => reading.paragraphs.filter((row) => row.verdict === verdict).length;

/** Where a section the author is rewriting is noted. */
export const sectionNote = (section: Pick<ReadingSection, "name">) =>
  `section:${section.name}`;

/** Whether the author said they'll rewrite this section themselves. */
export const isRewriting = (
  section: Pick<ReadingSection, "name">,
  decisions: Decisions,
) => decisions[sectionNote(section)]?.status === "done";

export const cardEdits = (card: ReadingCard): DocumentEdit[] =>
  card.whole ? [card.whole, ...card.sentences] : card.sentences;

/** A paragraph is decided as a whole, or once every sentence edit in it is. */
export function isDecided(card: ReadingCard, decisions: Decisions): boolean {
  return (
    !!(card.whole && decisions[card.whole.id]?.status) ||
    (card.sentences.length > 0 &&
      card.sentences.every(({ id }) => !!decisions[id]?.status))
  );
}

export const undecidedCards = (
  section: ReadingSection,
  decisions: Decisions,
): ReadingCard[] =>
  isRewriting(section, decisions)
    ? []
    : section.cards.filter((card) => !isDecided(card, decisions));

/** Decisions made and to make, without the sections the author rewrites. */
export function readingProgress(
  sections: readonly ReadingSection[],
  decisions: Decisions,
): { decided: number; total: number } {
  const total = sections
    .filter((section) => !isRewriting(section, decisions))
    .reduce((sum, section) => sum + section.cards.length, 0);
  const left = sections.reduce(
    (sum, section) => sum + undecidedCards(section, decisions).length,
    0,
  );
  return { decided: total - left, total };
}

/** The version that deletes the sentence, when there is one. */
export const cutVersion = (edit: DocumentEdit): EditVersion | undefined =>
  edit.versions?.find((version) => !version.text);

/** What an earlier draft had in the paragraph's place, when the author gave
 *  one and it was written over. */
export const earlierDraft = (whole?: DocumentEdit): EditVersion | undefined =>
  whole?.versions?.[0];

export interface ReadingCut {
  card: ReadingCard;
  edit: DocumentEdit;
}

/** Whether a cut still waits for an answer. The paragraph can also have been
 *  settled as a whole. */
export const isOpenCut = (
  { card, edit }: ReadingCut,
  decisions: Decisions,
): boolean =>
  !decisions[edit.id]?.status &&
  !(card.whole && decisions[card.whole.id]?.status);

/** The sentences that can go and have no decision, in the paper's order. */
export function openCuts(
  sections: readonly ReadingSection[],
  decisions: Decisions,
): ReadingCut[] {
  return sections
    .filter((section) => !isRewriting(section, decisions))
    .flatMap((section) => section.cards)
    .flatMap((card) =>
      card.sentences.filter(cutVersion).map((edit) => ({ card, edit })),
    )
    .filter((cut) => isOpenCut(cut, decisions));
}

/** The edits that are not suggestions waiting for an answer: whole paragraphs,
 *  which only the author can answer for, and the sentences of a paragraph or a section that
 *  the author has taken over. */
export function notOffered(set: EditSet, decisions: Decisions): Set<string> {
  const ids = new Set<string>();
  for (const section of readingSections(set))
    for (const { whole, sentences } of section.cards) {
      if (whole) ids.add(whole.id);
      if (
        isRewriting(section, decisions) ||
        (whole && decisions[whole.id]?.status)
      )
        for (const { id } of sentences) ids.add(id);
    }
  return ids;
}

const flat = (text: string) => text.replace(/\s+/g, " ").trim();

/** Whether `text` has `item` as itself, not as part of a longer number or word:
 *  "2%" isn't in "12%", "3" isn't in "3.5" or "3,500", and "2 percent" isn't in
 *  "2 percentage points". A letter beside a number is no part of it, as in
 *  "1990s", and neither is the full stop after it. */
function stands(text: string, item: string): boolean {
  const [digitFirst, digitLast] = [/^\d/.test(item), /\d$/.test(item)];
  const letterLast = /\p{L}$/u.test(item);
  const thousands = /^\d{3}(?!\d)/;
  for (let at = text.indexOf(item); at >= 0; at = text.indexOf(item, at + 1)) {
    const before = text.slice(Math.max(0, at - 2), at);
    const after = text.slice(at + item.length, at + item.length + 5);
    const partial =
      (digitFirst &&
        (/\d\.?$/.test(before) ||
          (/\d,$/.test(before) && thousands.test(item)))) ||
      (digitLast &&
        (/^\.?\d/.test(after) ||
          (after[0] === "," && thousands.test(after.slice(1))))) ||
      // More than one of them is the same item.
      (letterLast && /^(?!s(?![\p{L}\d]))[\p{L}\d]/u.test(after));
    if (!partial) return true;
  }
  return false;
}

/** Which of the things to keep `text` has, whatever its spacing. */
export function keptIn(text: string, keep: readonly string[]): boolean[] {
  const folded = flat(text);
  return keep.map((item) => stands(folded, flat(item)));
}

type Span = readonly [start: number, end: number];

/** Quotation marks, dashes and case alike, with every character in its place,
 *  because a model rarely copies those exactly. */
function alike(text: string): string {
  return (
    text
      .replace(/[“”„]/g, '"')
      .replace(/[‘’‚]/g, "'")
      .replace(/[–—‐‑−]/g, "-")
      // The one letter that is longer in lower case.
      .replace(/İ/g, "I")
      .toLowerCase()
  );
}

function find(text: string, words: string, from = 0): Span | null {
  const wanted = alike(flat(words));
  const at = wanted ? alike(text).indexOf(wanted, from) : -1;
  return at < 0 ? null : [at, at + wanted.length];
}

/** `span` widened to the whole of a formula it cuts, so its LaTeX typesets. */
function wholeFormula(text: string, [start, end]: Span): Span {
  let at = 0;
  for (const piece of markedPieces(text, [text.slice(start, end)])) {
    const next = at + piece.text.length;
    if (piece.marked && at <= start && next >= end) return [at, next];
    at = next;
  }
  return [start, end];
}

const LETTER = /[\p{L}\p{N}]/u;

/** `span` widened to the ends of the words it cuts. */
function wholeWords(text: string, [start, end]: Span): Span {
  let [from, to] = [start, end];
  while (from > 0 && LETTER.test(text[from - 1]) && LETTER.test(text[from]))
    from -= 1;
  while (to < text.length && LETTER.test(text[to - 1]) && LETTER.test(text[to]))
    to += 1;
  return [from, to];
}

/** Where the reader's quotation is. One with an ellipsis has several places. */
function quoted(text: string, quote: string): Span[] {
  return quote
    .replace(/^["“”'‘’]+|["“”'‘’]+$/g, "")
    .split(/…|\.\.\./)
    .filter((part) => part.trim().length > 3)
    .flatMap((part) => {
      const span = find(text, part);
      return span ? [wholeFormula(text, wholeWords(text, span))] : [];
    });
}

/** Whether the paragraph shows the reader's quotation itself. */
export const showsQuote = ({ text, quote }: ReadParagraph): boolean =>
  !!quote && quoted(flat(text), quote).length > 0;

/** The version an accepted edit uses; the first when none was named. */
export const chosenVersion = (
  edit: DocumentEdit,
  decision?: { version?: string },
): EditVersion | undefined =>
  edit.versions?.find((version) => version.id === decision?.version) ??
  edit.versions?.[0];

/** What was decided for one sentence. */
export const sentenceDecision = (
  edit: DocumentEdit,
  decision?: Decisions[string],
): string =>
  decision?.status !== "accept"
    ? "Kept"
    : chosenVersion(edit, decision)?.text
      ? "Reworded by AI"
      : "Cut";

interface Sentence {
  edit: DocumentEdit;
  /** What it covers: the sentence, and a neighbor its version also replaces. */
  span: Span;
  /** The text put in its place, or null while it stands. */
  now: string | null;
}

const overlap = (a: Span, b: Span) => a[0] < b[1] && b[0] < a[1];

/** What a version of the sentence at `own` replaces there. */
function versionSpan(
  text: string,
  own: Span | null,
  version?: EditVersion,
): Span | null {
  if (!version?.original) return own;
  const first = find(text, version.original);
  let span = first;
  while (span && own && span[1] < own[1])
    span = find(text, version.original, span[0] + 1);
  return span ?? first;
}

/** Where the paragraph's sentence edits are, with what each decision leaves.
 *  The edits come in the paragraph's order. */
function located(
  text: string,
  sentences: readonly DocumentEdit[],
  decisions: Decisions,
): Sentence[] {
  let from = 0;
  return sentences.flatMap((edit) => {
    const own = find(text, edit.original, from) ?? find(text, edit.original);
    if (own) from = own[1];
    const decision = decisions[edit.id];
    const words = decision?.status === "accept" ? decision.text : undefined;
    const version =
      decision?.status === "accept" && !words
        ? chosenVersion(edit, decision)
        : undefined;
    const span = versionSpan(text, own, version);
    const now = words || (version ? (version.text ?? "") : null);
    return span ? [{ edit, span, now }] : [];
  });
}

/** Those of `found` that the paragraph can show, by place. Of two accepted
 *  versions that replace the same sentence the first stands, and an edit of a
 *  sentence that was replaced has nothing left to mark. */
function standing(found: readonly Sentence[]): Sentence[] {
  const kept: Sentence[] = [];
  for (const item of [
    ...found.filter(({ now }) => now !== null),
    ...found.filter(({ now }) => now === null),
  ])
    if (!kept.some(({ span }) => overlap(span, item.span))) kept.push(item);
  return kept.sort((a, b) => a.span[0] - b.span[0]);
}

const placed = (
  text: string,
  sentences: readonly DocumentEdit[],
  decisions: Decisions,
) => standing(located(text, sentences, decisions));

/** Whether another accepted edit already changes text that `version` replaces,
 *  as two that both take in the sentence between them do. */
export function isTaken(
  { paragraph, sentences }: Pick<ReadingCard, "paragraph" | "sentences">,
  edit: DocumentEdit,
  version: EditVersion,
  decisions: Decisions,
): boolean {
  const accepted = ({ id }: DocumentEdit) =>
    id !== edit.id && decisions[id]?.status === "accept";
  if (!sentences.some(accepted)) return false;
  const found = located(flat(paragraph.text), sentences, {
    ...decisions,
    [edit.id]: { status: "accept", version: version.id },
  });
  const span = found.find((item) => item.edit.id === edit.id)?.span;
  return (
    !!span &&
    found.some((item) => accepted(item.edit) && overlap(item.span, span))
  );
}

/** The decisions without an accepted version that replaces text another one
 *  in the paragraph already does. Nothing can put both in, so the later one is
 *  open again. The card offers only one of them, but a saved review can have
 *  both. */
export function withoutOverlaps<T extends Decisions[string]>(
  cards: Iterable<ReadingCard>,
  decisions: Readonly<Record<string, T>>,
): Record<string, T> {
  const open: [string, T][] = [];
  for (const { paragraph, sentences } of cards) {
    if (
      sentences.filter(({ id }) => decisions[id]?.status === "accept").length <
      2
    )
      continue;
    const found = located(flat(paragraph.text), sentences, decisions);
    const stands = standing(found);
    for (const item of found)
      if (item.now !== null && !stands.includes(item))
        open.push([
          item.edit.id,
          { ...decisions[item.edit.id], status: "" } as T,
        ]);
  }
  return open.length
    ? { ...decisions, ...Object.fromEntries(open) }
    : decisions;
}

/** The decisions that count for the paper. A section the author rewrites has
 *  none, and a paragraph decided as a whole has only its own. The others stay
 *  saved, for when the author takes that back. */
export function inForce<T extends Decisions[string]>(
  set: EditSet,
  decisions: Readonly<Record<string, T>>,
): Record<string, T> {
  const sections = readingSections(set);
  const result = {
    ...withoutOverlaps(
      sections.flatMap((section) => section.cards),
      decisions,
    ),
  };
  for (const section of sections)
    for (const card of section.cards) {
      const { whole, sentences } = card;
      const left = isRewriting(section, decisions)
        ? cardEdits(card)
        : whole && decisions[whole.id]?.status
          ? sentences
          : [];
      for (const { id } of left) delete result[id];
    }
  return result;
}

export interface ReadingPiece {
  text: string;
  /** Words the reader quoted. */
  quote?: boolean;
  /** Words that show a sentence's habit. */
  habit?: boolean;
  /** A sentence that was cut. */
  gone?: boolean;
}

/** The paragraph as it stands: the words that give it away marked, and each
 *  decided sentence as that decision leaves it. */
export function paragraphPieces(
  { paragraph, sentences }: Pick<ReadingCard, "paragraph" | "sentences">,
  decisions: Decisions,
): ReadingPiece[] {
  const text = flat(paragraph.text);
  const edits = placed(text, sentences, decisions);
  const quotes = quoted(text, paragraph.quote ?? "");
  const habits = edits
    .filter(({ edit }) => !decisions[edit.id]?.status)
    .flatMap(({ edit, span: [start, end] }) => {
      const sentence = text.slice(start, end);
      return (edit.words ?? []).flatMap((words): Span[] => {
        const span = find(sentence, words);
        if (!span) return [];
        const [from, to] = wholeFormula(sentence, span);
        return [[start + from, start + to]];
      });
    });
  const inside = (spans: readonly Span[], at: number) =>
    spans.some(([start, end]) => start <= at && at < end);
  const pieces: ReadingPiece[] = [];
  const plain = (from: number, to: number) => {
    const ends = [...quotes, ...habits]
      .flat()
      .filter((at) => at > from && at < to);
    let start = from;
    for (const end of [...new Set([...ends, to])].sort((a, b) => a - b)) {
      if (end > start)
        pieces.push({
          text: text.slice(start, end),
          ...(inside(quotes, start) ? { quote: true } : {}),
          ...(inside(habits, start) ? { habit: true } : {}),
        });
      start = end;
    }
  };
  let from = 0;
  for (const { span, now } of edits) {
    if (now === null) continue;
    plain(from, span[0]);
    pieces.push(
      now ? { text: now } : { text: text.slice(...span), gone: true },
    );
    from = span[1];
  }
  plain(from, text.length);
  return pieces;
}

/** The paragraph with the versions chosen so far put in. */
export const currentText = (
  card: Pick<ReadingCard, "paragraph" | "sentences">,
  decisions: Decisions,
): string =>
  flat(
    paragraphPieces(card, decisions)
      .flatMap((piece) => (piece.gone ? [] : [piece.text]))
      .join(""),
  );

/** The text a decided paragraph keeps; "" when all of it was cut. */
export function keptText(card: ReadingCard, decisions: Decisions): string {
  const own = card.whole && decisions[card.whole.id];
  if (own?.status === "accept" && card.whole)
    return own.text || (earlierDraft(card.whole)?.text ?? "");
  if (own?.status === "reject") return flat(card.paragraph.text);
  return currentText(card, decisions);
}

/** What was decided for a paragraph, in a few words. */
export function decisionName(card: ReadingCard, decisions: Decisions): string {
  const whole = card.whole && decisions[card.whole.id];
  const own = whole?.status;
  if (own === "accept")
    return whole?.text ? "Your own wording" : "From your earlier draft";
  let cut = 0;
  let reworded = 0;
  let kept = 0;
  for (const edit of card.sentences) {
    const decision = decisions[edit.id];
    if (decision?.status !== "accept") kept += 1;
    else if (chosenVersion(edit, decision)?.text) reworded += 1;
    else cut += 1;
  }
  if (own === "reject" || kept === card.sentences.length)
    return "Kept as it is";
  return [
    cut && `${cut} cut`,
    reworded && `${reworded} reworded by AI`,
    kept && `${kept} kept`,
  ]
    .filter(Boolean)
    .join(" · ");
}

/** A full stop after one of these, or after an initial, ends no sentence. */
const ABBREVIATION =
  /(?:\b(?:al|cf|e\.g|i\.e|etc|vs|figs?|eqs?|secs?|no|pp?|st|dr|prof|jr|approx)|\b\p{Lu})\.$/iu;

function sentencesOf(text: string): string[] {
  const found: string[] = [];
  let from = 0;
  for (const match of text.matchAll(
    /[.!?]["”’')\]]*\s+(?=["“‘'([]*[\p{Lu}\d$\\])/gu,
  )) {
    if (ABBREVIATION.test(text.slice(from, match.index + 1))) continue;
    const end = match.index + match[0].length;
    found.push(text.slice(from, end).trim());
    from = end;
  }
  return [...found, text.slice(from).trim()].filter(Boolean);
}

/** The sentences on either side of `edit` in its paragraph, as other decisions
 *  leave it, to read a cut in its place. Wording that was chosen for `edit` can
 *  replace one of them too, and then the next one is beside it. */
export function neighbors(
  { paragraph, sentences }: ReadingCard,
  edit: DocumentEdit,
  decisions: Decisions,
): { before: string; after: string } {
  const text = flat(paragraph.text);
  const span = placed(text, sentences, decisions).find(
    (item) => item.edit.id === edit.id,
  )?.span;
  if (!span) return { before: "", after: "" };
  const side = (text: string) =>
    sentencesOf(
      currentText(
        {
          paragraph: { ...paragraph, text },
          sentences: sentences.filter(({ id }) => id !== edit.id),
        },
        decisions,
      ),
    );
  return {
    before: side(text.slice(0, span[0])).pop() ?? "",
    after: side(text.slice(span[1]))[0] ?? "",
  };
}
