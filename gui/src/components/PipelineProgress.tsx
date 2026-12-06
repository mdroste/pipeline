import { Icon } from "../ui/icons";
import { useState, useEffect, type ReactNode } from "react";
import { moveFocusInList } from "../ui/listKeys";
import {
  buildProgressStages,
  fmtElapsed,
  type DisplayStatus,
  type DisplaySubitem,
} from "../lib/progressStages";
import {
  inlinePassOf,
  sameSelection,
  stageSelection,
  subitemSelection,
  type RunSelection,
} from "../lib/runInspector";
import type {
  PipelineState,
  PassStatus,
  PassTiming,
  RuntimeStage,
  ReviewRoutingSummary,
} from "../lib/reviewRuntimeTypes";
import type { ExecutionPlanStage } from "../lib/pipelineHelpers";

interface Props {
  state: PipelineState;
  passTimes?: Record<string, PassTiming>;
  plan?: ExecutionPlanStage[];
  stageHistory?: RuntimeStage[];
  reviewRouting?: ReviewRoutingSummary | null;
  /** The clock for elapsed times. Without it the list keeps its own. */
  now?: number;
  /** The row shown on the right of the run page. */
  selection?: RunSelection;
  /** Makes started rows open their step. */
  onSelect?: (selection: RunSelection) => void;
}

function StageMarker({
  status,
  number,
}: {
  status: DisplayStatus;
  number: number | null;
}) {
  const base =
    "relative z-[1] grid h-6 w-6 flex-none place-items-center rounded-full text-[0.75rem] font-semibold tabular-nums";
  if (status === "done") {
    return (
      <span
        className={`${base} bg-[var(--ui-success-soft)] text-[var(--ui-success)]`}
      >
        <Icon name="check" className="h-3 w-3" />
      </span>
    );
  }
  if (status === "failed") {
    return (
      <span className={`${base} bg-[var(--ui-danger-soft)] text-danger`}>
        <Icon name="close" className="h-3 w-3" />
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
      <span className="relative z-[1] grid h-6 w-6 flex-none place-items-center">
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

/** A pass's state as a dot; the word stays for screen readers. */
export function StatusDot({ status }: { status: PassStatus }) {
  const shape =
    status === "running"
      ? "bg-running shadow-[0_0_0_3px_var(--ui-running-soft)] animate-pulse motion-reduce:animate-none"
      : status === "done"
        ? "bg-success"
        : status === "error"
          ? "bg-danger"
          : "border-[1.5px] border-line-strong";
  return (
    <span
      aria-hidden="true"
      className={`h-[7px] w-[7px] flex-none rounded-full ${shape}`}
    />
  );
}

function PassStatusText({ status }: { status: PassStatus }) {
  switch (status) {
    case "error":
      return <span className="text-danger text-xs">failed</span>;
    case "skipped":
      return <span className="text-ink-muted text-xs italic">skipped</span>;
    case "running":
      return <span className="sr-only">running</span>;
    case "done":
      return <span className="sr-only">done</span>;
    default:
      return <span className="sr-only">pending</span>;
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
      className={`${layout} transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-[var(--ui-selection-indicator)] ${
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
  now: clock,
  selection,
  onSelect,
}: Props) {
  // Without a clock from the page, tick once a second while the run is
  // active so elapsed times update live.
  const running = state.kind !== "error" && state.kind !== "done";
  const [ownNow, setOwnNow] = useState(() => Date.now());
  useEffect(() => {
    if (!running || clock !== undefined) return;
    const id = setInterval(() => setOwnNow(Date.now()), 1000);
    return () => clearInterval(id);
  }, [running, clock]);
  const now = clock ?? ownNow;

  // Elapsed time for one pass: end−start if finished, else now−start if active.
  const passElapsed = (subitem: DisplaySubitem): string | null => {
    const t = subitem.passKey ? passTimes?.[subitem.passKey] : undefined;
    if (!t) return null;
    return fmtElapsed((t.end ?? now) - t.start);
  };

  const { stages, announcement } = buildProgressStages({
    state,
    plan,
    stageHistory,
    reviewRouting,
  });

  const passMeta = (subitem: DisplaySubitem) => {
    const elapsed = passElapsed(subitem);
    return (
      <span className="ml-auto flex flex-none items-center gap-2 text-xs">
        {elapsed && (
          <span className="tabular-nums text-ink-muted">{elapsed}</span>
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
                <StageMarker status={status} number={stage.number ?? null} />
              </div>
              <div className={`min-w-0 flex-1 ${last ? "" : "pb-3"}`}>
                <Row
                  target={stageSelection(stage)}
                  selection={selection}
                  onSelect={onSelect}
                  className={`text-sm ${
                    status === "failed"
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
                    <span className="text-danger text-xs ml-auto">
                      {stage.cancelled ? "cancelled" : "failed"}
                    </span>
                  )}
                  {status === "active" && stage.subitems.length === 0 && (
                    <span className="text-running text-xs animate-pulse motion-reduce:animate-none ml-auto">
                      running…
                    </span>
                  )}
                  {status === "skipped" && (
                    <span className="text-ink-muted text-xs ml-auto">
                      skipped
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
                          className={`text-[0.8125rem] ${
                            subitem.status === "pending" ||
                            subitem.status === "skipped"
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
