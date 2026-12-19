import WorkspaceMenu from "../WorkspaceMenu";
import { MenuGroups, MenuItem } from "../../ui/Menu";
import { ContextMenu, useContextMenu } from "../../ui/ContextMenu";
import { useEffect, useState } from "react";
import { taskClient } from "../../lib/taskClient";
import { stateLabel, taskTime } from "../../lib/taskPresentation";
import { type Schedule, type Trigger } from "../../lib/taskTypes";
import { confirmDialog } from "../DialogService";
import { Timing } from "./Timing";
import { describeTrigger, scheduledTime } from "./schedulePresentation";

/** The one action list for a schedule: its ⋯ menu and its right-click menu
 * show these items, in this order. */
function ScheduleMenuItems({
  schedule,
  busy,
  onOpenPrevious,
  onToggle,
  onEditTiming,
  onUseConversation,
  onDelete,
}: {
  schedule: Schedule;
  busy: boolean;
  /** Shown while the schedule waits for its previous run. */
  onOpenPrevious?: () => void;
  onToggle: () => void;
  /** Absent while the timing is open for editing. */
  onEditTiming?: () => void;
  onUseConversation: () => void;
  onDelete: () => void;
}) {
  return (
    <MenuGroups
      groups={[
        [
          onOpenPrevious && (
            <MenuItem onSelect={onOpenPrevious}>Open previous run</MenuItem>
          ),
        ],
        [
          <MenuItem disabled={busy} onSelect={onToggle}>
            {schedule.enabled ? "Pause" : "Resume"}
          </MenuItem>,
          onEditTiming && (
            <MenuItem disabled={busy} onSelect={onEditTiming}>
              Edit timing
            </MenuItem>
          ),
          schedule.scope.sessionId && (
            <MenuItem
              disabled={busy}
              description="Later runs use this conversation's current permissions, folder, and reviews. A changed connection needs a new schedule."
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
}: {
  schedule: Schedule;
  onUpdated: () => void;
  onError: (error: string) => void;
  onOpenRun?: (id: string) => void | Promise<void>;
}) {
  const [editing, setEditing] = useState(false);
  const [trigger, setTrigger] = useState(schedule.trigger);
  const [busy, setBusy] = useState(false);
  async function update(
    enabled: boolean,
    value: Trigger | null = null,
    refresh = false,
  ) {
    setBusy(true);
    try {
      await taskClient.updateSchedule(schedule, enabled, value, refresh);
      setEditing(false);
      onUpdated();
    } catch (e) {
      onError(String(e));
    } finally {
      setBusy(false);
    }
  }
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
    if (!confirmed) return;
    setBusy(true);
    try {
      await taskClient.deleteSchedule(schedule);
      onUpdated();
    } catch (e) {
      onError(String(e));
    } finally {
      setBusy(false);
    }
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
  const nextTime =
    schedule.trigger.kind === "calendar" && schedule.nextDueAt != null
      ? `${scheduledTime(schedule.nextDueAt, schedule.trigger.timezone)} · ${schedule.trigger.timezone}`
      : taskTime(schedule.nextDueAt);
  const watching = schedule.trigger.kind === "event" ? schedule.trigger : null;
  // An event schedule with nothing waiting has no next run to hold.
  const held =
    schedule.enabled &&
    schedule.blockingRun &&
    (!watching || schedule.pendingEvent) &&
    (schedule.nextDueAt ?? 0) * 1000 <= clock
      ? schedule.blockingRun
      : null;
  const openPrevious =
    held && onOpenRun
      ? () => {
          void Promise.resolve(onOpenRun(held.id)).catch((e) =>
            onError(String(e)),
          );
        }
      : undefined;
  const editTiming = () => {
    setTrigger(schedule.trigger);
    setEditing(true);
  };
  const menu = useContextMenu<Schedule>();
  const items = (
    <ScheduleMenuItems
      schedule={schedule}
      busy={busy}
      onOpenPrevious={openPrevious}
      onToggle={() => void update(!schedule.enabled)}
      onEditTiming={editing ? undefined : editTiming}
      onUseConversation={() => void update(schedule.enabled, null, true)}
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
          className="task-section-heading"
          onKeyDown={(event) => menu.onMenuKey(schedule, event)}
        >
          <div>
            <h3>{schedule.name}</h3>
            <p className="task-muted">
              {describeTrigger(schedule.trigger, schedule.scope.projectName)}
              {!watching && schedule.scope.projectName
                ? ` · ${schedule.scope.projectName}`
                : ""}
            </p>
            {(!watching ||
              held ||
              !schedule.enabled ||
              schedule.pendingEvent) && (
              <p className="task-muted">
                {held
                  ? `Waiting for the previous run · ${stateLabel(held.state)}`
                  : !schedule.enabled
                    ? "Paused"
                    : watching && schedule.pendingEvent
                      ? `Next run ${nextTime} · ${schedule.pendingEvent.summary}`
                      : `Next run ${nextTime}`}
              </p>
            )}
          </div>
          <div className="task-actions">
            {openPrevious && (
              <button
                className="ui-button ui-button--sm"
                onClick={openPrevious}
              >
                Open previous run
              </button>
            )}
            <button
              className="ui-button ui-button--sm"
              disabled={busy}
              onClick={() => void update(!schedule.enabled)}
            >
              {schedule.enabled ? "Pause" : "Resume"}
            </button>
            {!editing && (
              <button
                className="ui-button ui-button--sm"
                disabled={busy}
                onClick={editTiming}
              >
                Edit timing
              </button>
            )}
            <WorkspaceMenu label={`Actions for ${schedule.name}`}>
              {items}
            </WorkspaceMenu>
          </div>
        </div>
        {editing && (
          <>
            <Timing
              recurringOnly
              value={trigger}
              onChange={setTrigger}
              workspaceId={schedule.scope.workspaceId}
            />
            <button
              className="ui-button ui-button--primary"
              disabled={
                busy || trigger.kind === "now" || trigger.kind === "once"
              }
              onClick={() => void update(schedule.enabled, trigger)}
            >
              Save schedule
            </button>
            <button
              className="ui-button"
              disabled={busy}
              onClick={() => {
                setTrigger(schedule.trigger);
                setEditing(false);
              }}
            >
              Cancel
            </button>
          </>
        )}
      </article>
      <ContextMenu menu={menu} label={`Actions for ${schedule.name}`}>
        {items}
      </ContextMenu>
    </>
  );
}
