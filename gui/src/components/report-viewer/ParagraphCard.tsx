// One paragraph that reads as AI: the words that give it away, why, and what
// the author can do about it. Two things are kept apart, each under its own
// name: why the paragraph reads as AI, and what is wrong with its sentences,
// which is a matter of writing and was looked at in only some paragraphs. A
// sentence can be cut or put another way, and the paragraph can be written
// anew or kept. A decided card shows the text it keeps, with a way back. A
// decision on the paragraph leaves the ones on its sentences and what the
// author wrote saved, for when they take it back. The edits and the paper's
// own text share this card.
import { memo, useMemo, type RefObject } from "react";
import {
  editPlace,
  versionName,
  versionReach,
} from "../../lib/editPresentation";
import { habitMeaning, kindMeaning } from "../../lib/habits";
import {
  cardEdits,
  decisionName,
  earlierDraft,
  isDecided,
  isTaken,
  keptText,
  paragraphPieces,
  reasonParts,
  sentenceDecision,
  sentenceState,
  showsQuote,
  type ReadingCard,
  type ReadingPiece,
} from "../../lib/reading";
import type {
  DocumentEdit,
  EditVersion,
  ReadParagraph,
} from "../../lib/reviewTypes";
import Button from "../../ui/Button";
import { Fact, Facts } from "../../ui/Facts";
import type { Annotations } from "../report-workspace/findingNotes";
import { InlineMathText } from "./CompactMarkdown";
import type { OpenPassage } from "./EditsReader";
import FindingHeader from "./FindingHeader";
import type { MarkChoice } from "./MarkCard";
import OwnWording, { type LoadSource } from "./OwnWording";
import { focusCard } from "./readingKeys";
import "./editsReader.css";
import "./paragraphCard.css";

export type { LoadSource };
/** Decisions to save together, by edit. */
export type Choices = Record<string, MarkChoice>;

/** Text from the paper. A formula's renderer drops the spaces around it. */
export function Pieces({ pieces }: { pieces: readonly ReadingPiece[] }) {
  return pieces.map(({ text, quote, habit, gone }, index) => {
    const content = <InlineMathText text={text} verbatim />;
    const look = [quote && "is-quote", habit && "is-habit"]
      .filter(Boolean)
      .join(" ");
    return (
      <span key={index}>
        {/^\s/.test(text) && " "}
        {gone ? (
          <del>{content}</del>
        ) : look ? (
          <mark className={look}>{content}</mark>
        ) : (
          content
        )}
        {/\s$/.test(text) && " "}
      </span>
    );
  });
}

/** Another paragraph that a reason names: what to call it, and its card when
 *  it has one. */
export interface PassageName {
  label: string;
  href?: string;
}
/** Undefined for a number that is no paragraph of the paper. */
export type NamePassage = (paragraph: number) => PassageName | undefined;

/** Why the paragraph reads as AI, in the reader's words. Its own numbers for
 *  other paragraphs become names the author can follow. */
function Reason({
  paragraph,
  name,
}: {
  paragraph: ReadParagraph;
  name?: NamePassage;
}) {
  if (!name) return <InlineMathText text={paragraph.reason ?? ""} />;
  return reasonParts(paragraph).map((part, index) => {
    const named = typeof part === "number" ? name(part) : undefined;
    if (named?.href)
      return (
        <a key={index} href={named.href}>
          {named.label}
        </a>
      );
    // A number that is no paragraph stays as the reader wrote it.
    const text = named?.label ?? (typeof part === "number" ? `P${part}` : part);
    return (
      <span key={index}>
        {/^\s/.test(text) && " "}
        <InlineMathText text={text} />
        {/\s$/.test(text) && " "}
      </span>
    );
  });
}

const SENTENCES = {
  none: "No habits found",
  unchecked: "Not checked",
} as const;

/** Whether the box for the author's own wording is open. Until they open or
 *  close it, it is where they left a draft and decided nothing. */
