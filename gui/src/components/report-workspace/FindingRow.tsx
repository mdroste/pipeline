// One finding in the Findings list: a quiet row with its report number,
// severity and title, and a muted line with its section, first page,
// revision status, quote check and note. Beside the detail pane a row selects
// its finding; on a narrow report it opens the finding in place.
import { memo, type KeyboardEvent, type MouseEvent } from "react";
import type { Issue, IssueEvidence } from "../../lib/issues";
import { keepsNativeMenu } from "../../lib/nativeContextMenu";
import { Icon } from "../../ui/icons";
import { InlineMathText } from "../report-viewer/CompactMarkdown";
import SeverityLabel from "../report-viewer/SeverityLabel";
import FindingDetail from "./FindingDetail";
import type { Annotation } from "./findingNotes";
import { QUOTE_CHECK_LABELS, type QuoteCheck } from "./quoteStatus";
import "./findings.css";

export type { Annotation, Annotations } from "./findingNotes";
export { previousDecision } from "./findingNotes";

interface FindingRowProps {
  issue: Issue;
  /** The finding's number in the report, shown as "#7". */
  number: number;
  total: number;
  annotation: Annotation | undefined;
  /** Opened in place, on a narrow report. */
  isOpen: boolean;
  /** Shown in the detail pane beside the list. */
  isSelected: boolean;
  /** Beside a detail pane, a row selects rather than opens. */
  split: boolean;
  /** The finding a link opened this view at. */
  isCurrent: boolean;
  annotationsLoaded: boolean;
  /** When notes were last saved; only an open row needs it. */
  savedAt: Date | null;
  pagesUnavailable: boolean;
  /** "On revision list" and the like, in a project. */
  revisionStatus?: string;
  quote: QuoteCheck | null;
  onOpenEvidence:
    ((evidence: IssueEvidence, issue?: Issue) => void) | undefined;
  onNote: (id: string, note: string) => void;
  onToggle: (id: string) => void;
  onFocusRow: (id: string) => void;
  onContextMenu: (issue: Issue) => (event: MouseEvent<HTMLElement>) => void;
  onMenuKey: (issue: Issue, event: KeyboardEvent<HTMLElement>) => boolean;
}

const QUOTE_TONES: Partial<Record<QuoteCheck, string>> = {
  partial: "text-warning",
  not_found: "text-danger",
};

/** Memoized so typing a note re-renders only its own row: each prop is this
 *  row's data or a callback that keeps its identity. */
const FindingRow = memo(function FindingRow({
  issue,
  number,
  total,
  annotation,
  isOpen,
  isSelected,
  split,
  isCurrent,
  annotationsLoaded,
  savedAt,
  pagesUnavailable,
  revisionStatus,
  quote,
  onOpenEvidence,
  onNote,
  onToggle,
  onFocusRow,
  onContextMenu,
  onMenuKey,
}: FindingRowProps) {
  const page = issue.evidence?.find((item) => item.page)?.page;
  const quoteProblem = quote && QUOTE_TONES[quote] ? quote : null;
  const meta = [
    issue.section ? (
      <InlineMathText key="section" text={issue.section} />
    ) : null,
    page ? `p. ${page}` : null,
    revisionStatus ?? null,
  ].filter(Boolean);
  return (
    <div
      data-review-issue={issue.id}
      data-selected={split && isSelected ? "true" : undefined}
      tabIndex={-1}
      onFocus={() => onFocusRow(issue.id)}
      onContextMenu={onContextMenu(issue)}
      onKeyDown={(event) => {
        // The note field keeps the platform's own menu key.
        if (!keepsNativeMenu(event.target, null)) onMenuKey(issue, event);
      }}
      aria-current={isCurrent ? "location" : undefined}
      className="finding-row"
    >
      <div
        className="finding-row-line"
        onClick={(event) => {
          // The whole row answers a click; the title button handles its own.
          if (!(event.target as Element).closest("button")) onToggle(issue.id);
        }}
      >
        <span className="finding-row-number">#{number}</span>
        <span className="finding-row-severity">
          <SeverityLabel severity={issue.severity} />
        </span>
        <button
          type="button"
          data-finding-toggle
          onClick={() => onToggle(issue.id)}
          aria-expanded={split ? undefined : isOpen}
          aria-current={split && isSelected ? "true" : undefined}
          className="finding-row-toggle group"
        >
          <span className="flex items-start gap-1.5">
            <span className="finding-row-title min-w-0 flex-1">
              <InlineMathText text={issue.title} />
            </span>
            {!split && (
              <Icon
                name="chevron-down"
                className={`mt-1 h-3.5 w-3.5 shrink-0 text-ink-muted transition-transform ${isOpen ? "rotate-180" : ""}`}
              />
            )}
          </span>
          {(meta.length > 0 || quoteProblem || annotation?.note) && (
            <span className="finding-row-meta">
              {meta.map((part, index) => (
                <span key={index}>
                  {index > 0 && " · "}
                  {part}
                </span>
              ))}
              {quoteProblem && (
                <span className={QUOTE_TONES[quoteProblem]}>
                  {meta.length > 0 && (
                    <span className="text-ink-muted"> · </span>
                  )}
                  {QUOTE_CHECK_LABELS[quoteProblem]}
                </span>
              )}
              {annotation?.note?.trim() && (
                <span>
                  {(meta.length > 0 || quoteProblem) && " · "}
                  Note
                </span>
              )}
            </span>
          )}
        </button>
      </div>
      {isOpen && !split && (
        <div className="finding-row-detail">
          <FindingDetail
            issue={issue}
            number={number}
            total={total}
            annotation={annotation}
            annotationsLoaded={annotationsLoaded}
            savedAt={savedAt}
            pagesUnavailable={pagesUnavailable}
            onOpenEvidence={onOpenEvidence}
            onNote={onNote}
            showHeader={false}
          />
        </div>
      )}
    </div>
  );
});

export default FindingRow;
