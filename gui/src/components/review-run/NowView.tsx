import { useState, type KeyboardEvent, type ReactNode } from "react";
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";
import Tag from "../../ui/Tag";
import { Icon } from "../../ui/icons";
import { MenuGroups, MenuItem } from "../../ui/Menu";
import { ContextMenu, useContextMenu } from "../../ui/ContextMenu";
import { appClient } from "../../lib/appClient";
import { stepPosition, type DisplayStage } from "../../lib/progressStages";
import {
  stageSelection,
  subitemSelection,
  type RunSelection,
} from "../../lib/runInspector";
import type {
  PassTiming,
  PipelineState,
  ReviewRoutingSummary,
} from "../../lib/reviewRuntimeTypes";
import { PARSING_PAUSED_LABEL } from "../../lib/reviewRuns";
import { StatusDot } from "../PipelineProgress";
import ReportIssueLink from "../ReportIssueLink";
import ReviewRoutingCard from "./ReviewRoutingCard";
import Elapsed from "./Elapsed";
import { failureNeedsModelSettings } from "./recovery";

/** Something running right now, as the Now view lists it. */
interface RunningItem {
  key: string;
  label: string;
  target: RunSelection | null;
  passKey?: string;
  line?: string;
  provider?: string;
  elapsed: ReactNode;
}

const eyebrow = "ui-section-label";

/**
 * The run page's default view: which step the review is on, what is running
 * in it, and what the review found out about the paper. The step list on the
 * left already shows everything else, so this view does not repeat it.
 */
