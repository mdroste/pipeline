import { useEffect, useState, type MouseEvent } from "react";
import Button from "../ui/Button";
import { Icon } from "../ui/icons";
import IconButton from "../ui/IconButton";
import WorkStatus from "../ui/WorkStatus";
import { ContextMenu, useContextMenu } from "../ui/ContextMenu";
import { paddleAction } from "./review-run/paddleAction";
import RunMenuItems, { type RunMenuActions } from "./RunMenuItems";
import type { QueuedRun } from "../lib/reviewTypes";
import {
  isActiveRun,
  orderRuns,
  reviewRunState,
  runStatusLine,
} from "../lib/reviewRuns";
import { workStatus } from "../lib/workStatus";

/** Already-opened finished reviews kept in the rail; unopened ones always
 *  show, and everything stays in Review history. */
const SEEN_FINISHED_SHOWN = 2;

interface Props {
  runs: QueuedRun[];
  limit: number;
  /** The review open in the main area, if any. */
  activeRunKey: string | null;
  /** Finished reviews the user has not opened yet. */
  unseen: ReadonlySet<string>;
  onOpen: (key: string) => void;
  onCancel: (run: QueuedRun) => void;
  onDismiss: (key?: string) => void;
  onConfigure?: () => void;
}

/** A clock that ticks only while something on screen is counting. */
function useNow(active: boolean): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!active) return;
    setNow(Date.now());
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [active]);
  return now;
}

/** The row's right-click menu: the row's own actions, plus copies. */
function runActions(
  run: QueuedRun,
  onOpen: () => void,
  onCancel: () => void,
  onDismiss: () => void,
): RunMenuActions {
  const live = isActiveRun(run);
  return {
    open: onOpen,
    openLabel: live
      ? "Open progress"
      : run.status === "done"
        ? "Open report"
        : "Open",
    parsing: paddleAction(run),
    stop:
      run.status === "running"
        ? { label: "Stop review", run: onCancel }
        : run.status === "queued"
          ? { label: "Remove from queue", run: onCancel }
          : undefined,
    inputPath: run.inputPath || undefined,
    runId: run.runId ?? undefined,
    dismiss: live ? undefined : onDismiss,
  };
}

function RunRow({
  run,
  runs,
  now,
  active,
  unseen,
  onOpen,
  onCancel,
  onDismiss,
  onContextMenu,
}: {
  run: QueuedRun;
  runs: QueuedRun[];
  now: number;
  active: boolean;
  unseen: boolean;
  onOpen: () => void;
  onCancel: () => void;
  onDismiss: () => void;
  onContextMenu: (event: MouseEvent<HTMLElement>) => void;
}) {
  const status = runStatusLine(run, runs, now);
  const live = isActiveRun(run);
  const actionLabel =
    run.status === "running"
      ? `Stop review of ${run.label}`
      : run.status === "queued"
        ? `Remove ${run.label} from the queue`
        : `Dismiss ${run.label}`;
  const actionTooltip =
    run.status === "running"
      ? "Stop review"
      : run.status === "queued"
        ? "Remove from queue"
        : "Dismiss";
  return (
    <li className="group relative">
      <button
        type="button"
        aria-current={active ? "page" : undefined}
        onClick={onOpen}
        onContextMenu={onContextMenu}
        title={`${run.label}\n${status}${run.inputPath ? `\n${run.inputPath}` : ""}`}
        data-run-status={run.status}
        className={`flex w-full items-start gap-2.5 rounded-ui-md py-1 pl-2.5 pr-7 text-left transition-colors ${
          active ? "bg-active" : "hover:bg-hover"
        }`}
      >
        {/* The line below the title says the state in words. */}
        <WorkStatus
          size="row"
          label=""
          state={reviewRunState(run)}
          unseen={unseen}
          className="mt-0.5"
        />
        <span className="min-w-0 flex-1">
          <span
            className={`block truncate text-ui-label leading-5 ${
              unseen || live ? "font-medium text-ink" : "text-ink-muted"
            }`}
          >
            {run.label}
          </span>
          <span
            className={`block truncate text-ui-meta leading-4 ${
              run.status === "running"
                ? "tabular-nums text-running"
                : run.status === "failed"
                  ? "text-danger"
                  : "text-ink-muted"
            }`}
          >
            {run.status === "running" && !run.paddlePaused && (
              <span className="sr-only">
                {workStatus(reviewRunState(run)).label} ·{" "}
              </span>
            )}
            {status}
            {unseen && <span className="sr-only"> · not opened yet</span>}
          </span>
        </span>
      </button>
      <IconButton
        size="xs"
        label={actionLabel}
        tooltip={actionTooltip}
        tooltipSide="right"
        onClick={live ? onCancel : onDismiss}
        className="absolute right-0.5 top-0.5 opacity-0 group-focus-within:opacity-100 group-hover:opacity-100 focus-visible:opacity-100"
      >
        <Icon name={run.status === "running" ? "stop" : "close"} />
      </IconButton>
    </li>
  );
}

