// One sentence that Deslopify marked: the words that give it away, why, and
// what the author can put in its place. One press decides. A decided card shows
// the text that decision keeps, with a way back.
import { memo, useId, useRef, useState } from "react";
import {
  editName,
  editPlace,
  markedPieces,
  versionName,
  versionReach,
  type EditVerdict,
} from "../../lib/editPresentation";
import type { DocumentEdit, EditVersion } from "../../lib/reviewTypes";
import Button from "../../ui/Button";
import TextField from "../../ui/TextField";
import type { Annotation } from "../report-workspace/findingNotes";
import { InlineMathText } from "./CompactMarkdown";
import type { OpenPassage } from "./EditsReader";
import FindingHeader from "./FindingHeader";
import "./markCard.css";

export type MarkChoice = Omit<Annotation, "note">;

/** The box for the author's own wording, as far as it isn't saved. */
export interface OwnBox {
  /** What the open box shows while there is nothing to save: the sentence as
   *  it is, or no words at all. */
  shown?: string;
  /** Wording the author canceled, to start from again. */
  canceled?: string;
}

/** The version an accepted mark uses; the first when none was named. */
function chosenVersion(edit: DocumentEdit, choice?: MarkChoice) {
  if (choice?.text) return undefined;
  return (
    edit.versions?.find((version) => version.id === choice?.version) ??
    edit.versions?.[0]
  );
}

function MarkedSentence({ edit }: { edit: DocumentEdit }) {
  return (
    <blockquote className="edit-passage mark-sentence">
      {markedPieces(edit.original, edit.words ?? []).map((piece, index) => {
        const text = <InlineMathText text={piece.text} verbatim />;
        return (
          <span key={index}>
            {/^\s/.test(piece.text) && " "}
            {piece.marked ? <mark>{text}</mark> : text}
            {/\s$/.test(piece.text) && " "}
          </span>
        );
      })}
    </blockquote>
  );
}

function Decided({
  edit,
  choice,
  ready,
  onUndo,
}: {
  edit: DocumentEdit;
  choice: MarkChoice;
  ready: boolean;
  onUndo: () => void;
}) {
  const version = chosenVersion(edit, choice);
  const kept = choice.status === "reject";
  const text = kept ? edit.original : (choice.text ?? version?.text);
  return (
    <>
      <blockquote className="edit-passage ui-diff">
        {text ? (
          <InlineMathText text={text} verbatim />
        ) : (
          <del>
            <InlineMathText text={edit.original} verbatim />
          </del>
        )}
      </blockquote>
      <div className="edit-actions">
        <span className="edit-decision">
          {kept
            ? "Kept as it is"
            : choice.text
              ? "Your own wording"
              : versionName(version?.kind ?? "")}
        </span>
        <Button size="sm" variant="quiet" disabled={!ready} onClick={onUndo}>
          Change
        </Button>
      </div>
    </>
  );
}

function VersionRow({
  edit,
  version,
  ready,
  onUse,
}: {
  edit: DocumentEdit;
  version: EditVersion;
  ready: boolean;
  onUse: () => void;
}) {
  const reach = versionReach(edit, version);
  const name = versionName(version.kind);
  return (
    <li>
      <span className="mark-kind">{name}</span>
      <div className="mark-text">
        {version.text ? (
          <InlineMathText text={version.text} verbatim />
        ) : (
          <span className="mark-cut">Delete the sentence</span>
        )}
        {reach && <span className="mark-reach">{reach}</span>}
      </div>
      <Button
        size="sm"
        disabled={!ready}
        aria-label={`Use “${name}”`}
        onClick={onUse}
      >
        Use
      </Button>
    </li>
  );
}

/** Memoized, and its callbacks take the edit, so typing in one card doesn't
 *  draw the rest. */
