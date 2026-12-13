import { useState } from "react";
import type { PipelineReport } from "../../lib/reviewTypes";
import { InlineMathText } from "../report-viewer/CompactMarkdown";

const outcomes: Record<string, string> = {
  retained: "Retained",
  revised: "Revised",
  merged_into: "Merged into",
  rejected_false_positive: "Rejected after checking the paper",
  unverified_missing_evidence: "Insufficient evidence",
  deferred_manual_review: "Deferred for manual review",
  excluded: "Excluded",
  deferred: "Deferred",
  overflow: "Beyond the finding limit",
  included: "Included",
};

export default function ReviewerDecisions({
  report,
}: {
  report: PipelineReport;
}) {
  const [omittedOnly, setOmittedOnly] = useState(false);
  const set = report.products?.findings;
  if (!set?.paper_review) return null;
  if (!set.paper_review.comments)
    return (
      <p className="mt-6 text-sm text-warning">
        Reviewer decisions could not be matched to the original comments. Open
        Agent reports in Sources to inspect the saved responses.
      </p>
    );
  const labels = new Map(
    (report.step_outputs ?? []).map((s) => [s.step_id, s.step_label]),
  );
  const ranks = new Map(set.findings.map((f) => [f.id, f.rank]));
  const decisions = new Map(
    report.products?.validation_dispositions?.map((d) => [d.finding_id, d]),
  );
  const rows = set.paper_review.comments.map((comment) => {
    const targets = comment.finding_ids.map((id) => {
      const decision = decisions.get(id);
      const survivor =
        decision?.disposition === "merged_into" ? decision.merged_into : id;
      return { id, decision, rank: survivor && ranks.get(survivor) };
    });
    return { comment, targets, omitted: !targets.some((t) => t.rank) };
  });
  const omitted = rows.filter((r) => r.omitted).length;
  return (
    <details className="mt-6 rounded-xl border border-line px-5 py-4">
      <summary className="cursor-pointer text-sm font-semibold text-ink">
        Reviewer comments ({rows.length})
        <span className="ml-3 font-normal text-ink-muted">
          {omitted} outside the final report
        </span>
      </summary>
      {omitted > 0 && (
        <label className="mt-4 flex items-center gap-2 text-ui-label">
          <input
            type="checkbox"
            checked={omittedOnly}
            onChange={(e) => setOmittedOnly(e.target.checked)}
          />
          Show only comments outside the final report
        </label>
      )}
      <ul className="mt-4 divide-y divide-line">
        {rows
          .filter((row) => !omittedOnly || row.omitted)
          .map(({ comment, targets }) => (
            <li className="py-4 text-sm text-ink" key={comment.comment_id}>
              <div
                className="text-ui-label text-ink-muted"
                title={comment.comment_id}
              >
                {labels.get(comment.reviewer) || comment.reviewer} · Comment{" "}
                {comment.comment_id.split(":").at(-1)}
              </div>
              <div className="mt-1 font-medium">
                <InlineMathText text={comment.title} />
              </div>
              <p className="mt-2 text-ui-label">
                <strong>
                  {comment.disposition === "included"
                    ? "Consolidated"
                    : outcomes[comment.disposition]}
                </strong>{" "}
                · {comment.reason}
              </p>
              {targets.map(({ id, decision, rank }) => (
                <p className="mt-1 text-ui-label" key={id}>
                  <strong>
                    {decision
                      ? outcomes[decision.disposition] || decision.disposition
                      : "Finding"}
                    {rank ? " #" + rank : ""}
                  </strong>
                  {decision && <> · {decision.reason}</>}
                </p>
              ))}
            </li>
          ))}
      </ul>
    </details>
  );
}
