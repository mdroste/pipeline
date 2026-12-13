import {
  createContext,
  useContext,
  useEffect,
  useRef,
  type ReactNode,
} from "react";
import type { Issue, IssueEvidence } from "../../lib/issues";
import {
  plainHeadingText,
  type ReportNavigationEntry,
} from "../../lib/reportNavigation";
import type { FindingSet } from "../../lib/reviewTypes";
import { Icon } from "../../ui/icons";
import IconButton from "../../ui/IconButton";
import { FindingEvidence } from "./FindingEvidence";
import { InlineMathText } from "./CompactMarkdown";
import "./reviewReader.css";

export interface ReviewReaderData {
  findings: FindingSet;
  issues: Issue[];
  onOpenEvidence?: (evidence: IssueEvidence) => void;
  pagesUnavailable: boolean;
}

type Entry = Extract<ReportNavigationEntry, { kind: "issue" }>;
export interface ReaderFinding {
  entry: Entry;
  issue: Issue;
  topic?: string;
  shortTitle?: string;
  previous?: string;
  next?: string;
}

// The original renderer numbered by category, even when the findings array
// was ranked. Preserve those citations. Never attach evidence on number alone.
export function buildReaderIndex(
  review: ReviewReaderData | undefined,
  entries: Entry[],
  prefix: string,
) {
  const index = new Map<string, ReaderFinding>();
  if (!review || !entries.length) return index;
  const { findings, issues } = review;
  const paper = findings.paper_review;
  const groups = new Map<string, Issue[]>();
  for (const issue of issues) {
    const key = issue.section.trim() || "Findings";
    if (!groups.has(key)) groups.set(key, []);
    groups.get(key)!.push(issue);
  }
  const ordered = paper ? issues : Array.from(groups.values()).flat();
  const labels = new Map(paper?.topics?.map((row) => [row.finding_id, row]));
  const complete =
    paper?.topics?.length === issues.length &&
    labels.size === issues.length &&
    issues.every((i) => labels.has(i.id));
  for (const entry of entries) {
    const issue = ordered[Number(entry.number) - 1];
    if (!issue || plainHeadingText(issue.title) !== entry.text) continue;
    const row = complete ? labels.get(issue.id) : undefined;
    index.set(prefix + entry.id, {
      entry,
      issue,
      topic: row?.topic,
      shortTitle: row?.short_title,
    });
  }
  const linked = Array.from(index.values());
  linked.forEach((item, i) => {
    if (i) item.previous = prefix + linked[i - 1].entry.id;
    if (i + 1 < linked.length) item.next = prefix + linked[i + 1].entry.id;
  });
  return index;
}

export const ReviewContext = createContext<{
  index: Map<string, ReaderFinding>;
  total: number;
  selected?: ReaderFinding;
  show: (item: ReaderFinding, trigger: HTMLButtonElement) => void;
} | null>(null);

export function FindingHeading({
  id,
  number,
  children,
  ...props
}: {
  id?: string;
  number: string;
  children: ReactNode;
}) {
  const reader = useContext(ReviewContext);
  const item = id && reader?.index.get(id);
  if (!item || !reader)
    return (
      <div {...props} id={id} className="comment-header">
        <span className="comment-num">{number}</span>
        <span className="comment-title">{children}</span>
      </div>
    );
  const count = item.issue.evidence?.length ?? 0;
  return (
    <div {...props} id={id} className="reader-finding">
      <div className="reader-meta">
        <span className="reader-position">
          Finding {number} of {reader.total}
        </span>
        {item.topic && <span className="reader-topic">{item.topic}</span>}
        <div className="reader-actions">
          {(count > 0 || !!item.issue.sources?.length) && (
            <button
              type="button"
              aria-expanded={reader.selected === item}
              onClick={(e) => reader.show(item, e.currentTarget)}
            >
              <Icon name="notes" className="h-3.5 w-3.5" />
              {count ? `Evidence ${count}` : "Reviewers"}
            </button>
          )}
          {item.previous && (
            <a
              href={"#" + item.previous}
              aria-label="Previous finding"
              title="Previous finding"
            >
              <Icon name="chevron-left" className="h-4 w-4" />
            </a>
          )}
          {item.next && (
            <a
              href={"#" + item.next}
              aria-label="Next finding"
              title="Next finding"
            >
              <Icon name="chevron-right" className="h-4 w-4" />
            </a>
          )}
        </div>
      </div>
      <div className="reader-title" role="heading" aria-level={3}>
        {children}
      </div>
    </div>
  );
}

export function EvidencePanel({
  item,
  review,
  close,
}: {
  item: ReaderFinding;
  review: ReviewReaderData;
  close: () => void;
}) {
  const pane = useRef<HTMLElement>(null);
  const { issue, entry } = item;
  useEffect(() => {
    pane.current?.focus({ preventScroll: true });
  }, []);
  return (
    <aside
      className="reader-evidence"
      aria-label={`Evidence for finding ${entry.number}`}
      ref={pane}
      tabIndex={-1}
      onKeyDown={(e) => {
        if (e.key === "Escape") {
          e.stopPropagation();
          close();
        }
      }}
    >
      <div className="reader-evidence-bar">
        <h3>
          {issue.evidence?.length ? "Evidence" : "Reviewers"} · #{entry.number}
        </h3>
        <IconButton label="Close evidence" onClick={close}>
          <Icon name="close" className="h-4 w-4" />
        </IconButton>
      </div>
      <div key={issue.id} className="overflow-auto px-5 pb-6">
        <div className="mb-5 font-medium">
          <InlineMathText text={issue.title} />
        </div>
        <FindingEvidence
          issue={issue}
          onOpenEvidence={review.onOpenEvidence}
          pagesUnavailable={review.pagesUnavailable}
          panel
        />
        {!!issue.sources?.length && (
          <div className="mt-6">
            <h4 className="mb-2 font-semibold">Contributing reviewers</h4>
            <ul className="space-y-1 text-ui-label">
              {issue.sources.map((source, i) => (
                <li key={i}>{source}</li>
              ))}
            </ul>
          </div>
        )}
      </div>
    </aside>
  );
}
