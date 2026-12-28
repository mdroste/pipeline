import useAction from "../../hooks/useAction";
import WorkspaceMenu from "../WorkspaceMenu";
import { MenuGroups, MenuItem } from "../../ui/Menu";
import { ContextMenu, useContextMenu } from "../../ui/ContextMenu";
import { useEffect, useRef, useState } from "react";
import Button from "../../ui/Button";
import { Icon } from "../../ui/icons";
import { taskClient } from "../../lib/taskClient";
import { stateLabel } from "../../lib/taskPresentation";
import { type Schedule } from "../../lib/taskTypes";
import { confirmDialog } from "../DialogService";
import PastRuns from "./PastRuns";
import ScheduleEditor from "./ScheduleEditor";
import {
  occurrenceTime,
  scheduledTime,
  scheduleTiming,
} from "./schedulePresentation";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import "./ScheduleCard.css";

/** The one action list for a schedule: its ⋯ menu and its right-click menu
 * show these items, in this order. */
function ScheduleMenuItems({
  schedule,
  busy,
  showRuns,
  onRunNow,
  onPastRuns,
  onUseConversation,
  onDelete,
}: {
  schedule: Schedule;
  busy: boolean;
  showRuns: boolean;
  onRunNow: () => void;
  onPastRuns: () => void;
  onUseConversation: () => void;
  onDelete: () => void;
}) {
  return (
    <MenuGroups
      groups={[
        [
          <MenuItem
            disabled={busy || !!schedule.blockingRun}
            description={
              schedule.blockingRun
                ? "The previous run is still open."
                : undefined
            }
            onSelect={onRunNow}
          >
            Run now
          </MenuItem>,
          <MenuItem onSelect={onPastRuns}>
            {showRuns ? "Hide past runs" : "Past runs"}
          </MenuItem>,
        ],
        [
          schedule.scope.sessionId && (
            <MenuItem
              disabled={busy}
              description={
                <span className="block max-w-72 whitespace-normal">
                  Updates permissions, folder and review settings for future
                  runs. A different connection needs a new schedule.
                </span>
              }
              onSelect={onUseConversation}
            >
              Use current conversation settings
            </MenuItem>
          ),
        ],
        [
          <MenuItem danger disabled={busy} onSelect={onDelete}>
            Delete schedule…
          </MenuItem>,
        ],
      ]}
    />
  );
}