/** Reviews in the queue: what is running, what waits, and what just
 *  finished. Each row returns to that review. */
export default function ReviewRunList({
  runs,
  limit,
  activeRunKey,
  unseen,
  onOpen,
  onCancel,
  onDismiss,
  onConfigure,
}: Props) {
  const running = runs.filter((run) => run.status === "running").length;
  const queued = runs.filter((run) => run.status === "queued").length;
  const now = useNow(running > 0 || runs.some((run) => run.status === "done"));
  // Keyed, so the menu follows a review that starts or finishes while open.
  const menu = useContextMenu<string>();
  const menuRun = runs.find((run) => run.key === menu.target);
  if (runs.length === 0) return null;
  const ordered = orderRuns(runs);
  const active = ordered.filter(isActiveRun);
  const finished = ordered.filter((run) => !isActiveRun(run));
  const seenFinished = finished.filter((run) => !unseen.has(run.key));
  const shown = [
    ...active,
    ...finished.filter(
      (run) =>
        unseen.has(run.key) ||
        seenFinished.indexOf(run) < SEEN_FINISHED_SHOWN ||
        run.key === activeRunKey,
    ),
  ];
  return (
    <div className="space-y-0.5 pt-1">
      <div className="flex items-center gap-1 pl-2.5 pr-1 text-ui-meta text-ink-muted">
        <p role="status" className="min-w-0 flex-1 truncate tabular-nums">
          {running + queued > 0
            ? `${running} of ${limit} running${queued > 0 ? ` · ${queued} queued` : ""}`
            : "Recently finished"}
        </p>
        {onConfigure && (
          <IconButton
            size="xs"
            label="Change how many reviews run at once"
            onClick={onConfigure}
          >
            <Icon name="settings" />
          </IconButton>
        )}
      </div>
      <ul
        aria-label="Reviews in progress and recently finished"
        className="space-y-0.5"
      >
        {shown.map((run) => (
          <RunRow
            key={run.key}
            run={run}
            runs={runs}
            now={now}
            active={run.key === activeRunKey}
            unseen={unseen.has(run.key)}
            onOpen={() => onOpen(run.key)}
            onCancel={() => onCancel(run)}
            onDismiss={() => onDismiss(run.key)}
            onContextMenu={menu.onContextMenu(run.key)}
          />
        ))}
      </ul>
      {menuRun && (
        <ContextMenu menu={menu} label={`Actions for ${menuRun.label}`}>
          <RunMenuItems
            actions={runActions(
              menuRun,
              () => onOpen(menuRun.key),
              () => onCancel(menuRun),
              () => onDismiss(menuRun.key),
            )}
          />
        </ContextMenu>
      )}
      {finished.length > 0 && (
        <Button
          size="sm"
          variant="quiet"
          onClick={() => onDismiss()}
          className="ml-1"
        >
          Clear finished
          {finished.length > 1 ? ` (${finished.length})` : ""}
        </Button>
      )}
    </div>
  );
}