export function isWriting(
  card: ReadingCard,
  annotations: Annotations,
  opened?: boolean,
): boolean {
  const { whole } = card;
  return (
    !!whole &&
    (opened ??
      (!!annotations[whole.id]?.draft && !isDecided(card, annotations)))
  );
}

/** One version of a marked sentence: what it takes out, or the wording it puts
 *  in, which says who wrote it. */
function VersionRow({
  edit,
  version,
  taken,
  ready,
  onUse,
}: {
  edit: DocumentEdit;
  version: EditVersion;
  /** Another accepted edit changes the same text. */
  taken: boolean;
  ready: boolean;
  onUse: () => void;
}) {
  const note = [
    ...(version.text
      ? [
          versionName(version.kind),
          "Written by AI",
          versionReach(edit, version),
        ]
      : []),
    taken && "You already replaced part of this",
  ]
    .filter(Boolean)
    .join(" · ");
  return (
    <li>
      <div className="card-version ui-diff">
        {version.text ? (
          <InlineMathText text={version.text} verbatim />
        ) : (
          <del>
            <InlineMathText text={edit.original} verbatim />
          </del>
        )}
        {note && (
          <span
            className="card-note"
            title={version.text ? kindMeaning(version.kind) : undefined}
          >
            {note}
          </span>
        )}
      </div>
      <Button
        size="sm"
        data-choice
        disabled={!ready || taken}
        aria-label={
          version.text ? `Use “${versionName(version.kind)}”` : undefined
        }
        onClick={onUse}
      >
        {version.text ? "Use" : "Cut"}
      </Button>
    </li>
  );
}

/** What is wrong with one sentence, and what can go in its place. */
function SentenceEdit({
  edit,
  choice,
  choices,
  taken,
  ready,
  onDecide,
}: {
  edit: DocumentEdit;
  choice?: MarkChoice;
  /** Without them it only says what is wrong. */
  choices: boolean;
  taken: (version: EditVersion) => boolean;
  ready: boolean;
  onDecide: (choice: MarkChoice) => void;
}) {
  const decided = !!choice?.status;
  return (
    <li className="card-sentence">
      <div className="card-habit">
        <p>
          <strong title={habitMeaning(edit.kind)}>{edit.kind}</strong>{" "}
          {!decided && (
            <>
              {!!edit.words?.length && (
                <>
                  “
                  <mark className="is-habit">
                    <InlineMathText text={edit.words.join("… ")} verbatim />
                  </mark>
                  ”{" "}
                </>
              )}
              <InlineMathText text={edit.reason} />
              {edit.question && (
                <>
                  {" "}
                  <InlineMathText text={edit.question} />
                </>
              )}
            </>
          )}
          {decided && (
            <span className="card-note">{sentenceDecision(edit, choice)}</span>
          )}
        </p>
        {choices && (
          <Button
            size="sm"
            variant="quiet"
            disabled={!ready}
            aria-label={
              decided ? `Change “${edit.kind}”` : `Keep “${edit.kind}”`
            }
            onClick={() => onDecide({ status: decided ? "" : "reject" })}
          >
            {decided ? "Change" : "Keep"}
          </Button>
        )}
      </div>
      {choices && !decided && edit.versions?.length === 0 && (
        <p className="card-note">
          {edit.unwritten
            ? "No suggestion was written for this sentence."
            : "No suggestion was good enough to offer."}
        </p>
      )}
      {choices && !decided && !!edit.versions?.length && (
        <ul className="card-versions" aria-label={`Choices for ${edit.kind}`}>
          {edit.versions.map((version) => (
            <VersionRow
              key={version.id}
              edit={edit}
              version={version}
              taken={taken(version)}
              ready={ready}
              onUse={() => onDecide({ status: "accept", version: version.id })}
            />
          ))}
        </ul>
      )}
    </li>
  );
}