export default function ScheduleCard({
  schedule,
  onUpdated,
  onError,
  onOpenRun,
  onDirtyChange,
}: {
  schedule: Schedule;
  onUpdated: () => void;
  onError: (error: string) => void;
  onOpenRun?: (id: string) => void | Promise<void>;
  /** Whether leaving would lose edits to this schedule. */
  onDirtyChange?: (dirty: boolean) => void;
}) {
  const editButton = useRef<HTMLButtonElement>(null);
  const [editing, setEditing] = useState(false);
  const [showRuns, setShowRuns] = useState(false);
  const closeEditor = () => {
    setEditing(false);
    editButton.current?.focus();
  };
  const { busy, run } = useAction(onError);
  const act = (action: () => Promise<unknown>) =>
    run(async () => {
      await action();
      onUpdated();
    });
  const update = (enabled: boolean, refresh = false) =>
    act(() => taskClient.updateSchedule(schedule, enabled, null, refresh));
  const runNow = () => void act(() => taskClient.runSchedule(schedule));
  async function remove() {
    const confirmed = await confirmDialog(
      "No further runs will start. Past runs stay in History, and a run in progress keeps going.",
      {
        title: `Delete ${schedule.name}?`,
        confirmLabel: "Delete schedule",
        cancelLabel: "Keep schedule",
        destructive: true,
      },
    );
    if (confirmed) await act(() => taskClient.deleteSchedule(schedule));
  }
  const [clock, setClock] = useState(Date.now);
  useEffect(() => {
    let timer: number | undefined;
    const refresh = () => {
      window.clearTimeout(timer);
      const now = Date.now();
      setClock(now);
      const remaining = (schedule.nextDueAt ?? 0) * 1000 - now;
      if (schedule.enabled && schedule.blockingRun && remaining > 0)
        timer = window.setTimeout(refresh, Math.min(remaining, 2147483647));
    };
    refresh();
    window.addEventListener("focus", refresh);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener("focus", refresh);
    };
  }, [schedule.enabled, schedule.nextDueAt, schedule.blockingRun]);
  const { description, next, held, pending, zone } = scheduleTiming(
    schedule,
    clock,
  );
  const openRun = async (id: string) => {
    try {
      await onOpenRun?.(id);
    } catch (cause) {
      onError(workbenchErrorMessage(cause));
    }
  };
  const last = schedule.lastRun;
  const toggleRuns = () => setShowRuns((visible) => !visible);
  const menu = useContextMenu<Schedule>();
  const items = (
    <ScheduleMenuItems
      schedule={schedule}
      busy={busy}
      showRuns={showRuns}
      onRunNow={runNow}
      onPastRuns={toggleRuns}
      onUseConversation={() => void update(schedule.enabled, true)}
      onDelete={() => void remove()}
    />
  );
  return (
    <>
      <article
        className="task-schedule"
        onContextMenu={menu.onContextMenu(schedule)}
      >
        <div
          className="schedule-summary"
          onKeyDown={(event) => menu.onMenuKey(schedule, event)}
        >
          <div className="schedule-identity">
            <h3 aria-label={schedule.name}>
              <Button
                ref={editButton}
                className="schedule-name"
                size="sm"
                variant="quiet"
                align="start"
                aria-label={`Edit ${schedule.name}`}
                aria-expanded={editing}
                tooltip={editing ? undefined : "Edit schedule"}
                disabled={busy}
                onClick={() => setEditing(true)}
              >
                <span>{schedule.name}</span>
                <Icon
                  size="sm"
                  name={editing ? "chevron-down" : "chevron-right"}
                />
              </Button>
            </h3>
            {description && (
              <span className="schedule-meta">{description}</span>
            )}
          </div>
          <div className="schedule-timing">
            <span className="schedule-next">
              {held ? `${next} · ${stateLabel(held.state)}` : next}
            </span>
            {pending && (
              <span className="schedule-meta">{pending.summary}</span>
            )}
            {held && onOpenRun && (
              <Button
                className="schedule-previous"
                size="sm"
                align="start"
                variant="link"
                onClick={() => void openRun(held.id)}
              >
                Open previous run
              </Button>
            )}
            {last && last.id !== held?.id && (
              <Button
                className="schedule-last"
                size="sm"
                align="start"
                variant="quiet"
                aria-expanded={showRuns}
                tooltip={`${showRuns ? "Hide" : "Show"} past runs · ${occurrenceTime(last.updatedAt, zone)}`}
                onClick={toggleRuns}
              >
                Last run {scheduledTime(last.updatedAt, zone)} ·{" "}
                {stateLabel(last.state)}
              </Button>
            )}
            {!last && !held && (
              <span className="schedule-meta">
                {schedule.blockingRun
                  ? `Last run · ${stateLabel(schedule.blockingRun.state)}`
                  : "No runs yet"}
              </span>
            )}
          </div>
          <div className="schedule-actions">
            <Button
              size="sm"
              disabled={busy}
              onClick={() => void update(!schedule.enabled)}
            >
              {schedule.enabled ? "Pause" : "Resume"}
            </Button>
            <WorkspaceMenu label={`Actions for ${schedule.name}`}>
              {items}
            </WorkspaceMenu>
          </div>
        </div>
        {showRuns && (
          <PastRuns
            scheduleId={schedule.id}
            revision={`${last?.id}:${last?.state}`}
            onOpen={openRun}
          />
        )}
        {editing && (
          <ScheduleEditor
            schedule={schedule}
            onSaved={() => {
              closeEditor();
              onUpdated();
            }}
            onClose={closeEditor}
            onDirtyChange={onDirtyChange}
          />
        )}
      </article>
      <ContextMenu menu={menu} label={`Actions for ${schedule.name}`}>
        {items}
      </ContextMenu>
    </>
  );
}
