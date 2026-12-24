// One reviewer's work: its findings to read, or the response as saved.
import { useMemo, useState } from "react";
import type { ArtifactContent } from "../../lib/artifactTypes";
import { renderStructuredMarkdown, specialistCitation } from "../../lib/issues";
import {
  Button,
  Notice,
  PaneToolbar,
  SegmentedControl,
  Select,
} from "../../ui";
import CompactMarkdown from "../report-viewer/CompactMarkdown";
import type { QuoteRequest } from "../report-viewer/quoteHighlight";
import ReportViewer from "../ReportViewer";
import { CodeView } from "./ArtifactPreviews";
import { formatBytes } from "../../lib/format";
import { reviewerVersions, type Reviewer } from "./sources";

const FIELDS = [
  ["in_the_paper", "In the paper"],
  ["problem", "The problem"],
  ["consequence", "Consequence"],
  ["counterevidence", "Strongest qualification"],
  ["arithmetic", "Calculation"],
  ["remaining_check", "Check needed"],
  ["what_would_help", "What would help"],
  ["recommended_action", "What would help"],
] as const;

type Finding = Record<string, unknown> & { title: string; problem: string };
interface Evidence {
  page?: number;
  quote?: string;
}

/** A saved response without the lines Pipeline writes above it. */
export function responseBody(text: string): string {
  const header = /^(?:> |# )[\s\S]{0,2000}?\n---\s*\n/.exec(text);
  return (header ? text.slice(header[0].length) : text).trim();
}

function parse(body: string): Record<string, unknown> | null {
  try {
    const value: unknown = JSON.parse(body);
    return value && typeof value === "object" && !Array.isArray(value)
      ? (value as Record<string, unknown>)
      : null;
  } catch {
    return null;
  }
}

function findingsOf(value: Record<string, unknown> | null): Finding[] | null {
  const findings = value?.findings;
  if (!Array.isArray(findings)) return null;
  const readable = findings.every(
    (finding) =>
      typeof finding?.title === "string" &&
      typeof finding?.problem === "string",
  );
  return readable ? findings : null;
}

function FindingText({
  finding,
  onPage,
}: {
  finding: Finding;
  onPage: (page: number) => void;
}) {
  const markdown = FIELDS.flatMap(([key, label]) => {
    const value = finding[key];
    return typeof value === "string" && value.trim()
      ? [`**${label}:** ${value.trim()}`]
      : [];
  }).join("\n\n");
  const evidence = Array.isArray(finding.evidence) ? finding.evidence : [];
  return (
    <article className="border-b border-line py-5 last:border-b-0">
      <h3 className="mb-2 text-ui-title font-semibold text-ink [&_p]:m-0">
        <CompactMarkdown markdown={finding.title} />
      </h3>
      <div className="report-content !max-w-none !p-0 text-ui-body">
        <CompactMarkdown markdown={markdown} />
      </div>
      {evidence.map((item: Evidence, index) => {
        const page = Number.isInteger(item?.page) ? item.page : undefined;
        const citation = page ? item.quote : specialistCitation(item);
        if (!page && !citation) return null;
        return (
          <blockquote
            key={index}
            className="mt-2 border-l-2 border-line-strong pl-3 text-ui-label text-ink-muted [&_p]:m-0 [&_p]:inline"
          >
            {citation && <CompactMarkdown markdown={citation} />}{" "}
            {page && (
              <Button variant="link" onClick={() => onPage(page)}>
                p. {page}
              </Button>
            )}
          </blockquote>
        );
      })}
    </article>
  );
}

export default function ReviewerView({
  reviewer,
  selected,
  content,
  onSelect,
  onPage,
  highlightQuote,
  onQuoteResult,
}: {
  reviewer: Reviewer;
  selected: string;
  content: ArtifactContent;
  onSelect: (path: string) => void;
  onPage: (page: number) => void;
  /** A cited quotation to mark, where the response is prose. */
  highlightQuote?: QuoteRequest | null;
  onQuoteResult?: (found: boolean) => void;
}) {
  const [raw, setRaw] = useState(false);
  const versions = reviewerVersions(reviewer);
  const text = content.text ?? "";
  const { body, value, findings } = useMemo(() => {
    const body = responseBody(text);
    const value = parse(body);
    return { body, value, findings: findingsOf(value) };
  }, [text]);
  const source = value ? JSON.stringify(value, null, 2) : text;
  return (
    <div className="flex h-full min-h-0 flex-col">
      <PaneToolbar>
        <h2 className="min-w-0 truncate text-ui-body font-semibold text-ink">
          {reviewer.label}
        </h2>
        <span className="flex-1" />
        {versions.length > 1 && (
          <Select
            label="Saved response"
            value={selected}
            options={versions}
            onChange={onSelect}
          />
        )}
        <SegmentedControl
          label="Show the response"
          value={raw ? "raw" : "response"}
          onChange={(next) => setRaw(next === "raw")}
          options={[
            { value: "response", label: "Response" },
            { value: "raw", label: "Raw" },
          ]}
        />
      </PaneToolbar>
      {content.truncated && (
        <Notice tone="warning" className="mx-4 mt-3 shrink-0">
          Large file. Showing the first {formatBytes(1_000_000)} of{" "}
          {formatBytes(content.bytes)}.
        </Notice>
      )}
      <div className="min-h-0 flex-1 overflow-y-auto">
        {raw ? (
          <div className="p-4">
            <CodeView
              text={source}
              relPath={value ? "response.json" : "response.md"}
            />
          </div>
        ) : findings ? (
          <div className="mx-auto max-w-3xl px-6 pb-8">
            {findings.length ? (
              findings.map((finding, index) => (
                <FindingText key={index} finding={finding} onPage={onPage} />
              ))
            ) : (
              <p className="py-6 text-ui-body text-ink-muted">
                No material issues identified.
              </p>
            )}
          </div>
        ) : (
          <ReportViewer
            markdown={(value && renderStructuredMarkdown(body)) ?? body}
            highlightQuote={highlightQuote}
            onQuoteResult={onQuoteResult}
          />
        )}
      </div>
    </div>
  );
}
