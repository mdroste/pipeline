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
import IconButton from "../../ui/IconButton";
import { Icon } from "../../ui/icons";
import ResizeHandle from "../ResizeHandle";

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
  width,
  setWidth,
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
  width: number;
  setWidth: (width: number) => void;
  onSection: (section: ReadingSection) => void;
  onCuts: () => void;
  onRepeats: () => void;
}) {
  return (
    <>
      {compact && (
        <button
          type="button"
          aria-expanded={open}
          onClick={() => setOpen(!open)}
          className="reader-contents-toggle"
        >
          Edits <span aria-hidden="true">{open ? "−" : "+"}</span>
        </button>
      )}
      {!compact && !open && (
        <IconButton
          size="sm"
          label="Show contents"
          className="absolute left-2 top-2 z-10"
          onClick={() => setOpen(true)}
        >
          <Icon name="chevron-right" className="h-3.5 w-3.5" />
        </IconButton>
      )}
      {open && (
        <nav
          aria-label="Table of contents"
          className={`toc-nav relative ${compact ? "toc-compact" : ""}`}
          style={{ width: compact ? "100%" : width }}
        >
          <div className="mb-4 flex items-center justify-between gap-2">
            <h4 className="text-ui-label font-semibold text-ink">Edits</h4>
            {progress.total > 0 && (
              <span className="ml-auto text-ui-meta tabular-nums text-ink-muted">
                {progress.decided} of {progress.total} decided
              </span>
            )}
            {!compact && (
              <IconButton
                size="sm"
                label="Hide contents"
                onClick={() => setOpen(false)}
              >
                <Icon name="chevron-left" className="h-3.5 w-3.5" />
              </IconButton>
            )}
          </div>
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
          {!compact && (
            <ResizeHandle
              minRemaining={420}
              currentWidth={width}
              defaultWidth={240}
              label="Resize table of contents"
              min={184}
              max={360}
              onResize={setWidth}
            />
          )}
        </nav>
      )}
    </>
  );
}
