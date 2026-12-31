import type { ReviewLaunchSummary } from "../../hooks/app/useReviewLaunch";
import type { ReactNode } from "react";
import Button from "../../ui/Button";
import { Icon } from "../../ui/icons";
import { batchHeadline, estimateHeadline, planLimits } from "./estimateSummary";

interface Props {
  workflowName: string | null;
  summary?: ReviewLaunchSummary;
  /** Why Start review is unavailable, or null. */
  reason: string | null;
  /** Moves focus to the field the reason names. */
  onReason?: () => void;
  /** Documents chosen for a batch; 0 for one document; null for a folder. */
  batchCount: number | null;
  /** The workflow asks for review options before it starts. */
  needsOptions: boolean;
  runActivity?: { running: number; queued: number; limit: number };
  /** A start is being prepared or queued. */
  busy: boolean;
  onStart: () => void;
  onDetails: () => void;
  /** The price and where the text goes, for a workflow that uses a paid
   *  service instead of a model. */
  service?: { headline: string | null; details: string[] };
  /** A line above the reason, such as an earlier result to open. */
  notice?: ReactNode;
}

/** New review's sticky summary: what this review will use, with Details and
 *  the one Start action. The estimate comes from a plan prepared quietly for
 *  the current draft; a batch or a workflow with review options is prepared
 *  when Start is clicked, and Review details then confirms it. */
export default function ReviewSummaryBar({
  workflowName,
  summary,
  reason,
  onReason,
  batchCount,
  needsOptions,
  runActivity,
  busy,
  onStart,
  onDetails,
  service,
  notice,
}: Props) {
  const prepared = summary?.prepared ?? null;
  const attachmentCount = prepared?.snapshot.attachments?.length ?? 0;
  const estimate = summary?.estimate ?? null;
  const batch = batchCount !== 0;
  const plans = prepared
    ? (prepared.batchDocuments?.map((document) => document.plan) ?? [
        prepared.plan,
      ])
    : [];
  const slotsFull =
    !!runActivity &&
    runActivity.running + runActivity.queued >= runActivity.limit;
  const headline = service
    ? service.headline
    : prepared
      ? prepared.batchDocuments
        ? batchHeadline(plans)
        : prepared.plan.usageEstimate
          ? estimateHeadline(
              prepared.plan.usageEstimate,
              prepared.plan.modelRoster,
            )
          : "Usage estimate unavailable"
      : estimate?.status === "blocked"
        ? "A connection needs attention."
        : estimate?.status === "failed"
          ? "Couldn’t estimate this review."
          : estimate?.status === "preparing" ||
              (summary?.estimateKey && !reason)
            ? "Estimating use…"
            : batch && !reason
              ? `${batchCount ? `${batchCount} documents` : "Several documents"}, each reviewed separately`
              : needsOptions && !reason
                ? "Asks for review options before it starts"
                : null;
  const limits = plans.length ? planLimits(plans[0]) : null;
  // Only what departs from the usual review: Review details has the rest.
  const details = service
    ? service.details
    : [
        limits && `Limits: ${limits}`,
        attachmentCount > 0 &&
          `Estimate excludes ${attachmentCount} optional ${attachmentCount === 1 ? "document" : "documents"}`,
      ].filter(Boolean);
  const reasons = summary?.confirmReasons ?? [];
  const startLabel = busy
    ? prepared
      ? batch || slotsFull
        ? "Adding…"
        : "Starting…"
      : "Preparing…"
    : batch
      ? batchCount
        ? `Add ${batchCount} reviews to queue`
        : "Add to queue"
      : slotsFull
        ? "Add to queue"
        : "Start review";
  const active = runActivity ? runActivity.running + runActivity.queued : 0;
  return (
    <section className="review-summary-bar" aria-label="This review">
      <div className="review-summary-inner">
        <div className="review-summary-text">
          <p className="review-summary-headline">
            {workflowName ?? "Workflow"}
            {headline && <> · {headline}</>}
          </p>
          {details.length > 0 && (
            <p className="text-ui-meta text-ink-muted">{details.join(" · ")}</p>
          )}
          {notice}
          {reason ? (
            <p
              id="review-start-reason"
              role="status"
              className="text-ui-meta text-ink-muted"
            >
              {onReason ? (
                <button
                  type="button"
                  className="review-summary-reason"
                  onClick={onReason}
                >
                  {reason}
                </button>
              ) : (
                reason
              )}
            </p>
          ) : estimate?.status === "blocked" ? (
            <p role="status" className="text-ui-meta text-ink-muted">
              <button
                type="button"
                className="review-summary-reason"
                onClick={summary?.onShowReadiness}
              >
                Check connections
              </button>
            </p>
          ) : estimate?.status === "failed" ? (
            <p role="status" className="text-ui-meta text-ink-muted">
              {estimate.message}{" "}
              <button
                type="button"
                className="review-summary-reason"
                onClick={summary?.onEstimate}
              >
                Retry
              </button>
            </p>
          ) : reasons.length > 0 ? (
            <p role="status" className="text-ui-meta text-warning">
              {reasons.length === 1
                ? reasons[0]
                : `${reasons.length} things to check before starting.`}
            </p>
          ) : (
            <p role="status" className="text-ui-meta text-ink-muted">
              {active > 0
                ? `${runActivity!.running} running · ${runActivity!.queued} queued · ${
                    slotsFull
                      ? "this review joins the queue."
                      : "this review starts now."
                  }`
                : batch
                  ? "Each document becomes its own review in the sidebar."
                  : "Nothing is sent until you start the review."}
            </p>
          )}
        </div>
        <div className="review-summary-actions">
          <Button onClick={onDetails} data-review-tour="preview">
            Details
          </Button>
          <Button
            variant="primary"
            onClick={onStart}
            data-review-tour="start"
            disabled={!!reason || busy}
            aria-describedby={reason ? "review-start-reason" : undefined}
            className="review-start-button"
          >
            {startLabel}
            {!busy && <Icon size="md" name="arrow" />}
          </Button>
        </div>
      </div>
    </section>
  );
}
