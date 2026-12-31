// The top of a reading's edits: how many paragraphs in each section read as AI
// and are decided, how many of their sentences have an edit, and where to
// start.
import {
  countVerdict,
  isDecided,
  isRewriting,
  sentenceEdits,
  sentencesChecked,
  type Decisions,
  type ReadingSection,
} from "../../lib/reading";
import type { EditReading } from "../../lib/reviewTypes";
import { plural } from "../../lib/format";
import Button from "../../ui/Button";

/** Passages of fewer words aren't judged (`MIN_WORDS` in v3/verdicts.rs). */
const MIN_WORDS = 40;

/** "Sentences checked in 40 of the 177 paragraphs that read as AI. Not judged:
 *  82 passages under 40 words." and what got no answer. */
function leftOut(reading: EditReading): string {
  const short = countVerdict(reading, "short");
  const unread = countVerdict(reading, "unread");
  // Only so many paragraphs go on to the reader of sentences.
  const sentences = sentencesChecked(reading);
  return [
    sentences &&
      sentences.checked < sentences.ai &&
      `Sentences checked in ${sentences.checked} of the ${sentences.ai} paragraphs that read as AI.`,
    short &&
      `Not judged: ${plural(short, "passage")} under ${MIN_WORDS} words.`,
    unread && `Not read: ${plural(unread, "passage")}.`,
  ]
    .filter(Boolean)
    .join(" ");
}

/** "189 of 220 paragraphs read as AI." Those too short or not read don't
 *  count. */
export function readingTotal(reading: EditReading): string {
  const ai = countVerdict(reading, "ai");
  const judged = ai + countVerdict(reading, "clear");
  if (!judged) return "No paragraph could be judged.";
  return `${ai} of ${plural(judged, "paragraph")} ${ai === 1 ? "reads" : "read"} as AI.`;
}

export default function ReadingOverview({
  reading,
  sections,
  decisions,
  cuts,
  start,
  onSection,
  onCuts,
  onStart,
}: {
  reading: EditReading;
  /** In the paper's order. */
  sections: readonly ReadingSection[];
  decisions: Decisions;
  /** How many sentences can go and have no decision. */
  cuts: number;
  /** The first section with something to decide. */
  start?: ReadingSection;
  onSection: (section: ReadingSection) => void;
  onCuts: () => void;
  onStart: (section: ReadingSection) => void;
}) {
  const rest = leftOut(reading);
  return (
    <div className="reading-overview">
      {sections.length > 0 && (
        <table className="ui-table reading-table">
          <thead>
            <tr>
              <th scope="col">Section</th>
              {[
                "Reads as AI",
                "Sentences to edit",
                "No clear signs",
                "Decided",
              ].map((name) => (
                <th key={name} scope="col" className="num">
                  {name}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {sections.map((section) => {
              const { name, ai, clear, cards } = section;
              const go =
                cards.length > 0 ? () => onSection(section) : undefined;
              return (
                <tr key={name} onClick={go} data-link={!!go || undefined}>
                  <th scope="row">
                    {go ? (
                      <button
                        type="button"
                        onClick={(event) => {
                          event.stopPropagation();
                          go();
                        }}
                      >
                        {name}
                      </button>
                    ) : (
                      name
                    )}
                  </th>
                  <td className="num">{ai}</td>
                  <td className="num">{sentenceEdits(section)}</td>
                  <td className="num">{clear}</td>
                  <td className="num">
                    {isRewriting(section, decisions)
                      ? "Rewriting"
                      : cards.filter((card) => isDecided(card, decisions))
                          .length}
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      )}
      {rest && <p className="reading-rest">{rest}</p>}
      {(cuts > 0 || start) && (
        <div className="reading-start">
          <span>Start with</span>
          {cuts > 0 && (
            <Button size="sm" onClick={onCuts}>
              Cuts ({cuts})
            </Button>
          )}
          {start && (
            <Button size="sm" onClick={() => onStart(start)}>
              {start.name}
            </Button>
          )}
        </div>
      )}
    </div>
  );
}
