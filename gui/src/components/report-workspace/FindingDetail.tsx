// A finding's full text in Findings: the shared finding header, the body,
// its evidence and reviewers, the revision decision, and the researcher's
// note. Shown in the detail pane beside the list, or under its row when the
// list is narrow.
import { useLayoutEffect, useRef } from "react";
import type { Issue, IssueEvidence } from "../../lib/issues";
import CompactMarkdown, {
  InlineMathText,
} from "../report-viewer/CompactMarkdown";
import { FindingEvidence } from "../report-viewer/FindingEvidence";
import FindingHeader from "../report-viewer/FindingHeader";
import { previousDecision, type Annotation } from "./findingNotes";
import { ReportFindingActions } from "./ReportRevisions";

/** Grows the note field with its text, up to a limit, then scrolls. */
function useAutoGrow(value: string) {
  const ref = useRef<HTMLTextAreaElement>(null);
  useLayoutEffect(() => {
    const field = ref.current;
    if (!field) return;
    field.style.height = "auto";
    field.style.height = `${Math.min(field.scrollHeight, 240)}px`;
  }, [value]);
  return ref;
}

function savedLabel(savedAt: Date | null): string {
  return savedAt
    ? `Saved ${savedAt.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" })}`
    : "";
}

export default function FindingDetail({
  issue,
  number,
  total,
  annotation,
  annotationsLoaded,
  savedAt,
  pagesUnavailable,
  onOpenEvidence,
  onNote,
  showHeader = true,
}: {
  issue: Issue;
  number: number;
  total: number;
  annotation: Annotation | undefined;
  annotationsLoaded: boolean;
  /** When this report's notes were last saved, shown beside the note. */
  savedAt: Date | null;
  pagesUnavailable: boolean;
  onOpenEvidence?: (evidence: IssueEvidence, issue?: Issue) => void;
  onNote: (id: string, note: string) => void;
  /** Under its row the finding's title is already on screen. */
  showHeader?: boolean;
}) {
  const note = annotation?.note ?? "";
  const field = useAutoGrow(note);
  const previous = previousDecision(annotation);
  return (
    <div className="finding-detail">
      {showHeader && (
        <FindingHeader
          position={`Finding ${number} of ${total}`}
          severity={issue.severity}
          topic={
            issue.section ? <InlineMathText text={issue.section} /> : undefined
          }
          title={<InlineMathText text={issue.title} />}
        />
      )}
      <div className="report-content issue-body !max-w-none !p-0 text-ui-body">
        <CompactMarkdown markdown={issue.body} />
      </div>
      {issue.sources && issue.sources.length > 0 && (
        <p className="mt-3 text-ui-label text-ink-muted">
          <span className="font-semibold text-ink">Reviewers</span>{" "}
          {issue.sources.join(", ")}
        </p>
      )}
      <FindingEvidence
        issue={issue}
        onOpenEvidence={onOpenEvidence}
        pagesUnavailable={pagesUnavailable}
      />
      <ReportFindingActions id={issue.id} />
      {previous && (
        <p className="mt-3 text-ui-label text-ink-muted">
          Previous decision · {previous}
        </p>
      )}
      <div className="mt-4">
        <textarea
          ref={field}
          rows={2}
          aria-label={`Note for finding: ${issue.title}`}
          data-finding-note
          value={note}
          onChange={(event) => onNote(issue.id, event.target.value)}
          disabled={!annotationsLoaded}
          placeholder="Add a note…"
          className="ui-input block min-h-14 w-full resize-none py-1.5 text-ui-label"
        />
        {savedAt && note && (
          <p className="mt-1 text-right text-ui-meta text-ink-muted">
            {savedLabel(savedAt)}
          </p>
        )}
      </div>
    </div>
  );
}
