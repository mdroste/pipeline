import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Icon } from "../../ui/icons";
import SegmentedControl from "../../ui/SegmentedControl";
import { copyToClipboard } from "../../lib/clipboard";
import useContainerWidth from "../../hooks/useContainerWidth";
import {
  fmtTokens,
  hasTokenUsage,
  isError,
} from "../../lib/consolePresentation";
import { buildProgressStages } from "../../lib/progressStages";
import {
  NOW,
  findSelection,
  latestLines,
  passProviders,
  stepActivity,
  type RunSelection,
} from "../../lib/runInspector";
import type {
  LogEntry,
  PassTiming,
  PipelineState,
  ReviewRoutingSummary,
  RuntimeStage,
  UsageState,
} from "../../lib/reviewRuntimeTypes";
import type { ExecutionPlanStage } from "../../lib/pipelineHelpers";
import type { QueuedRun } from "../../lib/reviewTypes";
import { PARSING_PAUSED_LABEL } from "../../lib/reviewRuns";
import { EMPTY_USAGE } from "../../lib/runViews";
import PipelineProgress, { StatusDot } from "../PipelineProgress";
import SavedResponses from "../console/SavedResponses";
import "../console/console.css";
import ActivityLog from "./ActivityLog";
import Elapsed from "./Elapsed";
import NowView from "./NowView";
import StepInspector, { BackToNow } from "./StepInspector";

/** Below this width the step list and the inspector take turns. */
const TWO_COLUMNS_FROM = 720;

const eyebrow = "ui-section-label";

/**
 * The page for a review that is running, or that stopped: the step list on
 * the left, and on the right either Now (what is running) or the step the
 * researcher opened. Opening a step never moves on by itself; the pinned Now
 * row, the "‹ Now" button and Esc all come back.
 */
