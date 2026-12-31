import { memo, type ReactNode } from "react";
import WorkStatus from "../ui/WorkStatus";
import { moveFocusInList } from "../ui/listKeys";
import {
  displayStatusState,
  passStatusState,
  type DisplayPassStatus,
  type DisplayStage,
  type DisplaySubitem,
  type ProgressStages,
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
import type { PassTiming } from "../lib/reviewRuntimeTypes";
import Elapsed from "./review-run/Elapsed";

interface Props {
  progress: ProgressStages;
  passTimes?: Record<string, PassTiming>;
  /** Elapsed times still advance. */
  active: boolean;
  /** The running step is on hold at the researcher's request. */
  paused?: boolean;
  /** The row shown on the right of the run page. */
  selection?: RunSelection;
  /** Makes started rows open their step. */
  onSelect?: (selection: RunSelection) => void;
}

function PassStatusText({ status }: { status: DisplayPassStatus }) {
  const label = workStatus(passStatusState(status)).label;
  switch (status) {
    case "error":
      return <span className="text-danger text-ui-meta">{label}</span>;
    case "skipped":
    case "stopped":
      return <span className="text-ink-muted text-ui-meta">{label}</span>;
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
function PipelineProgress({
  progress: { stages, announcement },
  passTimes,
  active: running,
  paused = false,
  selection,
  onSelect,
}: Props) {
  const live = liveStage(stages);
  const isCurrent = (target: RunSelection | null) =>
    !!target && !!selection && sameSelection(selection, target);

  const elapsed = (start?: number, end?: number) =>
    start !== undefined && (
      <span className="tabular-nums text-ink-muted">
        <Elapsed start={start} end={end} running={running} />
      </span>
    );
  const stageState = (stage: DisplayStage) =>
    paused && stage.status === "active"
      ? "paused"
      : displayStatusState(stage.status, stage.cancelled);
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
    const word = workStatus(stageState(stage)).label;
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
                  className={`py-1.5 text-ui-body ${
                    stopped || status === "pending" || status === "skipped"
                      ? "text-ink-muted"
                      : status === "failed"
                        ? "font-medium text-danger"
                        : status === "active"
                          ? "font-medium text-ink"
                          : "text-ink"
                  }`}
                >
                  {/* The status word is beside the time, or read aloud. */}
                  <WorkStatus
                    size="row"
                    label=""
                    state={stageState(stage)}
                    className="mt-0.5"
                  />
                  <span className="min-w-0 flex-1">{stage.label}</span>
                  <span className="flex flex-none items-center gap-2 text-ui-meta font-normal leading-5 tabular-nums text-ink-muted">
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
                            <span className="flex flex-none items-center gap-2 text-ui-meta font-normal leading-5">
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

// New log lines update the live view without redrawing the step list.
export default memo(PipelineProgress);
