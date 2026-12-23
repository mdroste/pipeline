// One sentence that Deslopify marked: the words that give it away, why, and
// what the author can put in its place. One press decides. A decided card shows
// the text that decision keeps, with a way back.
import { useId, useRef, useState } from "react";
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
import FindingHeader from "./FindingHeader";
import "./markCard.css";

export type MarkChoice = Omit<Annotation, "note">;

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
      <blockquote className="edit-passage">
        {text ? (
          <InlineMathText text={text} verbatim />
        ) : (
          <del>
            <InlineMathText text={edit.original} verbatim />
          </del>
        )}
      </blockquote>
      <div className="edit-actions">
        <span className="mark-decision">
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

export default function MarkCard({
  edit,
  number,
  id,
  choice,
  ready,
  onOpen,
  onDecide,
}: {
  edit: DocumentEdit;
  number: number;
  id: string;
  choice?: MarkChoice;
  /** Saved decisions have loaded, so a new one can't overwrite them. */
  ready: boolean;
  onOpen?: () => void;
  onDecide: (choice: MarkChoice) => void;
}) {
  const field = useId();
  const card = useRef<HTMLElement>(null);
  // The pressed button goes away with the choice it made, so the keyboard
  // moves to the control that takes its place.
  const decide = (next: MarkChoice) => {
    onDecide(next);
    requestAnimationFrame(() =>
      card.current
        ?.querySelector<HTMLElement>(".edit-actions button")
        ?.focus({ preventScroll: true }),
    );
  };
  const [draft, setDraft] = useState<string | null>(null);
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
            <button type="button" className="edit-place" onClick={onOpen}>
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
          onUndo={() => {
            setDraft(choice?.text ?? null);
            decide({ status: "" });
          }}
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
                onUse={() => decide({ status: "accept", version: version.id })}
              />
            ))}
            {draft !== null && (
              <li className="mark-own">
                <TextField
                  id={field}
                  label="Your own wording"
                  help={edit.question}
                  multiline
                  rows={3}
                  value={draft}
                  autoFocus
                  onChange={(event) => setDraft(event.target.value)}
                />
                <Button
                  size="sm"
                  disabled={!ready || !draft.trim()}
                  aria-label="Use your own wording"
                  onClick={() =>
                    decide({ status: "accept", text: draft.trim() })
                  }
                >
                  Use
                </Button>
              </li>
            )}
          </ul>
          {edit.question && draft === null && (
            <p className="mark-question">
              <InlineMathText text={edit.question} />
            </p>
          )}
          <div className="edit-actions">
            <Button
              size="sm"
              disabled={!ready}
              onClick={() => decide({ status: "reject" })}
            >
              Keep mine
            </Button>
            {draft === null ? (
              <Button
                size="sm"
                variant="quiet"
                onClick={() => setDraft(edit.original.replace(/\s+/g, " "))}
              >
                Write my own
              </Button>
            ) : (
              <Button size="sm" variant="quiet" onClick={() => setDraft(null)}>
                Cancel
              </Button>
            )}
          </div>
        </>
      )}
    </article>
  );
}