export default function ReviewRunWorkspace({
  run,
  state,
  plan,
  stageHistory,
  runStartedAt,
  passTimes,
  reviewRouting,
  logs = [],
  usage = EMPTY_USAGE,
  allowPassCancellation = true,
  onModelSettings,
}: {
  run: QueuedRun;
  state: PipelineState;
  plan: ExecutionPlanStage[] | null;
  stageHistory: RuntimeStage[];
  runStartedAt: number | null;
  passTimes: Record<string, PassTiming>;
  reviewRouting: ReviewRoutingSummary | null;
  logs?: LogEntry[];
  usage?: UsageState;
  allowPassCancellation?: boolean;
  /** Opens model settings from a failure about sign-in or a usage limit. */
  onModelSettings?: () => void;
}) {
  const [selection, setSelection] = useState<RunSelection>(NOW);
  const [activityView, setActivityView] = useState<"log" | "saved">("log");
  const [rootRef, width] = useContainerWidth<HTMLDivElement>();
  const wide = width === null || width >= TWO_COLUMNS_FROM;
  const nowRowRef = useRef<HTMLButtonElement>(null);
  const detailRef = useRef<HTMLDivElement>(null);

  const failed = state.kind === "error";
  const active = run.status === "running" && !failed && state.kind !== "done";
  // A stopped review's saved outputs: every model response it retained.
  const savedRunId = !active && run.runId ? run.runId : null;
  // The run clock ticks in its own text, so the page does not redraw each second.
  const runElapsed =
    runStartedAt != null ? (
      <Elapsed start={runStartedAt} end={run.finishedAt} running={active} />
    ) : null;

  const progress = useMemo(
    () =>
      buildProgressStages({
        state,
        plan: plan ?? undefined,
        stageHistory,
        reviewRouting,
      }),
    [state, plan, stageHistory, reviewRouting],
  );
  const { stages } = progress;
  const cancelled = run.status === "cancelled" || progress.isCancelled;
  const latest = useMemo(() => latestLines(logs), [logs]);
  const providers = useMemo(() => passProviders(logs), [logs]);
  const errorLines = useMemo(() => logs.filter(isError).length, [logs]);

  // A step whose row went away (the schedule changed) falls back to Now.
  const found = findSelection(stages, selection);
  const shown: RunSelection =
    (selection.kind === "pass" || selection.kind === "stage") && !found
      ? NOW
      : selection;
  const activity = useMemo(
    () =>
      shown.kind === "pass" || shown.kind === "stage"
        ? stepActivity(logs, usage, shown)
        : null,
    [logs, usage, shown],
  );

  const select = useCallback((next: RunSelection) => {
    setSelection(next);
    // The detail pane starts at its top for every step.
    detailRef.current?.scrollTo?.({ top: 0 });
  }, []);
  const goNow = useCallback(() => {
    const fromDetail = detailRef.current?.contains(document.activeElement);
    setSelection(NOW);
    if (fromDetail)
      requestAnimationFrame(() =>
        (nowRowRef.current ?? detailRef.current)?.focus(),
      );
  }, []);

  useEffect(() => {
    if (shown.kind === "now") return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented) return;
      const target = event.target as Element | null;
      // Esc belongs to fields, menus and dialogs first.
      if (
        target?.closest?.(
          "input, textarea, select, [contenteditable='true'], dialog, [role='dialog'], [role='alertdialog'], [role='menu'], [role='listbox']",
        ) ||
        document.querySelector("dialog[open], [aria-modal='true']")
      )
        return;
      event.preventDefault();
      goNow();
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [shown.kind, goNow]);

  const activeStage = stages.find((stage) => stage.status === "active");
  const nowSummary = failed
    ? cancelled
      ? "Review stopped"
      : "Review failed"
    : run.paddlePaused
      ? PARSING_PAUSED_LABEL
      : (activeStage?.label ?? "Starting");

  const navigator = (
    <PipelineProgress
      state={state}
      plan={plan ?? undefined}
      stageHistory={stageHistory}
      passTimes={passTimes}
      reviewRouting={reviewRouting}
      active={active}
      selection={shown}
      onSelect={select}
    />
  );
  const activityRow = (
    <button
      type="button"
      aria-current={shown.kind === "activity" ? "true" : undefined}
      onClick={() => select({ kind: "activity" })}
      className={`flex w-full items-center gap-2.5 rounded-ui-md px-3 py-2 text-left text-sm transition-colors focus-visible:-outline-offset-2 ${
        shown.kind === "activity"
          ? "bg-selection-soft text-selection"
          : "text-ink hover:bg-sunken"
      }`}
    >
      <Icon name="activity" className="h-4 w-4 text-ink-muted" />
      Activity log
      <span className="ml-auto text-xs tabular-nums text-ink-muted">
        {errorLines > 0 && (
          <span className="mr-2 text-danger">
            {errorLines} {errorLines === 1 ? "error" : "errors"}
          </span>
        )}
        {logs.length} {logs.length === 1 ? "line" : "lines"}
      </span>
    </button>
  );

  const nowView = (
    <NowView
      runKey={run.key}
      paddlePaused={run.paddlePaused}
      state={state}
      cancelled={cancelled}
      stages={stages}
      runElapsed={runElapsed}
      active={active}
      passTimes={passTimes}
      latest={latest}
      providers={providers}
      reviewRouting={reviewRouting}
      allowPassCancellation={allowPassCancellation && active}
      onSelect={select}
      onSavedResponses={
        savedRunId
          ? () => {
              setActivityView("saved");
              select({ kind: "activity" });
            }
          : undefined
      }
      onModelSettings={onModelSettings}
    />
  );

  let detail = null;
  if ((shown.kind === "pass" || shown.kind === "stage") && found && activity) {
    detail = (
      <StepInspector
        key={shown.kind === "pass" ? `pass:${shown.key}` : `stage:${shown.id}`}
        runKey={run.key}
        selection={shown}
        stage={found.stage}
        item={found.item}
        activity={activity}
        passTimes={passTimes}
        runActive={active}
        allowPassCancellation={allowPassCancellation && active}
        onBack={goNow}
      />
    );
  } else if (shown.kind === "activity") {
    const saved = activityView === "saved" && savedRunId;
    detail = (
      <div className="flex h-full min-h-0 flex-col">
        <header className="px-6 pb-3 pt-4">
          <BackToNow onBack={goNow} />
          <div className="mt-2.5 flex flex-wrap items-center justify-between gap-3">
            <h2 className="text-ui-title font-semibold leading-6 text-ink">
              Activity log
            </h2>
            {savedRunId && (
              <SegmentedControl
                label="Show"
                value={activityView}
                options={[
                  { value: "log", label: "Log" },
                  { value: "saved", label: "Saved outputs" },
                ]}
                onChange={setActivityView}
              />
            )}
          </div>
          <p className="mt-1 text-xs text-ink-muted">
            {saved
              ? "Every model response this review saved, including retried attempts."
              : `Every line the review has logged, across all steps${
                  hasTokenUsage(usage.total)
                    ? ` · ${fmtTokens(usage.total.input)} tokens in, ${fmtTokens(usage.total.output)} out${active ? " so far" : ""}`
                    : ""
                }.`}
          </p>
        </header>
        <div className="flex min-h-0 flex-1 flex-col border-t border-line">
          {saved ? (
            <SavedResponses
              key={savedRunId}
              runId={savedRunId}
              copyText={copyToClipboard}
            />
          ) : (
            <ActivityLog lines={logs} empty="Nothing logged yet." />
          )}
        </div>
      </div>
    );
  }

  return (
    <div
      ref={rootRef}
      data-testid="review-run-content"
      className="h-full min-h-0"
    >
      {wide ? (
        <div className="flex h-full min-h-0">
          <aside
            aria-label="Review steps"
            className="flex w-[18.5rem] flex-none flex-col border-r border-line bg-surface"
          >
            <button
              ref={nowRowRef}
              type="button"
              aria-current={shown.kind === "now" ? "true" : undefined}
              onClick={goNow}
              className={`mx-3 mb-2 mt-3 flex items-center gap-2.5 rounded-ui-lg border px-3 py-2 text-left transition-colors ${
                shown.kind === "now"
                  ? "border-[color-mix(in_srgb,var(--ui-selection-indicator)_45%,var(--ui-border))] bg-selection-soft"
                  : "border-line bg-surface hover:bg-sunken"
              }`}
            >
              <StatusDot
                status={
                  active && !run.paddlePaused
                    ? "running"
                    : failed && !cancelled
                      ? "error"
                      : cancelled
                        ? "stopped"
                        : "skipped"
                }
              />
              <span className="min-w-0 flex-1">
                <span className="block text-sm font-semibold text-ink">
                  Now
                </span>
                <span className="block truncate text-xs text-ink-muted">
                  {nowSummary}
                </span>
              </span>
              {runElapsed && (
                <span className="flex-none text-xs tabular-nums text-ink-muted">
                  {runElapsed}
                </span>
              )}
            </button>
            <div className="min-h-0 flex-1 overflow-auto px-3 pb-4 pt-1">
              {navigator}
            </div>
            <div className="border-t border-line p-2">{activityRow}</div>
          </aside>
          <div
            ref={detailRef}
            tabIndex={-1}
            className={`min-h-0 min-w-0 flex-1 focus:outline-none ${
              detail ? "flex flex-col" : "overflow-auto"
            }`}
          >
            {detail ?? nowView}
          </div>
        </div>
      ) : (
        <div
          ref={detailRef}
          tabIndex={-1}
          className={`h-full min-h-0 focus:outline-none ${
            detail ? "flex flex-col" : "overflow-auto"
          }`}
        >
          {detail ?? (
            <>
              {nowView}
              <section
                aria-label="Review steps"
                className="mx-auto w-full max-w-2xl px-8 pb-10"
              >
                <h3 className={`${eyebrow} mb-3`}>Steps</h3>
                {navigator}
                <div className="mt-4 border-t border-line pt-2">
                  {activityRow}
                </div>
              </section>
            </>
          )}
        </div>
      )}
    </div>
  );
}
