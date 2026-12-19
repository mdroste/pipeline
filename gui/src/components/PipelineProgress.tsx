import { Icon } from "../ui/icons";
import type { ReactNode } from "react";
import { moveFocusInList } from "../ui/listKeys";
import {
  buildProgressStages,
  displayStatusState,
  passStatusState,
  type DisplayPassStatus,
  type DisplayStatus,
  type DisplaySubitem,
} from "../lib/progressStages";
import { workStatus } from "../lib/workStatus";
import {
  inlinePassOf,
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
  /** The row shown on the right of the run page. */
  selection?: RunSelection;
  /** Makes started rows open their step. */
  onSelect?: (selection: RunSelection) => void;
}

function StageMarker({
  status,
  cancelled,
  number,
}: {
  status: DisplayStatus;
  /** A failed row the researcher stopped: neutral, not an error. */
  cancelled?: boolean;
  number: number | null;
}) {
  const base =
    "relative z-ui-raised grid h-6 w-6 flex-none place-items-center rounded-full text-ui-meta font-semibold tabular-nums";
  if (status === "done") {
    return (
      <span
        className={`${base} bg-[var(--ui-success-soft)] text-[var(--ui-success)]`}
      >
        <Icon name="check" className="h-3.5 w-3.5" />
      </span>
    );
  }
  if (status === "failed" && cancelled) {
    return (
      <span
        className={`${base} border border-line-strong bg-surface text-ink-muted`}
      >
        <Icon name="stop" className="h-3.5 w-3.5" />
      </span>
    );
  }
  if (status === "failed") {
    return (
      <span className={`${base} bg-[var(--ui-danger-soft)] text-danger`}>
        <Icon name="close" className="h-3.5 w-3.5" />
      </span>
    );
  }
  if (status === "skipped") {
    return (
      <span
        className={`${base} border border-line-strong bg-surface text-ink-muted`}
      >
        <span className="h-0.5 w-2 rounded-full bg-current" />
      </span>
    );
  }
  if (status === "active") {
    // The halo sits outside the marker so it pulses around it, not over it.
    return (
      <span className="relative z-ui-raised grid h-6 w-6 flex-none place-items-center">
        <span className="absolute -inset-1 rounded-full border border-line-strong" />
        <span
          className={`${base} border border-running bg-running-soft text-running`}
        >
          {number ?? <span className="h-2 w-2 rounded-full bg-current" />}
        </span>
      </span>
    );
  }
  return (
    <span
      className={`${base} border border-line-strong bg-surface text-ink-muted`}
    >
      {number ?? <span className="h-1.5 w-1.5 rounded-full bg-current" />}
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
    <span aria-hidden="true" className={`h-[7px] w-[7px] flex-none ${shape}`} />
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

/** A navigator row: a button when it opens something, plain text otherwise. */
function Row({
  target,
  selection,
  onSelect,
  className,
  children,
}: {
  target: RunSelection | null;
  selection?: RunSelection;
  onSelect?: (selection: RunSelection) => void;
  className: string;
  children: ReactNode;
}) {
  const layout = `flex w-full min-h-7 items-center gap-2.5 rounded-ui-md px-2 text-left ${className}`;
  if (!target || !onSelect) return <div className={layout}>{children}</div>;
  const selected = selection ? sameSelection(selection, target) : false;
  return (
    <button
      type="button"
      data-nav-item
      aria-current={selected ? "true" : undefined}
      onClick={() => onSelect(target)}
      className={`${layout} transition-colors focus-visible:-outline-offset-2 ${
        selected ? "bg-selection-soft text-selection" : "hover:bg-sunken"
      }`}
    >
      {children}
    </button>
  );
}

/** The review's stages as a list. On the run page it is the step navigator:
 *  every row that has started opens that step on the right. */
export default function PipelineProgress({
  state,
  plan,
  stageHistory = [],
  passTimes,
  reviewRouting,
  active,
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

  const passMeta = (subitem: DisplaySubitem) => {
    // Elapsed time for one pass: end−start if finished, else now−start.
    const t = subitem.passKey ? passTimes?.[subitem.passKey] : undefined;
    return (
      <span className="ml-auto flex flex-none items-center gap-2 text-xs">
        {t && (
          <span className="tabular-nums text-ink-muted">
            <Elapsed start={t.start} end={t.end} running={running} />
          </span>
        )}
        <PassStatusText status={subitem.status} />
      </span>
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
        onKeyDown={(event) => {
          if (onSelect) moveFocusInList(event, "[data-nav-item]");
        }}
      >
        {stages.map((stage, index) => {
          const status = stage.status;
          const stopped = status === "failed" && stage.cancelled;
          const statusLabel = workStatus(
            displayStatusState(status, stage.cancelled),
          ).label;
          const last = index === stages.length - 1;
          const inlinePass = inlinePassOf(stage);
          return (
            <li
              key={stage.id}
              data-status={status}
              data-step={stage.number ?? undefined}
              className="relative flex gap-2"
            >
              <div
                className="relative flex w-6 flex-none justify-center pt-0.5"
                aria-hidden="true"
              >
                {!last && (
                  <span
                    className={`absolute bottom-0 top-7 w-px ${
                      status === "done" ? "bg-success" : "bg-line-strong"
                    }`}
                  />
                )}
                <StageMarker
                  status={status}
                  cancelled={stage.cancelled}
                  number={stage.number ?? null}
                />
              </div>
              <div className={`min-w-0 flex-1 ${last ? "" : "pb-3"}`}>
                <Row
                  target={stageSelection(stage)}
                  selection={selection}
                  onSelect={onSelect}
                  className={`text-sm ${
                    stopped
                      ? "text-ink-muted"
                      : status === "failed"
                        ? "text-danger font-medium"
                        : status === "active"
                          ? "text-ink font-medium"
                          : status === "done"
                            ? "text-ink"
                            : "text-ink-muted"
                  }`}
                >
                  <span className="min-w-0">{stage.label}</span>
                  {status === "failed" && (
                    <span
                      className={`text-xs ml-auto ${stopped ? "text-ink-muted" : "text-danger"}`}
                    >
                      {statusLabel}
                    </span>
                  )}
                  {status === "active" && stage.subitems.length === 0 && (
                    <span className="text-running text-xs animate-pulse motion-reduce:animate-none ml-auto">
                      {statusLabel}
                    </span>
                  )}
                  {status === "skipped" && (
                    <span className="text-ink-muted text-xs ml-auto">
                      {statusLabel}
                    </span>
                  )}
                  {inlinePass &&
                    status !== "failed" &&
                    status !== "skipped" &&
                    passMeta(inlinePass)}
                </Row>

                {stage.subitems.length > 0 && !inlinePass && (
                  <ul className="mt-0.5 space-y-px">
                    {stage.subitems.map((subitem) => (
                      <li key={subitem.key}>
                        <Row
                          target={subitemSelection(subitem)}
                          selection={selection}
                          onSelect={onSelect}
                          className={`text-ui-label ${
                            subitem.status === "pending" ||
                            subitem.status === "skipped" ||
                            subitem.status === "stopped"
                              ? "text-ink-muted"
                              : "text-ink"
                          }`}
                        >
                          <StatusDot status={subitem.status} />
                          <span className="min-w-0">{subitem.label}</span>
                          {passMeta(subitem)}
                        </Row>
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            </li>
          );
        })}
      </ol>
    </div>
  );
}
