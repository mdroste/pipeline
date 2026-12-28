/**
 * The Automations list rows. Active groups rows by what they need from the
 * researcher: Needs you, Running, Waiting and scheduled, Ready to start, in
 * that order, each newest first. History stays newest first. Every row shows
 * its type and project, its status, and a right-aligned time. A row's second
 * line is its own reason, or when a scheduled start is still ahead, that
 * time; rows never invent a reason. A row on History has a right-click menu
 * that opens or deletes it.
 */
import { ContextMenu, useContextMenu } from "../../ui/ContextMenu";
import { MenuGroups, MenuItem } from "../../ui/Menu";
import { type KeyboardEventHandler, type MouseEventHandler } from "react";
import Tooltip from "../../ui/Tooltip";
import { dateTimeLabel, relativeTime } from "../../lib/time";
import { taskTime } from "../../lib/taskPresentation";
import { workStatus } from "../../lib/workStatus";
import {
  automationTypeLabel,
  type AutomationRef,
  type AutomationSummary,
} from "../../lib/automationClient";
import { Status } from "./shared";

type Group = "attention" | "running" | "waiting" | "ready";
const GROUPS: [Group, string][] = [
  ["attention", "Needs you"],
  ["running", "Running"],
  ["waiting", "Waiting and scheduled"],
  ["ready", "Ready to start"],
];
const READY = new Set(["draft", "ready"]);

/** The Active group of a row's state. Finished states, which belong in
 *  History, read as needing attention if one appears here. */
function activeGroup(state: string): Group {
  if (READY.has(state)) return "ready";
  const group = workStatus(state).group;
  return group === "finished" ? "attention" : group;
}

const future = (run: AutomationSummary) =>
  run.dueAt !== null && run.dueAt > Date.now() / 1000;

function Row({
  run,
  selected,
  onOpen,
  ...menu
}: {
  run: AutomationSummary;
  selected: boolean;
  onOpen: (run: AutomationSummary, keyboard: boolean) => void;
  onContextMenu?: MouseEventHandler<HTMLElement>;
  onKeyDown?: KeyboardEventHandler<HTMLElement>;
}) {
  const line =
    run.reason || (future(run) ? `Starts ${taskTime(run.dueAt)}` : null);
  return (
    <Tooltip label={dateTimeLabel(run.updatedAt * 1000)}>
      <button
        type="button"
        aria-pressed={selected}
        className={`task-list-row ${selected ? "is-selected" : ""}`}
        onClick={(event) => onOpen(run, event.detail === 0)}
        {...menu}
      >
        <div>
          <strong>{run.name}</strong>
          <small className="task-muted">
            {automationTypeLabel(run)}
            {run.projectName ? ` · ${run.projectName}` : ""}
          </small>
          {line && <span>{line}</span>}
        </div>
        <div className="task-list-row-end">
          <Status state={run.state} />
          <time
            className="task-muted"
            dateTime={new Date(run.updatedAt * 1000).toISOString()}
          >
            {relativeTime(run.updatedAt * 1000)}
          </time>
        </div>
      </button>
    </Tooltip>
  );
}

export default function AutomationRows({
  runs,
  history,
  selected,
  onOpen,
  onDelete,
}: {
  runs: AutomationSummary[];
  history: boolean;
  selected: AutomationRef | null;
  onOpen: (run: AutomationSummary, keyboard: boolean) => void;
  onDelete: (run: AutomationSummary) => void;
}) {
  const menu = useContextMenu<AutomationSummary>();
  const target = menu.target;
  const row = (run: AutomationSummary) => (
    <Row
      key={`${run.kind}:${run.id}`}
      run={run}
      selected={selected?.kind === run.kind && selected.id === run.id}
      onOpen={onOpen}
      {...(history
        ? {
            onContextMenu: menu.onContextMenu(run),
            onKeyDown: (event) => menu.onMenuKey(run, event),
          }
        : {})}
    />
  );
  if (history)
    return (
      <>
        {runs.map(row)}
        <ContextMenu
          menu={menu}
          label={`Actions for ${target ? target.name : "automation"}`}
        >
          {target && (
            <MenuGroups
              groups={[
                [
                  <MenuItem onSelect={() => onOpen(target, !menu.point)}>
                    Open
                  </MenuItem>,
                ],
                [
                  <MenuItem danger onSelect={() => onDelete(target)}>
                    Delete…
                  </MenuItem>,
                ],
              ]}
            />
          )}
        </ContextMenu>
      </>
    );
  return (
    <>
      {GROUPS.map(([group, label]) => {
        const members = runs.filter((run) => activeGroup(run.state) === group);
        return members.length ? (
          <div
            key={group}
            role="group"
            className="task-group"
            aria-label={`${label} · ${members.length}`}
          >
            <h2 className="task-group-heading">
              {label} · {members.length}
            </h2>
            {members.map(row)}
          </div>
        ) : null;
      })}
    </>
  );
}
