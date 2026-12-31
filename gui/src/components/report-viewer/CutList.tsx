// The quick first pass over a paper: every sentence that can go with nothing
// lost, between the sentences on either side of it, to cut or to keep. A
// decision moves the keyboard to the next one. What was decided stays in its
// place until the list is left, so nothing slides under the pointer. A sentence
// can also have been reworded in the paper's own view meanwhile, and then the
// list shows that wording. Where the author settled the whole paragraph, it says
// how and offers nothing.
import { memo } from "react";
import { editPlace } from "../../lib/editPresentation";
import {
  chosenVersion,
  cutVersion,
  decisionName,
  isOpenCut,
  neighbors,
  paragraphPieces,
  sentenceDecision,
  type ReadingCard,
  type ReadingCut,
} from "../../lib/reading";
import Button from "../../ui/Button";
import type { Annotations } from "../report-workspace/findingNotes";
import { InlineMathText } from "./CompactMarkdown";
import type { OpenPassage } from "./EditsReader";
import FindingHeader from "./FindingHeader";
import { Pieces, type Choices } from "./ParagraphCard";
import { focusCard } from "./readingKeys";
import "./editsReader.css";
import "./paragraphCard.css";

interface Props {
  /** The cuts that were open when the list was. */
  cuts: readonly ReadingCut[];
  annotations: Annotations;
  ready: boolean;
  /** The element of a cut, by its edit's id. */
  cutId: (edit: string) => string;
  onDecide: (card: ReadingCard, choices: Choices) => void;
  onOpen?: OpenPassage;
}

export default memo(function CutList({
  cuts,
  annotations,
  ready,
  cutId,
  onDecide,
  onOpen,
}: Props) {
  const isOpen = (cut: ReadingCut) => isOpenCut(cut, annotations);
  return cuts.map((cut, index) => {
    const { card, edit } = cut;
    const settled = !!(card.whole && annotations[card.whole.id]?.status);
    const decision = settled ? undefined : annotations[edit.id];
    const status = decision?.status;
    const wording =
      status === "accept" ? chosenVersion(edit, decision)?.text : "";
    const { before, after } = neighbors(card, edit, annotations);
    const place = editPlace(edit) || "Show in document";
    const decide = (choice: Choices[string]) => {
      onDecide(card, { [edit.id]: choice });
      const next = [...cuts.slice(index + 1), ...cuts.slice(0, index)].find(
        isOpen,
      );
      focusCard(cutId((next ?? cut).edit.id), true);
    };
    return (
      <article
        key={edit.id}
        id={cutId(edit.id)}
        tabIndex={-1}
        data-reading-card
        data-decided={!isOpen(cut) || undefined}
        className="edit-card paragraph-card is-cut"
        aria-label={`Edit ${card.number}, ${edit.kind}`}
      >
        <FindingHeader
          position={`Edit ${card.number}`}
          topic={edit.kind}
          actions={
            onOpen ? (
              <button
                type="button"
                className="edit-place"
                onClick={() =>
                  onOpen({ page: edit.page, quote: edit.original }, card.number)
                }
              >
                {place}
              </button>
            ) : (
              <span>{place}</span>
            )
          }
        />
        <blockquote className="edit-passage ui-diff">
          {before && (
            <span className="cut-beside">
              <InlineMathText text={before} verbatim />{" "}
            </span>
          )}
          {wording ? (
            <InlineMathText text={wording} verbatim />
          ) : status === "accept" ? (
            <del>
              <InlineMathText text={edit.original} verbatim />
            </del>
          ) : (
            <Pieces
              pieces={paragraphPieces(
                {
                  paragraph: {
                    ...card.paragraph,
                    text: edit.original,
                    quote: "",
                  },
                  sentences: [edit],
                },
                {},
              )}
            />
          )}
          {after && (
            <span className="cut-beside">
              {" "}
              <InlineMathText text={after} verbatim />
            </span>
          )}
        </blockquote>
        <p className="edit-reason">
          <InlineMathText text={edit.reason} />
        </p>
        <div className="edit-actions">
          {settled ? (
            <span className="card-decision">
              {decisionName(card, annotations)}
            </span>
          ) : status ? (
            <>
              <span className="card-decision">
                {sentenceDecision(edit, decision)}
              </span>
              <Button
                size="sm"
                variant="quiet"
                disabled={!ready}
                onClick={() => {
                  onDecide(card, { [edit.id]: { status: "" } });
                  focusCard(cutId(edit.id));
                }}
              >
                Change
              </Button>
            </>
          ) : (
            <>
              <Button
                size="sm"
                data-choice
                disabled={!ready}
                onClick={() =>
                  decide({
                    status: "accept",
                    version: cutVersion(edit)?.id,
                  })
                }
              >
                Cut
              </Button>
              <Button
                size="sm"
                disabled={!ready}
                onClick={() => decide({ status: "reject" })}
              >
                Keep
              </Button>
            </>
          )}
        </div>
      </article>
    );
  });
});
