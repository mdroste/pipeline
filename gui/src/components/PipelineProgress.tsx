import { Icon } from "../ui/icons";
import type { ReactNode } from "react";
import { moveFocusInList } from "../ui/listKeys";
import {
  buildProgressStages,
  displayStatusState,
  passStatusState,
  type DisplayPassStatus,
  type DisplayStage,
  type DisplayStatus,
  type DisplaySubitem,
} from "../lib/progressStages";
import { workStatus } from "../lib/workStatus";
import {
  NOW,
  inlinePassOf,
  liveStage,
  sameSelection,
  stageSelection,
  subitemSelection,
  type RunSelection,
} from "../lib/runInspector";
import type {
  PipelineState,
  PassTiming,
  RuntimeStage,
  ReviewRoutingSummary,
} from "../lib/reviewRuntimeTypes";
import type { ExecutionPlanStage } from "../lib/pipelineHelpers";
import Elapsed from "./review-run/Elapsed";

interface Props {
  state: PipelineState;
  passTimes?: Record<string, PassTiming>;
  plan?: ExecutionPlanStage[];
  stageHistory?: RuntimeStage[];
  reviewRouting?: ReviewRoutingSummary | null;
  /** Elapsed times still advance. Without it, they do until the run ends. */
  active?: boolean;
  /** The running step is on hold at the researcher's request. */
  paused?: boolean;
  /** The row shown on the right of the run page. */
  selection?: RunSelection;
  /** Makes started rows open their step. */
  onSelect?: (selection: RunSelection) => void;
}

/** A step's state as one small mark: a check, a filled dot while it runs, an
 *  empty one until it starts. The word stays for screen readers. */
function StageMarker({
  status,
  cancelled,
}: {
  status: DisplayStatus;
  /** A failed row the researcher stopped: neutral, not an error. */
  cancelled?: boolean;
}) {
  const icon =
    status === "done"
      ? ({ name: "check", tone: "text-success" } as const)
      : status === "failed"
        ? cancelled
          ? ({ name: "stop", tone: "text-ink-muted" } as const)
          : ({ name: "close", tone: "text-danger" } as const)
        : null;
  return (
    <span
      aria-hidden="true"
      className={`grid h-5 w-3.5 flex-none place-items-center ${icon?.tone ?? ""}`}
    >
      {icon ? (
        <Icon name={icon.name} className="h-3.5 w-3.5" />
      ) : (
        <span
          className={
            status === "active"
              ? "h-2 w-2 rounded-full bg-running"
              : "h-[7px] w-[7px] rounded-full border-[1.5px] border-line-strong"
          }
        />
      )}
    </span>
  );
}

/** A pass's state as a dot; the word stays for screen readers. A stopped
 *  pass is a small gray square, like the stop glyph. */
export function StatusDot({ status }: { status: DisplayPassStatus }) {
  const shape =
    status === "running"
      ? "rounded-full bg-running shadow-[0_0_0_3px_var(--ui-running-soft)] animate-pulse motion-reduce:animate-none"
      : status === "done"
        ? "rounded-full bg-success"
        : status === "error"
          ? "rounded-full bg-danger"
          : status === "stopped"
            ? "rounded-[1.5px] bg-ink-muted"
            : "rounded-full border-[1.5px] border-line-strong";
  return (
    <span
      aria-hidden="true"
      className={`block h-[7px] w-[7px] flex-none ${shape}`}
    />
  );
}

function PassStatusText({ status }: { status: DisplayPassStatus }) {
  const label = workStatus(passStatusState(status)).label;
  switch (status) {
    case "error":
      return <span className="text-danger text-xs">{label}</span>;
    case "skipped":
    case "stopped":
      return <span className="text-ink-muted text-xs">{label}</span>;
    default:
      return <span className="sr-only">{label}</span>;
  }
}

/** A row of the list: a button when it opens something, plain text otherwise. */
function Row({
  target,
  current,
  live = false,
  onSelect,
  className,
  children,
}: {
  target: RunSelection | null;
  /** What this row opens is on screen. */
  current: boolean;
  /** The row that opens the live view, for returning focus to it. */
  live?: boolean;
  onSelect?: (selection: RunSelection) => void;
  className: string;
  children: ReactNode;
}) {
  const layout = `flex w-full items-start gap-2.5 rounded-ui-md px-2 text-left ${className}`;
  if (!target || !onSelect) return <div className={layout}>{children}</div>;
  return (
    <button
      type="button"
      data-nav-item
      data-live-step={live || undefined}
      aria-current={current ? "true" : undefined}
      onClick={() => onSelect(target)}
      className={`${layout} transition-colors focus-visible:-outline-offset-2 ${
        current ? "bg-selection-soft text-selection" : "hover:bg-sunken"
      }`}
    >
      {children}
    </button>
  );
}

