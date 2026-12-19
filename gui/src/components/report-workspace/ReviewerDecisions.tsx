import { useState } from "react";
import Checkbox from "../../ui/Checkbox";
import Notice from "../../ui/Notice";
import type { PipelineReport } from "../../lib/reviewTypes";
import { InlineMathText } from "../report-viewer/CompactMarkdown";
import { Icon } from "../../ui/icons";
import "../../ui/fold.css";

const outcomes: Record<string, string> = {
  selected: "Selected",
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
      <Notice tone="warning" className="mt-6">
        Reviewer decisions couldn't be matched to the reviewers' original
        comments. Open Reviewer responses in Sources to read each full response.
      </Notice>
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
    <details className="ui-fold mt-8">
      <summary>
        <Icon name="chevron-right" className="h-3.5 w-3.5" />
        Reviewer comments
        <span className="rounded bg-sunken px-1.5 text-ui-meta font-medium tabular-nums">
          {rows.length}
        </span>
        <span className="font-normal text-ink-muted">
          ·{" "}
          {omitted
            ? `${omitted} outside the final report`
            : "all reflected in the final report"}
        </span>
      </summary>
      <div className="ui-fold-body">
        {omitted > 0 && (
          <Checkbox
            label="Show only comments outside the final report"
            checked={omittedOnly}
            onChange={setOmittedOnly}
            className="text-ui-label"
          />
        )}
        <ul className="divide-y divide-line">
          {rows
            .filter((row) => !omittedOnly || row.omitted)
            .map(({ comment, targets }) => (
              <li
                className="py-4 text-ui-body text-ink"
                key={comment.comment_id}
              >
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
      </div>
    </details>
  );
}
