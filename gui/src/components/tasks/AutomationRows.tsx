/**
 * The Automations list rows. Active groups rows by what they need from the
 * researcher, in the order of GROUPS, each newest first. History stays newest
 * first. Every row shows its type and project, its status, and when it last
 * changed. A row's second line is its own reason, or when a scheduled start is
 * still ahead, that time; rows never invent a reason. A right-click or the menu
 * key offers what the row's pane does in its state.
 */
import useLoaded from "../../hooks/useLoaded";
import { ContextMenu, useContextMenu } from "../../ui/ContextMenu";
import { MenuGroups, MenuItem } from "../../ui/Menu";
import { type KeyboardEventHandler, type MouseEventHandler } from "react";
import ListRow from "../../ui/ListRow";
import { taskTime } from "../../lib/taskPresentation";
import { GROUP_LABELS, workStatus } from "../../lib/workStatus";
import {
  automationClient,
  automationTypeLabel,
  type AutomationRef,
  type AutomationSummary,
} from "../../lib/automationClient";
import { conversationOf, rowControls, type RowControl } from "./rowActions";

const GROUPS = ["attention", "running", "waiting", "ready"] as const;
type Group = (typeof GROUPS)[number];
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
  return (
    <ListRow
      title={run.name}
      meta={[automationTypeLabel(run), run.projectName]
        .filter(Boolean)
        .join(" · ")}
      line={
        run.reason || (future(run) ? `Starts ${taskTime(run.dueAt)}` : null)
      }
      state={run.state}
      time={run.updatedAt * 1000}
      current={selected}
      onClick={(event) => onOpen(run, event.detail === 0)}
      {...menu}
    />
  );
}

/** What the pane of this automation offers, in the pane's words and order. */
function RowMenuItems({
  run,
  history,
  onOpen,
  onControl,
  onConversation,
  onDelete,
}: {
  run: AutomationSummary;
  history: boolean;
  onOpen: () => void;
  onControl: (run: AutomationSummary, action: RowControl) => void;
  onConversation?: (session: string) => void;
  onDelete: (run: AutomationSummary) => void;
}) {
  // A list row doesn't say which conversation it belongs to.
  const { value: session } = useLoaded(
    onConversation ? `${run.kind}:${run.id}` : null,
    () => automationClient.get(run).then(conversationOf),
  );
  const controls = history ? [] : rowControls(run.kind, run.state);
  const control = (action: RowControl, label: string) =>
    controls.includes(action) && (
      <MenuItem onSelect={() => onControl(run, action)}>{label}</MenuItem>
    );
  return (
    <MenuGroups
      groups={[
        [<MenuItem onSelect={onOpen}>Open</MenuItem>],
        [
          control("pause", "Pause"),
          control("resume", "Resume"),
          control("stop", "Stop"),
          onConversation && (
            <MenuItem
              disabled={!session}
              onSelect={() => session && onConversation(session)}
            >
              Open conversation
            </MenuItem>
          ),
        ],
        [
          history && (
            <MenuItem danger onSelect={() => onDelete(run)}>
              Delete…
            </MenuItem>
          ),
        ],
      ]}
    />
  );
}

export default function AutomationRows({
  runs,
  history,
  selected,
  onOpen,
  ...actions
}: {
  runs: AutomationSummary[];
  history: boolean;
  selected: AutomationRef | null;
  onOpen: (run: AutomationSummary, keyboard: boolean) => void;
  onControl: (run: AutomationSummary, action: RowControl) => void;
  onConversation?: (session: string) => void;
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
      onContextMenu={menu.onContextMenu(run)}
      onKeyDown={(event) => menu.onMenuKey(run, event)}
    />
  );
  return (
    <>
      {history
        ? runs.map(row)
        : GROUPS.map((group) => {
            const members = runs.filter(
              (run) => activeGroup(run.state) === group,
            );
            return members.length ? (
              <div
                key={group}
                role="group"
                className="ui-list-group"
                aria-label={GROUP_LABELS[group]}
              >
                <h2 className="ui-list-heading">{GROUP_LABELS[group]}</h2>
                {members.map(row)}
              </div>
            ) : null;
          })}
      <ContextMenu
        menu={menu}
        label={`Actions for ${target ? target.name : "automation"}`}
      >
        {target && (
          <RowMenuItems
            run={target}
            history={history}
            onOpen={() => onOpen(target, !menu.point)}
            {...actions}
          />
        )}
      </ContextMenu>
    </>
  );
}
