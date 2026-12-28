import type { ReviewLaunchSummary } from "../../hooks/app/useReviewLaunch";
import RunPreview from "../RunPreview";
import ReviewWorkflowSteps from "./ReviewWorkflowSteps";
import Sheet from "../../ui/Sheet";
import Spinner from "../../ui/Spinner";
import Notice from "../../ui/Notice";
import Button from "../../ui/Button";

/** Review details: the side sheet behind New review's "Details". With a
 *  prepared plan it lists what will run, what each step reads, the providers
 *  and the estimate, and offers the start; before that it shows the workflow's
 *  steps and what is still needed. */
export default function ReviewDetailsSheet({
  summary,
  designName,
  reason,
  queued,
  busy,
  error,
  refreshKey,
  inputMode,
  hasInput,
  onConfigure,
}: {
  summary: ReviewLaunchSummary;
  designName: string | null;
  reason: string | null;
  queued: boolean;
  busy: boolean;
  error?: string | null;
  refreshKey: number;
  inputMode: string;
  hasInput: boolean;
  onConfigure: (stageId?: string) => void;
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
          designName={designName ?? undefined}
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
              A connection this review needs isn't ready.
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
              Couldn't estimate this review. {estimate.message}
            </Notice>
          ) : (
            <p className="text-ui-label text-ink-muted">
              {reason ??
                "The estimate and what will be sent appear here once the review is prepared. Start review prepares it and asks you to confirm."}
            </p>
          )}
          {designName && (
            <p className="text-ui-label">
              <span className="text-ink-muted">Workflow · </span>
              {designName}
            </p>
          )}
          <ReviewWorkflowSteps
            refreshKey={refreshKey}
            inputMode={inputMode}
            hasInput={hasInput}
            disabled={busy}
            onConfigure={onConfigure}
          />
        </div>
      )}
    </Sheet>
  );
}
