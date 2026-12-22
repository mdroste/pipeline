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
import {
  keepsListOrder,
  reportFindingOrder,
} from "../../lib/reportPresentation";
import { Icon } from "../../ui/icons";
import IconButton from "../../ui/IconButton";
import { ReportFindingActions } from "../report-workspace/ReportRevisions";
import { FindingEvidence } from "./FindingEvidence";
import { InlineMathText } from "./CompactMarkdown";
import FindingHeader from "./FindingHeader";
import Tooltip from "../../ui/Tooltip";
import "./reviewReader.css";
import "./revisionPriorities.css";

export interface ReviewReaderData {
  findings: FindingSet;
  issues: Issue[];
  /** Opens a citation; the finding lets Sources offer a way back to it. */
  onOpenEvidence?: (evidence: IssueEvidence, issue?: Issue) => void;
  pagesUnavailable: boolean;
  /** The findings are one part of a report that has its own sections. */
  embedded?: boolean;
}

type Entry = Extract<ReportNavigationEntry, { kind: "issue" }>;
export interface ReaderFinding {
  entry: Entry;
  issue: Issue;
  topic?: string;
  shortTitle?: string;
  priority?: boolean;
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
  const ordered = reportFindingOrder(issues, keepsListOrder(findings));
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
      // Without headings to group them, a finding carries its own category.
      topic: row?.topic ?? (findings.by_importance ? issue.section : undefined),
      shortTitle: row?.short_title,
      priority: paper?.priorities?.includes(issue.id),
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

// Render at the first matched finding, after any report title and warnings.
// Anchors are the reader’s own, including across parts of a long report.
function RevisionPriorities({ index }: { index: Map<string, ReaderFinding> }) {
  const rows = Array.from(index).filter(([, item]) => item.priority);
  if (!rows.length) return null;
  return (
    <nav className="reader-priorities" aria-label="Revision priorities">
      <div className="reader-priorities-title">Revision priorities</div>
      {rows.map(([anchor, item]) => (
        <a key={anchor} href={"#" + anchor}>
          <span className="reader-priorities-number">{item.entry.number}</span>
          <span>
            <InlineMathText text={item.shortTitle || item.issue.title} />
          </span>
          <Icon name="chevron-right" className="h-3.5 w-3.5" />
        </a>
      ))}
    </nav>
  );
}

export function FindingHeading({
  id,
  number,
  printed,
  children,
  ...props
}: {
  id?: string;
  number: string;
  /** What the report itself prints beside the title, if anything. */
  printed?: { severity?: string; topic?: string };
  children: ReactNode;
}) {
  const reader = useContext(ReviewContext);
  const item = id && reader?.index.get(id);
  // Without a matched finding (an older report, or the raw output) the header
  // looks the same, with only what the text itself says.
  if (!item || !reader)
    return (
      <FindingHeader
        {...props}
        id={id}
        position={`Finding ${number}`}
        severity={printed?.severity}
        topic={printed?.topic}
        title={children}
      />
    );
  const count = item.issue.evidence?.length ?? 0;
  return (
    <>
      {number === "1" && item.priority && (
        <RevisionPriorities index={reader.index} />
      )}
      <FindingHeader
        {...props}
        id={id}
        position={`Finding ${number} of ${reader.total}`}
        severity={item.issue.severity}
        topic={item.topic}
        title={children}
        actions={
          <>
            <ReportFindingActions compact id={item.issue.id} />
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
              <Tooltip label="Previous finding">
                <a href={"#" + item.previous} aria-label="Previous finding">
                  <Icon name="chevron-left" className="h-4 w-4" />
                </a>
              </Tooltip>
            )}
            {item.next && (
              <Tooltip label="Next finding">
                <a href={"#" + item.next} aria-label="Next finding">
                  <Icon name="chevron-right" className="h-4 w-4" />
                </a>
              </Tooltip>
            )}
          </>
        }
      />
    </>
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