/** The review's steps, one row each, with a row below for each reviewer when a
 *  step has several. On the run page every row that has started opens that
 *  step, and the running step's row opens the live view. */
export default function PipelineProgress({
  state,
  plan,
  stageHistory = [],
  passTimes,
  reviewRouting,
  active,
  paused = false,
  selection,
  onSelect,
}: Props) {
  // Elapsed times tick once a second, in their own text, while the run is
  // active.
  const running = active ?? (state.kind !== "error" && state.kind !== "done");

  const { stages, announcement } = buildProgressStages({
    state,
    plan,
    stageHistory,
    reviewRouting,
  });
  const live = liveStage(stages);
  const isCurrent = (target: RunSelection | null) =>
    !!target && !!selection && sameSelection(selection, target);

  const elapsed = (start?: number, end?: number) =>
    start !== undefined && (
      <span className="tabular-nums text-ink-muted">
        <Elapsed start={start} end={end} running={running} />
      </span>
    );
  const passMeta = (subitem: DisplaySubitem) => {
    const times = subitem.passKey ? passTimes?.[subitem.passKey] : undefined;
    return (
      <>
        {elapsed(times?.start, times?.end)}
        <PassStatusText status={subitem.status} />
      </>
    );
  };
  // A step's own time, or how many of its reviewers have finished.
  const stageMeta = (stage: DisplayStage) => {
    const inline = inlinePassOf(stage);
    const held = paused && stage.status === "active";
    const word = workStatus(
      held ? "paused" : displayStatusState(stage.status, stage.cancelled),
    ).label;
    const finished = stage.subitems.filter(
      (item) => item.status === "done" || item.status === "error",
    ).length;
    return (
      <>
        {inline?.passKey && passTimes?.[inline.passKey]
          ? elapsed(
              passTimes[inline.passKey].start,
              passTimes[inline.passKey].end,
            )
          : stage.status === "active" && stage.subitems.length > 1
            ? `${finished} of ${stage.subitems.length}`
            : (stage.endedAt !== undefined || stage.status === "active") &&
              elapsed(stage.startedAt, stage.endedAt)}
        {held || stage.status === "failed" || stage.status === "skipped" ? (
          <span
            className={
              stage.status === "failed" && !stage.cancelled
                ? "text-danger"
                : undefined
            }
          >
            {word}
          </span>
        ) : (
          <span className="sr-only">{word}</span>
        )}
      </>
    );
  };

  return (
    <div>
      {/* Screen readers hear stage transitions only. The list itself is not a
          live region, because its elapsed clocks change every second. */}
      <p role="status" className="sr-only">
        {announcement}
      </p>
      <ol
        className="space-y-0.5"
        onKeyDown={(event) => {
          if (onSelect) moveFocusInList(event, "[data-nav-item]");
        }}
      >
        {stages
          // The report opens by itself, so its arrival is not a step.
          .filter((stage) => stage.kind !== "done")
          .map((stage) => {
            const { status } = stage;
            const stopped = status === "failed" && stage.cancelled;
            const own = stageSelection(stage);
            const isLive = stage === live;
            return (
              <li key={stage.id} data-status={status}>
                <Row
                  target={isLive ? NOW : own}
                  current={isCurrent(own) || (isLive && isCurrent(NOW))}
                  live={isLive}
                  onSelect={onSelect}
                  className={`py-1.5 text-sm ${
                    stopped || status === "pending" || status === "skipped"
                      ? "text-ink-muted"
                      : status === "failed"
                        ? "font-medium text-danger"
                        : status === "active"
                          ? "font-medium text-ink"
                          : "text-ink"
                  }`}
                >
                  <StageMarker
                    status={paused && isLive ? "pending" : status}
                    cancelled={stage.cancelled}
                  />
                  <span className="min-w-0 flex-1">{stage.label}</span>
                  <span className="flex flex-none items-center gap-2 text-xs font-normal leading-5 tabular-nums text-ink-muted">
                    {stageMeta(stage)}
                  </span>
                </Row>
                {stage.subitems.length > 1 && (
                  <ul className="mb-1.5 pl-6">
                    {stage.subitems.map((subitem) => {
                      const target = subitemSelection(subitem);
                      return (
                        <li key={subitem.key}>
                          <Row
                            target={target}
                            current={isCurrent(target)}
                            onSelect={onSelect}
                            className={`py-1 text-ui-label ${
                              subitem.status === "running"
                                ? "font-medium text-ink"
                                : "text-ink-muted"
                            }`}
                          >
                            <span className="min-w-0 flex-1">
                              {subitem.label}
                            </span>
                            <span className="flex flex-none items-center gap-2 text-xs font-normal leading-5">
                              {passMeta(subitem)}
                            </span>
                          </Row>
                        </li>
                      );
                    })}
                  </ul>
                )}
              </li>
            );
          })}
      </ol>
    </div>
  );
}
