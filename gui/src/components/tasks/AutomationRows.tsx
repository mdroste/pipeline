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
import { relativeTime } from "../../lib/time";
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
export function activeGroup(state: string): Group {
  if (READY.has(state)) return "ready";
  const group = workStatus(state).group;
  return group === "finished" ? "attention" : group;
}

const future = (run: AutomationSummary) =>
  run.dueAt !== null && run.dueAt > Date.now() / 1000;

/** "12 min ago" on Active; "Finished Dec 14" on History. */
function when(run: AutomationSummary, history: boolean) {
  const at = relativeTime(run.updatedAt * 1000);
  return history ? `${workStatus(run.state, run.kind).label} ${at}` : at;
}

function Row({
  run,
  history,
  selected,
  onOpen,
  ...menu
}: {
  run: AutomationSummary;
  history: boolean;
  selected: boolean;
  onOpen: (ref: AutomationRef) => void;
  onContextMenu?: MouseEventHandler<HTMLElement>;
  onKeyDown?: KeyboardEventHandler<HTMLElement>;
}) {
  const line =
    run.reason || (future(run) ? `Starts ${taskTime(run.dueAt)}` : null);
  return (
    <button
      aria-pressed={selected}
      className={`task-list-row ${selected ? "is-selected" : ""}`}
      onClick={() => onOpen({ kind: run.kind, id: run.id })}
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
          {when(run, history)}
        </time>
      </div>
    </button>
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
  onOpen: (ref: AutomationRef) => void;
  onDelete: (run: AutomationSummary) => void;
}) {
  const menu = useContextMenu<AutomationSummary>();
  const target = menu.target;
  const row = (run: AutomationSummary) => (
    <Row
      key={`${run.kind}:${run.id}`}
      run={run}
      history={history}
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
                  <MenuItem
                    onSelect={() =>
                      onOpen({ kind: target.kind, id: target.id })
                    }
                  >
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
