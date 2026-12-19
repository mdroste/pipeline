// A finding's citations: where each one points, what Pipeline's quote check
// found, outside links, and the quotation. A citation that opens a page or
// saved file is a link; one that opens nothing is plain muted text.
import type { Issue, IssueEvidence } from "../../lib/issues";
import { doiUrl } from "../../lib/issues";
import Tooltip from "../../ui/Tooltip";
import SafeMarkdownLink from "../SafeMarkdownLink";
import { EvidenceVerificationBadge } from "../report-workspace/EvidenceVerificationBadge";
import { useArtifactLabels } from "./artifactLabels";
import { InlineMathText } from "./CompactMarkdown";
import {
  evidenceIdentifiers,
  evidenceLabel,
  opensEvidence,
} from "./evidenceLabel";

export function FindingEvidence({
  issue,
  onOpenEvidence,
  pagesUnavailable,
  panel = false,
}: {
  issue: Issue;
  onOpenEvidence?: (evidence: IssueEvidence, issue?: Issue) => void;
  pagesUnavailable: boolean;
  panel?: boolean;
}) {
  const labels = useArtifactLabels();
  if (!issue.evidence?.length) return null;
  return (
    <div className={panel ? "reader-citations" : "mt-4"}>
      {!panel && (
        <h4 className="text-ui-label font-semibold text-ink">Evidence</h4>
      )}
      <div className="mt-2 space-y-3">
        {issue.evidence.map((evidence, evidenceIndex) => {
          const canOpen = opensEvidence(
            evidence,
            onOpenEvidence,
            pagesUnavailable,
          );
          const label = evidenceLabel(evidence, evidenceIndex, labels);
          const identifiers = evidenceIdentifiers(evidence);
          const pageMissing =
            !canOpen &&
            !!evidence.page &&
            pagesUnavailable &&
            !evidence.artifactPath;
          return (
            <div
              key={`${evidence.page ?? ""}-${evidence.sourcePath ?? ""}-${evidence.nodeId ?? ""}-${evidenceIndex}`}
              className="text-ui-label text-ink-muted"
            >
              <div className="flex flex-wrap items-baseline gap-x-3 gap-y-1">
                {canOpen && onOpenEvidence ? (
                  <Tooltip
                    label={
                      identifiers
                        ? `Open ${label} · ${identifiers}`
                        : `Open ${label}`
                    }
                  >
                    <button
                      type="button"
                      aria-label={`View ${label} evidence`}
                      onClick={() => onOpenEvidence(evidence, issue)}
                      className="rounded-sm font-medium text-ink underline decoration-line-strong underline-offset-[0.2em] hover:decoration-current"
                    >
                      {label}
                    </button>
                  </Tooltip>
                ) : (
                  <span>
                    <span>{label}</span>
                    {pageMissing && <span> · page image not saved</span>}
                  </span>
                )}
                <EvidenceVerificationBadge
                  status={evidence.verificationStatus}
                />
                {evidence.description && evidence.description !== label && (
                  <span>
                    <InlineMathText text={evidence.description} />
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
                      className="underline decoration-line-strong underline-offset-2 hover:decoration-current"
                    >
                      {evidence.url}
                    </SafeMarkdownLink>
                  )}
                  {evidence.doi && (
                    <SafeMarkdownLink
                      href={doiUrl(evidence.doi)}
                      className="underline decoration-line-strong underline-offset-2 hover:decoration-current"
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
                <blockquote className="mt-1.5 border-l-2 border-line-strong pl-3 text-ink">
                  <InlineMathText text={evidence.quote} verbatim />
                </blockquote>
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
}
