// One section of a reading: its cards, or, when the author said they'll rewrite
// it themselves, the facts its new text has to keep.
import { Fragment, type ReactNode } from "react";
import { copyText } from "../../lib/clipboard";
import {
  isRewriting,
  type ReadingCard,
  type ReadingSection,
} from "../../lib/reading";
import Button from "../../ui/Button";
import { Icon } from "../../ui/icons";
import type { Annotations } from "../report-workspace/findingNotes";
import { InlineMathText } from "./CompactMarkdown";
import type { OpenPassage } from "./EditsReader";

const placeOf = ({ number, paragraph }: ReadingCard) =>
  paragraph.page ? `p. ${paragraph.page}` : `Edit ${number}`;

function Facts({
  section,
  onOpen,
}: {
  section: ReadingSection;
  onOpen?: OpenPassage;
}) {
  const rows = section.cards.filter((card) => card.whole?.keep?.length);
  if (!rows.length)
    return (
      <p className="reading-rest">
        It has no numbers, citations, or formulas to keep.
      </p>
    );
  return (
    <>
      <table className="reading-facts" aria-label="Keep">
        <tbody>
          {rows.map((card) => (
            <tr key={card.number}>
              <th scope="row">
                {onOpen ? (
                  <button
                    type="button"
                    className="edit-place"
                    onClick={() =>
                      onOpen(
                        {
                          page: card.paragraph.page,
                          quote: card.paragraph.text,
                        },
                        card.number,
                      )
                    }
                  >
                    {placeOf(card)}
                  </button>
                ) : (
                  placeOf(card)
                )}
              </th>
              <td>
                {card.whole!.keep!.map((item, index) => (
                  <Fragment key={item}>
                    {index > 0 && " · "}
                    <InlineMathText text={item} verbatim />
                  </Fragment>
                ))}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      <Button
        size="sm"
        variant="quiet"
        onClick={() =>
          void copyText(
            rows
              .map(
                (card) => `${placeOf(card)}: ${card.whole!.keep!.join("; ")}`,
              )
              .join("\n"),
            "list",
          )
        }
      >
        Copy list
      </Button>
    </>
  );
}

export default function ReadingSectionCards({
  section,
  headingId,
  annotations,
  ready,
  open,
  onToggle,
  onRewrite,
  onOpen,
  children,
}: {
  section: ReadingSection;
  headingId: string;
  annotations: Annotations;
  ready: boolean;
  open: boolean;
  /** For the section that can be closed. */
  onToggle?: () => void;
  onRewrite: (rewriting: boolean) => void;
  onOpen?: OpenPassage;
  children: ReactNode;
}) {
  const rewriting = isRewriting(section, annotations);
  return (
    <section aria-labelledby={headingId} className="reading-section">
      <div className="reading-heading">
        <h2 id={headingId} data-reading-section tabIndex={-1}>
          {onToggle ? (
            <button type="button" aria-expanded={open} onClick={onToggle}>
              <Icon name="chevron-right" size="sm" />
              {section.name}
            </button>
          ) : (
            section.name
          )}
        </h2>
        {open && (
          <Button
            size="sm"
            variant="quiet"
            disabled={!ready}
            onClick={() => onRewrite(!rewriting)}
          >
            {rewriting ? "Show its edits" : "I’ll rewrite this section"}
          </Button>
        )}
      </div>
      {open &&
        (rewriting ? <Facts section={section} onOpen={onOpen} /> : children)}
    </section>
  );
}
