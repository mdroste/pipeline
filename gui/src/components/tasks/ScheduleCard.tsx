import WorkspaceMenu from "../WorkspaceMenu";
import { MenuGroups, MenuItem } from "../../ui/Menu";
import { ContextMenu, useContextMenu } from "../../ui/ContextMenu";
import { useEffect, useState } from "react";
import { taskClient } from "../../lib/taskClient";
import { stateLabel, taskTime } from "../../lib/taskPresentation";
import { type Schedule } from "../../lib/taskTypes";
import { confirmDialog } from "../DialogService";
import PastRuns from "./PastRuns";
import ScheduleEditor from "./ScheduleEditor";
import { describeTrigger, scheduledTime } from "./schedulePresentation";
import { workbenchErrorMessage } from "../../lib/workbenchError";

/** The one action list for a schedule: its ⋯ menu and its right-click menu
 * show these items, in this order. */
function ScheduleMenuItems({
  schedule,
  busy,
  onOpenPrevious,
  onRunNow,
  onPastRuns,
  onToggle,
  onEdit,
  onUseConversation,
  onDelete,
}: {
  schedule: Schedule;
  busy: boolean;
  /** Shown while the schedule waits for its previous run. */
  onOpenPrevious?: () => void;
  onRunNow: () => void;
  onPastRuns: () => void;
  onToggle: () => void;
  /** Absent while the schedule is open for editing. */
  onEdit?: () => void;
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
          <MenuItem
            disabled={busy || !!schedule.blockingRun}
            onSelect={onRunNow}
          >
            Run now
          </MenuItem>,
          <MenuItem onSelect={onPastRuns}>Past runs</MenuItem>,
        ],
        [
          <MenuItem disabled={busy} onSelect={onToggle}>
            {schedule.enabled ? "Pause" : "Resume"}
          </MenuItem>,
          onEdit && (
            <MenuItem disabled={busy} onSelect={onEdit}>
              Edit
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
  onDirtyChange,
}: {
  schedule: Schedule;
  onUpdated: () => void;
  onError: (error: string) => void;
  onOpenRun?: (id: string) => void | Promise<void>;
  /** Whether leaving would lose edits to this schedule. */
  onDirtyChange?: (dirty: boolean) => void;
}) {
  const [editing, setEditing] = useState(false);
  const [showRuns, setShowRuns] = useState(false);
  const [busy, setBusy] = useState(false);
  async function act(action: () => Promise<unknown>) {
    setBusy(true);
    try {
      await action();
      onUpdated();
    } catch (e) {
      onError(workbenchErrorMessage(e));
    } finally {
      setBusy(false);
    }
  }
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
  const openRun = (id: string) => {
    void Promise.resolve(onOpenRun?.(id)).catch((e) =>
      onError(workbenchErrorMessage(e)),
    );
  };
  const openPrevious = held && onOpenRun ? () => openRun(held.id) : undefined;
  const last = schedule.lastRun;
  const menu = useContextMenu<Schedule>();
  const items = (
    <ScheduleMenuItems
      schedule={schedule}
      busy={busy}
      onOpenPrevious={openPrevious}
      onRunNow={runNow}
      onPastRuns={() => setShowRuns(true)}
      onToggle={() => void update(!schedule.enabled)}
      onEdit={editing ? undefined : () => setEditing(true)}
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
            {last && (
              <button
                type="button"
                className="ui-button ui-button--link ui-button--sm"
                aria-expanded={showRuns}
                onClick={() => setShowRuns(!showRuns)}
              >
                Last run {taskTime(last.updatedAt)} · {stateLabel(last.state)}
              </button>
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
            {!schedule.blockingRun && (
              <button
                className="ui-button ui-button--sm"
                disabled={busy}
                onClick={runNow}
              >
                Run now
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
                onClick={() => setEditing(true)}
              >
                Edit
              </button>
            )}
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
              setEditing(false);
              onUpdated();
            }}
            onClose={() => setEditing(false)}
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
