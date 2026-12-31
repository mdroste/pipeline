// The contents of a reading: its sections, how many of each one's paragraphs
// are decided, and the count for the paper.
import type { ReactNode } from "react";
import {
  isRewriting,
  sectionNote,
  undecidedCards,
  type Decisions,
  type ReadingSection,
} from "../../lib/reading";
import ContentsPane from "./ContentsPane";

function count(section: ReadingSection, decisions: Decisions): string {
  const total = section.cards.length;
  if (isRewriting(section, decisions)) return "Rewriting";
  return total
    ? `${total - undecidedCards(section, decisions).length} of ${total}`
    : "";
}

function Entry({
  current,
  onClick,
  count,
  children,
}: {
  current: boolean;
  onClick: () => void;
  count?: ReactNode;
  children: ReactNode;
}) {
  return (
    <li>
      <button
        type="button"
        className="toc-link reading-entry"
        aria-current={current ? "location" : undefined}
        onClick={onClick}
      >
        <span>{children}</span>{" "}
        {count !== "" && count !== undefined && <span>{count}</span>}
      </button>
    </li>
  );
}

export default function ReadingContents({
  sections,
  decisions,
  progress,
  cuts,
  repeats,
  active,
  compact,
  open,
  setOpen,
  onSection,
  onCuts,
  onRepeats,
}: {
  /** In the order the view shows them. */
  sections: readonly ReadingSection[];
  decisions: Decisions;
  progress: { decided: number; total: number };
  /** The sentences that can still go; null where there is no list of them. */
  cuts: number | null;
  repeats: boolean;
  /** The note of the section on screen, or "cuts" or "repeats". */
  active: string;
  compact: boolean;
  open: boolean;
  setOpen: (open: boolean) => void;
  onSection: (section: ReadingSection) => void;
  onCuts: () => void;
  onRepeats: () => void;
}) {
  return (
    <ContentsPane
      compact={compact}
      open={open}
      setOpen={setOpen}
      summary={
        progress.total > 0
          ? `${progress.decided} of ${progress.total} decided`
          : undefined
      }
    >
      <ul className="space-y-0.5">
        {cuts !== null && (
          <Entry current={active === "cuts"} count={cuts} onClick={onCuts}>
            Cuts
          </Entry>
        )}
        {sections.map((section) => (
          <Entry
            key={section.name}
            current={active === sectionNote(section)}
            count={count(section, decisions)}
            onClick={() => onSection(section)}
          >
            {section.name}
          </Entry>
        ))}
        {repeats && (
          <Entry current={active === "repeats"} onClick={onRepeats}>
            Repeated sentences
          </Entry>
        )}
      </ul>
    </ContentsPane>
  );
}
