import type { ReviewLaunchSummary } from "../../hooks/app/useReviewLaunch";
import RunPreview from "../RunPreview";
import ReviewWorkflowSteps from "./ReviewWorkflowSteps";
import { Fact, Facts } from "../../ui/Facts";
import Sheet from "../../ui/Sheet";
import Spinner from "../../ui/Spinner";
import Notice from "../../ui/Notice";
import Button from "../../ui/Button";

/** Review details: the side sheet behind New review's "Details". It lists the
 *  steps and what each reads throughout. A prepared review adds the estimate,
 *  the models and providers, and the start; before that it says what is still
 *  needed. */
export default function ReviewDetailsSheet({
  summary,
  workflowName,
  reason,
  queued,
  busy,
  error,
  refreshKey,
  onConfigure,
  onLimits,
  onPrivacy,
}: {
  summary: ReviewLaunchSummary;
  workflowName: string | null;
  reason: string | null;
  queued: boolean;
  busy: boolean;
  error?: string | null;
  refreshKey: number;
  onConfigure: (stageId?: string) => void;
  onLimits?: () => void;
  onPrivacy: () => void;
}) {
  const prepared = summary.prepared;
  const estimate = summary.estimate;
  return (
    <Sheet
      open={summary.detailsOpen}
      onClose={() => {
        if (!busy) summary.onCloseDetails();
      }}
      title="Review details"
      width={600}
    >
      {prepared ? (
        <RunPreview
          busy={busy}
          error={error}
          workflowName={workflowName ?? undefined}
          authorNote={prepared.snapshot.authorNote}
          matchWriting={
            prepared.snapshot.matchWriting === true &&
            prepared.plan.matchWritingAvailable === true
          }
          onEditAuthorNote={busy ? undefined : summary.onEditAuthorNote}
          extraInputs={prepared.extraInputs}
          attachments={prepared.snapshot.attachments}
          plan={prepared.plan}
          sendsAppendices={
            prepared.parallelOverrides?.pangram?.appendices === true
          }
          config={prepared.config}
          inputPath={prepared.snapshot.paperPath}
          batchCount={prepared.batchDocuments?.length ?? 1}
          batchDocuments={prepared.batchDocuments}
          queued={queued}
          confirmReasons={summary.confirming ? summary.confirmReasons : []}
          onCancel={summary.onCloseDetails}
          onLimits={onLimits}
          onPrivacy={onPrivacy}
          onConfigure={onConfigure}
          onRun={summary.onStartPrepared}
        />
      ) : (
        <div className="space-y-4 px-4 py-4">
          {estimate?.status === "preparing" ||
          (summary.estimateKey && !estimate) ? (
            <Spinner label="Estimating this review…" />
          ) : estimate?.status === "blocked" ? (
            <Notice
              tone="warning"
              action={
                <Button size="sm" onClick={summary.onShowReadiness}>
                  Check connections
                </Button>
              }
            >
              A connection this review needs isn’t ready.
            </Notice>
          ) : estimate?.status === "failed" ? (
            <Notice
              tone="error"
              action={
                <Button size="sm" onClick={summary.onEstimate}>
                  Retry
                </Button>
              }
            >
              Couldn’t estimate this review. {estimate.message}
            </Notice>
          ) : (
            <p className="text-ui-label text-ink-muted">
              {reason ??
                "The estimate and what will be sent appear here once the review is prepared. Start review prepares it and asks you to confirm."}
            </p>
          )}
          {workflowName && (
            <Facts>
              <Fact label="Workflow">{workflowName}</Fact>
            </Facts>
          )}
          <ReviewWorkflowSteps
            refreshKey={refreshKey}
            disabled={busy}
            onConfigure={onConfigure}
          />
          <Button size="sm" variant="link" disabled={busy} onClick={onPrivacy}>
            Data and privacy
          </Button>
        </div>
      )}
    </Sheet>
  );
}