const MarkCard = memo(function MarkCard({
  edit,
  number,
  id,
  choice,
  box,
  ready,
  onOpen,
  onDecide,
  onBox,
}: {
  edit: DocumentEdit;
  number: number;
  id: string;
  /** What the author decided. An undecided mark's has only a draft. */
  choice?: MarkChoice;
  box?: OwnBox;
  /** Saved decisions have loaded, so a new one can't overwrite them. */
  ready: boolean;
  onOpen?: OpenPassage;
  onDecide: (edit: string, choice: MarkChoice) => void;
  onBox: (edit: string, box: OwnBox) => void;
}) {
  const field = useId();
  const card = useRef<HTMLElement>(null);
  // The reader keeps the draft, so it outlasts this card. Only pressing Write
  // my own moves the keyboard to it.
  const typed = choice?.draft;
  const own = typed?.text ?? box?.shown;
  const setDraft = (text?: string) =>
    onDecide(edit.id, { status: "", draft: text ? { text } : undefined });
  const [writing, setWriting] = useState(false);
  // The pressed button goes away with the choice it made, so the keyboard
  // moves to the control that takes its place.
  const decide = (next: MarkChoice) => {
    onDecide(edit.id, next);
    if (box?.shown !== undefined) onBox(edit.id, {});
    requestAnimationFrame(() =>
      card.current
        ?.querySelector<HTMLElement>(".edit-actions button")
        ?.focus({ preventScroll: true }),
    );
  };
  const verdict = (choice?.status ?? "") as EditVerdict;
  const place = editPlace(edit) || "Show in document";
  return (
    <article
      ref={card}
      className="edit-card mark-card"
      aria-label={`Edit ${number}, ${editName(edit)}`}
      data-verdict={verdict || undefined}
    >
      <FindingHeader
        id={id}
        position={`Edit ${number}`}
        topic={[edit.kind, edit.optional ? "Likely" : ""]
          .filter(Boolean)
          .join(" · ")}
        actions={
          onOpen ? (
            <button
              type="button"
              className="edit-place"
              onClick={() =>
                onOpen({ page: edit.page, quote: edit.original }, number)
              }
            >
              {place}
            </button>
          ) : (
            <span>{place}</span>
          )
        }
      />
      {verdict ? (
        <Decided
          edit={edit}
          choice={choice!}
          ready={ready}
          onUndo={() =>
            decide({
              status: "",
              draft: choice?.text ? { text: choice.text } : typed,
            })
          }
        />
      ) : (
        <>
          <MarkedSentence edit={edit} />
          <p className="edit-reason">
            <InlineMathText text={edit.reason} />
          </p>
          <ul className="mark-versions" aria-label="Versions">
            {edit.versions?.map((version) => (
              <VersionRow
                key={version.id}
                edit={edit}
                version={version}
                ready={ready}
                onUse={() =>
                  decide({
                    status: "accept",
                    version: version.id,
                    draft: typed,
                  })
                }
              />
            ))}
            {own !== undefined && (
              <li className="mark-own">
                <TextField
                  id={field}
                  label="Your own wording"
                  help={edit.question}
                  multiline
                  rows={3}
                  value={own}
                  autoFocus={writing}
                  onChange={({ target: { value } }) => {
                    if (value.trim()) return setDraft(value);
                    onBox(edit.id, { shown: value });
                    setDraft();
                  }}
                />
                <Button
                  size="sm"
                  disabled={!ready || !own.trim()}
                  aria-label="Use your own wording"
                  onClick={() => decide({ status: "accept", text: own.trim() })}
                >
                  Use
                </Button>
              </li>
            )}
          </ul>
          {edit.question && own === undefined && (
            <p className="mark-question">
              <InlineMathText text={edit.question} />
            </p>
          )}
          <div className="edit-actions">
            <Button
              size="sm"
              disabled={!ready}
              onClick={() => decide({ status: "reject", draft: typed })}
            >
              Keep mine
            </Button>
            {own === undefined ? (
              <Button
                size="sm"
                variant="quiet"
                disabled={!ready}
                onClick={() => {
                  setWriting(true);
                  if (box?.canceled) setDraft(box.canceled);
                  else
                    onBox(edit.id, {
                      shown: edit.original.replace(/\s+/g, " "),
                    });
                }}
              >
                Write my own
              </Button>
            ) : (
              <Button
                size="sm"
                variant="quiet"
                onClick={() => {
                  onBox(edit.id, { canceled: typed?.text });
                  if (typed !== undefined) setDraft();
                }}
              >
                Cancel
              </Button>
            )}
          </div>
        </>
      )}
    </article>
  );
});

export default MarkCard;