export default function NowView({
  runKey,
  paddlePaused,
  state,
  cancelled,
  stages,
  runElapsed,
  active: runActive,
  passTimes,
  latest,
  providers,
  reviewRouting,
  allowPassCancellation,
  onSelect,
  onSavedResponses,
  onModelSettings,
}: {
  runKey: string;
  paddlePaused?: boolean;
  state: PipelineState;
  /** The researcher stopped the review; it did not fail. */
  cancelled: boolean;
  stages: DisplayStage[];
  /** The run's elapsed time, which keeps its own clock. */
  runElapsed: ReactNode;
  /** The review is still running, so elapsed times advance. */
  active: boolean;
  passTimes: Record<string, PassTiming>;
  latest: { byPass: Map<string, string>; byStage: Map<string, string> };
  providers: Map<string, string>;
  reviewRouting: ReviewRoutingSummary | null;
  allowPassCancellation: boolean;
  onSelect: (selection: RunSelection) => void;
  /** Opens the outputs a stopped review saved. */
  onSavedResponses?: () => void;
  /** Opens model settings, offered when a failure names sign-in or a limit. */
  onModelSettings?: () => void;
}) {
  const [stopping, setStopping] = useState<ReadonlySet<string>>(new Set());
  const menu = useContextMenu<RunningItem>();
  const failed = state.kind === "error";
  const active = stages.find((stage) => stage.status === "active");
  const failedStage = stages.find((stage) => stage.status === "failed");
  const anchor = failed ? (failedStage ?? active) : active;
  const position = anchor ? stepPosition(stages, anchor) : null;

  const elapsedOf = (passKey?: string) => {
    const times = passKey ? passTimes[passKey] : undefined;
    return times ? (
      <Elapsed start={times.start} end={times.end} running={runActive} />
    ) : null;
  };

  // What is running in the current stage: its running passes, or the stage
  // itself when it has no passes of its own.
  const running: RunningItem[] = [];
  let total = 0;
  if (active && !failed) {
    if (active.subitems.length === 0) {
      const target = stageSelection(active);
      running.push({
        key: active.id,
        label: active.label,
        target,
        line: latest.byStage.get(active.runtimeId ?? active.id),
        elapsed: null,
      });
      total = 1;
    } else {
      total = active.subitems.filter(
        (item) => item.status !== "skipped",
      ).length;
      for (const item of active.subitems) {
        if (item.status !== "running") continue;
        running.push({
          key: item.key,
          label: item.label,
          target: subitemSelection(item),
          passKey: item.passKey,
          line: item.passKey
            ? latest.byPass.get(item.passKey)
            : item.stageId
              ? latest.byStage.get(item.stageId)
              : undefined,
          provider: item.passKey ? providers.get(item.passKey) : undefined,
          elapsed: elapsedOf(item.passKey),
        });
      }
    }
  }
  const pending =
    active?.subitems.filter((item) => item.status === "pending") ?? [];
  // Announced passes wait for a worker; planned rows have not been scheduled.
  const waiting = pending.filter((item) => item.passKey).length;

  const stop = (passKey: string) => {
    setStopping((current) => new Set(current).add(passKey));
    void appClient.cancelPass({ passKey, runKey }).catch(() => {
      setStopping((current) => {
        const next = new Set(current);
        next.delete(passKey);
        return next;
      });
    });
  };

  // What is running gets its buttons on right-click too; stopping one of
  // several also works from the step's own page.
  const canStop = (item: RunningItem) =>
    allowPassCancellation ? item.passKey : undefined;
  const menuProps = (item: RunningItem) =>
    item.target || canStop(item)
      ? {
          onContextMenu: menu.onContextMenu(item),
          onKeyDown: (event: KeyboardEvent<HTMLElement>) =>
            void menu.onMenuKey(item, event),
        }
      : {};
  const menuItem = menu.target;
  const menuOpen = menuItem?.target;
  const menuStop = menuItem && canStop(menuItem);

  const title = failed
    ? cancelled
      ? "Review stopped"
      : "Review failed"
    : paddlePaused
      ? PARSING_PAUSED_LABEL
      : (active?.label ??
        (stages.some((stage) => stage.status === "done")
          ? "Finishing up"
          : "Starting the review"));
  const kicker = position
    ? failed
      ? `Stopped at step ${position.step} of ${position.of}`
      : `Step ${position.step} of ${position.of}`
    : null;
  const failedTarget = failedStage
    ? (failedStage.subitems
        .filter((item) => item.status === "error")
        .map(subitemSelection)
        .find(Boolean) ?? stageSelection(failedStage))
    : null;
  const failureMessage = state.kind === "error" ? state.message : undefined;
  const checkSettings =
    !cancelled && onModelSettings && failureNeedsModelSettings(failureMessage)
      ? onModelSettings
      : undefined;

  return (
    <div className="mx-auto w-full max-w-2xl px-8 py-10">
      <header className="flex items-end justify-between gap-6">
        <div className="min-w-0">
          {kicker && <p className={eyebrow}>{kicker}</p>}
          <h2 className="mt-1 text-2xl font-semibold tracking-tight text-ink">
            {title}
          </h2>
        </div>
        {runElapsed && (
          <div className="flex-none text-right">
            <div className="text-ui-page font-semibold leading-8 tracking-tight tabular-nums text-ink">
              {runElapsed}
            </div>
            <div className="text-ui-meta text-ink-muted">
              {failed ? "ran for" : "elapsed"}
            </div>
          </div>
        )}
      </header>

      {failed && (
        <div className="mt-7">
          {cancelled ? (
            <Notice role="status">{failureMessage}</Notice>
          ) : (
            <Notice tone="error" role="alert">
              <p>{failureMessage}</p>
              <ReportIssueLink />
            </Notice>
          )}
          {((failedTarget && failedStage) ||
            onSavedResponses ||
            checkSettings) && (
            <div className="mt-3 flex flex-wrap gap-2">
              {failedTarget && failedStage && (
                <Button size="sm" onClick={() => onSelect(failedTarget)}>
                  Open {failedStage.label}
                  <Icon name="chevron-right" className="h-3.5 w-3.5" />
                </Button>
              )}
              {onSavedResponses && (
                <Button size="sm" variant="quiet" onClick={onSavedResponses}>
                  Open saved outputs
                </Button>
              )}
              {checkSettings && (
                <Button size="sm" variant="quiet" onClick={checkSettings}>
                  Check model settings
                </Button>
              )}
            </div>
          )}
        </div>
      )}

      {running.length === 1 && (
        <section
          aria-label={paddlePaused ? "Paused" : "Running now"}
          className="mt-7 rounded-ui-lg border border-[color-mix(in_srgb,var(--ui-running)_40%,var(--ui-border))] bg-surface px-4 py-3.5"
          {...menuProps(running[0])}
        >
          <div className="flex items-center gap-2.5">
            <StatusDot status={paddlePaused ? "pending" : "running"} />
            <h3 className="min-w-0 text-sm font-semibold text-ink">
              {running[0].label}
            </h3>
            {running[0].provider && <Tag>{running[0].provider}</Tag>}
            {running[0].elapsed && (
              <span className="ml-auto text-xs tabular-nums text-ink-muted">
                {running[0].elapsed}
              </span>
            )}
          </div>
          <p
            className="mt-2.5 truncate rounded-ui-md bg-sunken px-3 py-2 font-mono text-xs text-ink-muted"
            title={running[0].line}
          >
            {running[0].line ?? "Waiting for the first update…"}
          </p>
          <div className="mt-3 flex flex-wrap gap-2">
            {running[0].target && (
              <Button size="sm" onClick={() => onSelect(running[0].target!)}>
                Open this step
                <Icon name="chevron-right" className="h-3.5 w-3.5" />
              </Button>
            )}
            {allowPassCancellation && running[0].passKey && (
              <Button
                size="sm"
                variant="quiet"
                disabled={stopping.has(running[0].passKey)}
                onClick={() => stop(running[0].passKey!)}
              >
                <Icon name="stop" className="h-3.5 w-3.5" />
                {stopping.has(running[0].passKey)
                  ? "Stopping…"
                  : "Stop this step"}
              </Button>
            )}
          </div>
        </section>
      )}

      {running.length > 1 && (
        <section aria-label="Running now" className="mt-7">
          <h3 className={eyebrow}>
            Still running · {running.length} of {total}
          </h3>
          <ul className="-mx-2.5 mt-2 space-y-px">
            {running.map((item) => (
              <li key={item.key}>
                <button
                  type="button"
                  disabled={!item.target}
                  onClick={() => item.target && onSelect(item.target)}
                  {...menuProps(item)}
                  className="grid w-full grid-cols-[7px_minmax(0,1fr)_auto] items-start gap-3 rounded-ui-md px-2.5 py-2 text-left transition-colors hover:bg-sunken focus-visible:-outline-offset-2"
                >
                  <span className="mt-[0.4375rem]">
                    <StatusDot status="running" />
                  </span>
                  <span className="grid min-w-0 gap-0.5">
                    <span className="text-sm text-ink">{item.label}</span>
                    {item.line && (
                      <span className="truncate font-mono text-xs text-ink-muted">
                        {item.line}
                      </span>
                    )}
                  </span>
                  <span className="text-xs tabular-nums text-ink-muted">
                    {item.elapsed}
                  </span>
                </button>
              </li>
            ))}
          </ul>
        </section>
      )}

      {!failed && active && running.length === 0 && (
        <p className="mt-7 text-sm text-ink-muted">
          {waiting > 0
            ? `${waiting} ${waiting === 1 ? "step is" : "steps are"} waiting for a free slot.`
            : pending.length > 0
              ? `${pending.length} ${pending.length === 1 ? "step hasn’t" : "steps haven’t"} started yet.`
              : "Waiting for the next step to start."}
        </p>
      )}

      {reviewRouting && (
        <ReviewRoutingCard routing={reviewRouting} className="mt-8" />
      )}
      <ContextMenu
        menu={menu}
        label={`Actions for ${menuItem?.label ?? "this step"}`}
      >
        {menuItem && (
          <MenuGroups
            groups={[
              [
                menuOpen && (
                  <MenuItem onSelect={() => onSelect(menuOpen)}>
                    Open this step
                  </MenuItem>
                ),
              ],
              [
                menuStop && (
                  <MenuItem
                    disabled={stopping.has(menuStop)}
                    onSelect={() => stop(menuStop)}
                  >
                    {stopping.has(menuStop) ? "Stopping…" : "Stop this step"}
                  </MenuItem>
                ),
              ],
            ]}
          />
        )}
      </ContextMenu>
    </div>
  );
}
