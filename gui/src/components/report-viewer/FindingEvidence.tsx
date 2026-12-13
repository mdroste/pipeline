import type { Issue, IssueEvidence } from "../../lib/issues";
import { doiUrl } from "../../lib/issues";
import SafeMarkdownLink from "../SafeMarkdownLink";
import { EvidenceVerificationBadge } from "../report-workspace/EvidenceVerificationBadge";
import { InlineMathText } from "./CompactMarkdown";

/** The label on an evidence chip: its page, file and lines, or what it is. */
export function evidenceLabel(evidence: IssueEvidence, index: number): string {
  const lineLabel = evidence.lineStart
    ? `:${evidence.lineStart}${evidence.lineEnd && evidence.lineEnd !== evidence.lineStart ? `–${evidence.lineEnd}` : ""}`
    : "";
  return evidence.page
    ? `Page ${evidence.page}`
    : evidence.sourcePath
      ? `${evidence.sourcePath}${lineLabel}`
      : evidence.artifactPath
        ? `${evidence.artifactPath}${lineLabel}`
        : evidence.description ||
          evidence.assetId ||
          evidence.nodeId ||
          (lineLabel ? `Line ${lineLabel.slice(1)}` : `Source ${index + 1}`);
}

/** Whether an evidence chip opens something: a page the run saved, or a file. */
export function opensEvidence(
  evidence: IssueEvidence,
  onOpenEvidence: ((evidence: IssueEvidence) => void) | undefined,
  pagesUnavailable: boolean,
): boolean {
  return (
    !!onOpenEvidence &&
    ((!!evidence.page && !pagesUnavailable) || !!evidence.artifactPath)
  );
}

export function FindingEvidence({
  issue,
  onOpenEvidence,
  pagesUnavailable,
  panel = false,
}: {
  issue: Issue;
  onOpenEvidence?: (evidence: IssueEvidence) => void;
  pagesUnavailable: boolean;
  panel?: boolean;
}) {
  return (
    issue.evidence &&
    issue.evidence.length > 0 && (
      <div
        className={
          panel
            ? "reader-citations"
            : "mt-3 rounded-lg border border-gray-200 bg-gray-50 p-3 dark:border-gray-800 dark:bg-gray-900/70"
        }
      >
        {!panel && (
          <p className="text-ui-meta font-semibold uppercase tracking-[0.1em] text-gray-500 dark:text-gray-400">
            Evidence
          </p>
        )}
        <div className="mt-2 space-y-2">
          {issue.evidence.map((evidence, evidenceIndex) => {
            const canOpen = opensEvidence(
              evidence,
              onOpenEvidence,
              pagesUnavailable,
            );
            const label = evidenceLabel(evidence, evidenceIndex);
            const location = (
              <span
                className={`inline-flex rounded-md border px-2 py-1 text-ui-meta font-medium ${
                  canOpen
                    ? "border-gray-300 bg-white text-gray-700 hover:border-gray-400 hover:text-gray-950 dark:border-gray-700 dark:bg-gray-800 dark:text-gray-300 dark:hover:text-white"
                    : "border-gray-200 text-gray-500 dark:border-gray-800 dark:text-gray-400"
                }`}
              >
                {label}
              </span>
            );
            return (
              <div
                key={`${evidence.page ?? ""}-${evidence.sourcePath ?? ""}-${evidence.nodeId ?? ""}-${evidenceIndex}`}
                className="text-xs text-gray-600 dark:text-gray-400"
              >
                <div className="flex flex-wrap items-center gap-2">
                  {canOpen && onOpenEvidence ? (
                    <button
                      type="button"
                      aria-label={`View ${label} evidence`}
                      onClick={() => onOpenEvidence(evidence)}
                    >
                      {location}
                    </button>
                  ) : (
                    location
                  )}
                  <EvidenceVerificationBadge
                    status={evidence.verificationStatus}
                  />
                  {evidence.description && evidence.description !== label && (
                    <span>
                      <InlineMathText text={evidence.description} />
                    </span>
                  )}
                  {evidence.nodeId && (
                    <span className="font-mono text-ui-meta text-gray-400">
                      {evidence.nodeId}
                    </span>
                  )}
                </div>
                {(evidence.url ||
                  evidence.doi ||
                  evidence.publisher ||
                  evidence.accessedAt) && (
                  <p className="mt-1 flex flex-wrap gap-x-2 break-all text-ui-meta">
                    {evidence.url && (
                      <SafeMarkdownLink
                        href={evidence.url}
                        className="underline underline-offset-2"
                      >
                        {evidence.url}
                      </SafeMarkdownLink>
                    )}
                    {evidence.doi && (
                      <SafeMarkdownLink
                        href={doiUrl(evidence.doi)}
                        className="underline underline-offset-2"
                      >
                        {doiUrl(evidence.doi)}
                      </SafeMarkdownLink>
                    )}
                    {evidence.publisher && <span>{evidence.publisher}</span>}
                    {evidence.accessedAt && (
                      <span>Accessed {evidence.accessedAt}</span>
                    )}
                  </p>
                )}
                {evidence.quote && (
                  <blockquote className="mt-1.5 border-l-2 border-gray-300 pl-2 text-ui-meta italic text-gray-500 dark:border-gray-700 dark:text-gray-400">
                    <InlineMathText text={evidence.quote} verbatim />
                  </blockquote>
                )}
              </div>
            );
          })}
        </div>
      </div>
    )
  );
}