interface Props {
  card: ReadingCard;
  id: string;
  annotations: Annotations;
  /** Saved decisions have loaded, so a new one can't overwrite them. */
  ready: boolean;
  /** Whether they opened or closed the box for their own wording. */
  opened?: boolean;
  onOpened: (card: ReadingCard, open: boolean) => void;
  /** The number of the card whose box they just asked for, until it has the
   *  keyboard. A box that opens on a draft leaves the keyboard alone. */
  asked: RefObject<number | null>;
  onDecide: (card: ReadingCard, choices: Choices) => void;
  onOpen?: OpenPassage;
  loadSource?: LoadSource;
  /** Opens the paragraph of an edit in its project's LaTeX. */
  onSource?: (edit: DocumentEdit) => void;
  /** Names another paragraph that a reason mentions. */
  namePassage?: NamePassage;
}

function ParagraphCard({
  card,
  id,
  annotations,
  ready,
  opened,
  onOpened,
  asked,
  onDecide,
  onOpen,
  loadSource,
  onSource,
  namePassage,
}: Props) {
  const { number, paragraph, whole, sentences } = card;
  const state = sentenceState(card);
  const quoteShown = showsQuote(paragraph);
  const located = whole ?? sentences[0];
  const own = whole && annotations[whole.id];
  const writing = isWriting(card, annotations, opened);
  const decided = isDecided(card, annotations);
  const pieces = useMemo(
    () => paragraphPieces(card, annotations),
    // The card is only drawn anew when one of its own decisions changed.
    [card, annotations],
  );
  const write = () => {
    asked.current = number;
    onOpened(card, true);
  };
  const decide = (choices: Choices) => {
    onDecide(card, choices);
    focusCard(id);
  };
  /** Decides on the whole paragraph. A draft stays with it, out of sight. */
  const decideWhole = (choice: MarkChoice) => {
    if (!whole) return;
    onOpened(card, false);
    decide({
      [whole.id]: { ...choice, ...(own?.draft ? { draft: own.draft } : {}) },
    });
  };
  const clearAll = (): Choices =>
    Object.fromEntries(
      sentences.flatMap(({ id }) =>
        annotations[id]?.status ? [[id, { status: "" }] as const] : [],
      ),
    );
  const change = () => {
    // The box opens again with what they wrote, which stays in use until they
    // use something else.
    if (own?.status === "accept" && own.text) write();
    else if (own?.status) decideWhole({ status: "" });
    else decide(clearAll());
  };
  const writeLabel = own?.draft ? "Continue my draft" : "Write my own";
  // The card is under its main section's name already.
  const place =
    editPlace({
      page: paragraph.page,
      section: paragraph.section === paragraph.chapter ? "" : paragraph.section,
    }) || "Show in document";
  const earlier = earlierDraft(whole);
  const kept = decided ? keptText(card, annotations) : "";
  return (
    <article
      id={id}
      tabIndex={-1}
      data-reading-card
      className="edit-card paragraph-card"
      aria-label={`Edit ${number}, ${place}`}
      data-decided={(decided && !writing) || undefined}
    >
      <FindingHeader
        position={`Edit ${number}`}
        actions={
          <>
            {onOpen ? (
              <button
                type="button"
                className="edit-place"
                onClick={() =>
                  onOpen(
                    {
                      page: paragraph.page,
                      // The words to look for there. A whole paragraph seldom
                      // reads the same in a page's own text.
                      quote:
                        (quoteShown && paragraph.quote) ||
                        sentences[0]?.original ||
                        paragraph.text,
                    },
                    number,
                  )
                }
              >
                {place}
              </button>
            ) : (
              <span>{place}</span>
            )}
            {onSource && located && (
              <button
                type="button"
                className="edit-place"
                onClick={() => onSource(located)}
              >
                Open in Files
              </button>
            )}
          </>
        }
      />
      {decided && !writing ? (
        <>
          <blockquote className="edit-passage ui-diff">
            {kept ? (
              <InlineMathText text={kept} verbatim />
            ) : (
              <Pieces pieces={pieces} />
            )}
          </blockquote>
          <div className="edit-actions">
            <span className="card-decision">
              {decisionName(card, annotations)}
            </span>
            <Button
              size="sm"
              variant="quiet"
              disabled={!ready}
              onClick={change}
            >
              Change
            </Button>
            {whole && !own?.status && (
              <Button
                size="sm"
                variant="quiet"
                disabled={!ready}
                onClick={write}
              >
                {writeLabel}
              </Button>
            )}
          </div>
        </>
      ) : (
        <>
          <blockquote className="edit-passage ui-diff">
            <Pieces pieces={pieces} />
          </blockquote>
          {whole && (!!paragraph.reason || state) && (
            <Facts className="card-facts mb-2">
              {paragraph.reason && (
                <Fact
                  // The label looks like the words it is about.
                  label={
                    quoteShown ? (
                      <mark className="is-quote">Reads as AI</mark>
                    ) : (
                      "Reads as AI"
                    )
                  }
                >
                  {paragraph.quote && !quoteShown && (
                    <>
                      “<InlineMathText text={paragraph.quote} verbatim />”{" "}
                    </>
                  )}
                  <Reason paragraph={paragraph} name={namePassage} />
                </Fact>
              )}
              {state && (
                <Fact label="Sentences">
                  {state === "edits"
                    ? `${sentences.length} to edit`
                    : SENTENCES[state]}
                </Fact>
              )}
            </Facts>
          )}
          {sentences.length > 0 && (
            <ul className="card-sentences" aria-label="Sentences">
              {sentences.map((edit) => (
                <SentenceEdit
                  key={edit.id}
                  edit={edit}
                  choice={annotations[edit.id]}
                  choices={!writing}
                  taken={(version) => isTaken(card, edit, version, annotations)}
                  ready={ready}
                  onDecide={(choice) => decide({ [edit.id]: choice })}
                />
              ))}
            </ul>
          )}
          {paragraph.stood && (
            <p className="edit-reason">
              Most of this wording is in your earlier draft.
            </p>
          )}
          {earlier?.text && whole && !writing && (
            <section className="card-earlier" aria-label="Earlier draft">
              <div className="card-version">
                <strong>Earlier draft</strong>{" "}
                <InlineMathText text={earlier.text} verbatim />
              </div>
              <Button
                size="sm"
                data-choice
                disabled={!ready}
                aria-label="Use your earlier draft"
                onClick={() =>
                  decideWhole({ status: "accept", version: earlier.id })
                }
              >
                Use
              </Button>
            </section>
          )}
          {writing && whole ? (
            <OwnWording
              card={card}
              whole={whole}
              annotations={annotations}
              asked={asked}
              ready={ready}
              loadSource={loadSource}
              onSave={(draft) =>
                onDecide(card, {
                  [whole.id]: { status: "", ...own, draft },
                })
              }
              onUse={(draft) => {
                onOpened(card, false);
                decide({ [whole.id]: { status: "accept", ...draft } });
              }}
              onCancel={() => {
                onOpened(card, false);
                focusCard(id);
              }}
              onDrop={(draft) => {
                onOpened(card, false);
                decide({ [whole.id]: { status: "", draft } });
              }}
            />
          ) : (
            whole && (
              <div className="edit-actions">
                <Button size="sm" data-choice disabled={!ready} onClick={write}>
                  {writeLabel}
                </Button>
                <Button
                  size="sm"
                  disabled={!ready}
                  onClick={() => decideWhole({ status: "reject" })}
                >
                  Keep mine
                </Button>
              </div>
            )
          )}
        </>
      )}
    </article>
  );
}

/** A long paper has hundreds of these, so one is drawn anew only when its own
 *  edits have a new decision. */
export default memo(
  ParagraphCard,
  (before, after) =>
    (Object.keys(after) as (keyof Props)[]).every(
      (key) => key === "annotations" || before[key] === after[key],
    ) &&
    cardEdits(after.card).every(
      ({ id }) => before.annotations[id] === after.annotations[id],
    ),
);
