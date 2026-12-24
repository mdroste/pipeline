import PageHeader from "../ui/PageHeader";
import WorkStatus from "../ui/WorkStatus";
import type { ReactNode } from "react";
import ReportIssueLink from "./ReportIssueLink";
import WorkspaceMenu from "./WorkspaceMenu";
import { paddleAction } from "./review-run/paddleAction";
import ReviewRunWorkspace from "./review-run/ReviewRunWorkspace";
import { Button, EmptyState, MenuItem, Notice, Spinner, Tooltip } from "../ui";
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
import { queuedExplanation, reviewRunState } from "../lib/reviewRuns";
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

/** What stopping a review leaves alone, for the Stop review button. */
const STOP_REVIEW_NOTE =
  "Stopping this review doesn’t stop other work in your projects.";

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
  onConnections,
}: Props) {
  if (!run) {
    return (
      <EmptyState
        title="This review is no longer listed."
        description="Look for the finished report in Review history."
        action={
          <Button onClick={() => onOpenHistory()}>Open review history</Button>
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
            className="h-9 w-9 rounded-full border-2 border-dashed border-line-strong"
          />

          <p className="mt-2 text-sm leading-6 text-ink-muted">
            {queuedExplanation(run, runs, limit)} You can keep working or set up
            another review; this one stays in Activity until it finishes.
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
            ? `Couldn’t load the report. ${resultError}`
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
        onModelSettings={onConnections}
      />
    );

  // A run known only from its queue entry (after a reload) has no stage
  // history; show its outcome without inventing which stages finished.
  return (
    <Centered>
      {state.kind === "error" &&
        (run.status === "cancelled" ? (
          <Notice role="status">{state.message}</Notice>
        ) : (
          <Notice
            tone="error"
            role="alert"
            title="Couldn’t finish this review."
            action={
              run.resumable &&
              run.runId && (
                <Button size="sm" onClick={() => onOpenHistory(run.runId!)}>
                  Open saved outputs
                </Button>
              )
            }
          >
            <p>{state.message}</p>
            <ReportIssueLink />
          </Notice>
        ))}
    </Centered>
  );
}

export default function ReviewRunView(props: Props) {
  const run = props.run;
  const parsing = run && paddleAction(run);
  const failed = run && (run.status === "failed" || run.status === "cancelled");
  const running =
    run && !failed && run.status !== "queued" && run.status !== "done";
  // One action on the header, the rest in its ⋯ menu. A stopped or failed
  // review's other recovery steps sit with its message in the Now view.
  const savedRunId =
    run && (run.status === "done" || (failed && run.resumable)) && run.runId;
  const mainAction = !run ? null : run.status === "queued" ? (
    <Button onClick={props.onCancel}>Remove from queue</Button>
  ) : running && !parsing ? (
    <Tooltip label={STOP_REVIEW_NOTE}>
      <Button onClick={props.onCancel}>Stop review</Button>
    </Tooltip>
  ) : failed && savedRunId && props.onResume ? (
    <Button variant="primary" onClick={() => props.onResume!(savedRunId)}>
      Resume unfinished steps
    </Button>
  ) : null;
  return (
    <section className="ui-layout-workspace flex h-full flex-col text-ink">
      <PageHeader
        variant="workspace"
        title={props.run?.label || "Review"}
        action={
          run && (
            <>
              {mainAction}
              <WorkspaceMenu label="More review actions">
                {savedRunId ? (
                  <MenuItem onSelect={() => props.onOpenHistory(savedRunId)}>
                    Open in Review history
                  </MenuItem>
                ) : (
                  <MenuItem onSelect={() => props.onOpenHistory()}>
                    Review history
                  </MenuItem>
                )}
                {failed && props.onConnections && (
                  <MenuItem onSelect={props.onConnections}>
                    Model settings
                  </MenuItem>
                )}
                {run.status !== "done" && (
                  <MenuItem onSelect={props.onNewReview}>
                    {run.status === "queued"
                      ? "Set up another review"
                      : "Start a new review"}
                  </MenuItem>
                )}
              </WorkspaceMenu>
            </>
          )
        }
        context={
          props.run && (
            <>
              <span>{props.run.profileName || "Active workflow"}</span>
              <WorkStatus state={reviewRunState(props.run)} />
            </>
          )
        }
      />
      {parsing && (
        <div className="flex flex-wrap items-center gap-3 border-b border-line bg-sunken px-[var(--ui-page-gutter)] py-3">
          <p role="status" className="min-w-48 flex-1 text-sm text-ink-muted">
            {run?.paddlePaused
              ? "The Full Parser is paused. Current requests may finish. Other PDFs may have to wait."
              : "The Full Parser is reading the PDF."}
          </p>
          <Button
            onClick={parsing.run}
            variant={run?.paddlePaused ? "primary" : "default"}
          >
            {parsing.label}
          </Button>
          <Tooltip label={STOP_REVIEW_NOTE}>
            <Button onClick={props.onCancel}>Stop review</Button>
          </Tooltip>
        </div>
      )}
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
