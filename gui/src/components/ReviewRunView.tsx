import PageHeader from "../ui/PageHeader";
import WorkStatus from "../ui/WorkStatus";
import type { ReactNode } from "react";
import ReportIssueLink from "./ReportIssueLink";
import ReviewRunWorkspace from "./review-run/ReviewRunWorkspace";
import { Button, EmptyState, Spinner } from "../ui";
import type {
  LogEntry,
  PassTiming,
  PipelineState,
  ReviewRoutingSummary,
  RuntimeStage,
  UsageState,
} from "../lib/reviewRuntimeTypes";
import type { ExecutionPlanStage } from "../lib/pipelineHelpers";
import type { QueuedRun } from "../lib/reviewTypes";
import { queuedExplanation } from "../lib/reviewRuns";
import { showsRunWorkspace } from "../lib/runInspector";

interface Props {
  /** The queue entry; null when the review is no longer listed. */
  run: QueuedRun | null;
  runs: QueuedRun[];
  limit: number;
  state: PipelineState;
  resultError?: string | null;
  onRetryResult?: () => void;
  plan: ExecutionPlanStage[] | null;
  stageHistory: RuntimeStage[];
  runStartedAt: number | null;
  passTimes: Record<string, PassTiming>;
  reviewRouting: ReviewRoutingSummary | null;
  /** The run's console lines and token usage, shown per step. */
  logs?: LogEntry[];
  usage?: UsageState;
  onCancel: () => void;
  allowPassCancellation?: boolean;
  onNewReview: () => void;
  onResume?: (runId: string) => void;
  onConnections?: () => void;
  onOpenHistory: (runId?: string) => void;
}

/** Centers short content; content taller than the view starts at its top so
 *  the surrounding scroller can reach all of it. */
function Centered({ children }: { children: ReactNode }) {
  return (
    <div className="flex min-h-full justify-center px-8 py-12">
      <div data-testid="review-run-content" className="my-auto w-full max-w-sm">
        {children}
      </div>
    </div>
  );
}

/** One review from the queue that has no report on screen yet: waiting,
 *  running, failed, cancelled, or finished with its report loading. */
function ReviewRunBody({
  run,
  runs,
  limit,
  state,
  resultError,
  onRetryResult,
  plan,
  stageHistory,
  runStartedAt,
  passTimes,
  reviewRouting,
  logs,
  usage,
  allowPassCancellation = true,
  onOpenHistory,
  onNewReview,
}: Props) {
  if (!run) {
    return (
      <EmptyState
        title="This review is no longer listed."
        description="Look for the finished report in Review history."
        action={
          <div className="flex gap-2">
            <Button onClick={() => onOpenHistory()}>Open review history</Button>
            <Button variant="primary" onClick={onNewReview}>
              New review
            </Button>
          </div>
        }
      />
    );
  }

  if (run.status === "queued") {
    return (
      <Centered>
        <div className="flex flex-col items-center text-center">
          <span
            aria-hidden="true"
            className="h-9 w-9 rounded-full border-2 border-dashed border-gray-300 dark:border-neutral-600"
          />

          <p className="mt-2 text-sm leading-6 text-gray-500 dark:text-neutral-400">
            {queuedExplanation(run, runs, limit)} You can keep working or set up
            another review; this one stays in All activity until it finishes.
          </p>
        </div>
      </Centered>
    );
  }

  if (run.status === "done") {
    if (run.resultAvailable && !resultError)
      return <Spinner label={`Loading the report for ${run.label}…`} />;
    return (
      <EmptyState
        title={`${run.label} finished.`}
        description={
          resultError
            ? `Could not load the report: ${resultError}`
            : "Its report is saved in Review history."
        }
        action={
          <div className="flex gap-2">
            {resultError && onRetryResult && (
              <Button onClick={onRetryResult}>Retry loading report</Button>
            )}
            <Button
              variant="primary"
              onClick={() => onOpenHistory(run.runId ?? undefined)}
              data-review-tour="open-report"
            >
              Open report
            </Button>
          </div>
        }
      />
    );
  }

  if (showsRunWorkspace(run, state, stageHistory))
    return (
      <ReviewRunWorkspace
        key={run.key}
        run={run}
        state={state}
        plan={plan}
        stageHistory={stageHistory}
        runStartedAt={runStartedAt}
        passTimes={passTimes}
        reviewRouting={reviewRouting}
        logs={logs}
        usage={usage}
        allowPassCancellation={allowPassCancellation}
      />
    );

  // A run known only from its queue entry (after a reload) has no stage
  // history; show its outcome without inventing which stages finished.
  return (
    <Centered>
      {state.kind === "error" && (
        <div
          role={run.status === "cancelled" ? "status" : "alert"}
          className={
            run.status === "cancelled"
              ? "rounded-lg border border-gray-200 bg-gray-50 px-3 py-2.5 text-sm leading-5 text-gray-600 dark:border-neutral-800 dark:bg-neutral-900 dark:text-neutral-300"
              : "rounded-lg border border-danger bg-danger-soft px-3 py-2.5 text-sm leading-5 text-danger"
          }
        >
          {state.message}
          {run.status !== "cancelled" && <ReportIssueLink />}
        </div>
      )}
    </Centered>
  );
}

export default function ReviewRunView(props: Props) {
  const run = props.run;
  const failed = run && (run.status === "failed" || run.status === "cancelled");
  const running =
    run && !failed && run.status !== "queued" && run.status !== "done";
  return (
    <section className="ui-layout-workspace flex h-full flex-col text-ink">
      <PageHeader
        variant="workspace"
        title={props.run?.label || "Review"}
        action={
          run && (
            <>
              <Button onClick={() => props.onOpenHistory()}>
                Review history
              </Button>
              {run.status === "queued" && (
                <Button onClick={props.onCancel}>Remove from queue</Button>
              )}
              {running && (
                <Button
                  onClick={props.onCancel}
                  title="Project jobs keep running when you cancel a review."
                >
                  Cancel review
                </Button>
              )}
              {failed && run.runId && props.onResume && (
                <Button
                  variant="primary"
                  onClick={() => props.onResume!(run.runId!)}
                >
                  Resume unfinished steps
                </Button>
              )}
              {failed && run.runId && (
                <Button onClick={() => props.onOpenHistory(run.runId!)}>
                  Open saved outputs
                </Button>
              )}
              {failed && props.onConnections && (
                <Button onClick={props.onConnections}>Model settings</Button>
              )}
              {run.status !== "done" && (
                <Button
                  variant={run.status === "queued" ? "primary" : "default"}
                  onClick={props.onNewReview}
                >
                  {run.status === "queued"
                    ? "Set up another review"
                    : "Start a new review"}
                </Button>
              )}
            </>
          )
        }
        context={
          props.run && (
            <>
              <span>{props.run.profileName || "Active review design"}</span>
              <WorkStatus state={props.run.status} />
            </>
          )
        }
      />
      <div
        className={`min-h-0 flex-1 ${
          run && showsRunWorkspace(run, props.state, props.stageHistory)
            ? ""
            : "overflow-auto"
        }`}
      >
        <ReviewRunBody {...props} />
      </div>
    </section>
  );
}
