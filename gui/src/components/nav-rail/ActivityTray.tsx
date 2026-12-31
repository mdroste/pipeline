import { useRef, useState } from "react";
import type { QueuedRun } from "../../lib/reviewTypes";
import Badge from "../../ui/Badge";
import EmptyState from "../../ui/EmptyState";
import { Icon } from "../../ui/icons";
import Popover from "../../ui/Popover";
import WorkStatus from "../../ui/WorkStatus";
import { plural } from "../../lib/format";
import ReviewRunList from "../ReviewRunList";
import { useWaitingBanners } from "../app/bannerSlot";
import { NavIcon } from "./NavRows";

export interface ActivityTrayProps {
  runs: QueuedRun[];
  runLimit: number;
  activeRunKey: string | null;
  unseenRuns: ReadonlySet<string>;
  workspaceActive: boolean;
  /** Every conversation with a response running, oldest first. */
  workspaceTurns?: readonly RunningConversation[];
  workspaceAttention: boolean;
  tasksAttention: boolean;
  onOpenRun?: (key: string) => void;
  onCancelRun?: (run: QueuedRun) => void;
  onDismissRuns?: (key?: string) => void;
  onConfigureRuns?: () => void;
  onOpenConversations?: () => void;
  /** Opens one conversation from the list of running responses. */
  onOpenConversation?: (sessionId: string) => void;
  onOpenAutomations?: () => void;
  onActivity?: () => void;
}

export interface RunningConversation {
  sessionId: string;
  title: string | null;
}

const NO_CONVERSATIONS: readonly RunningConversation[] = [];

/**
 * Everything live in one place: running and queued reviews, finished reviews
 * not yet opened, conversations waiting for approval, automation updates, and
 * app-wide notices waiting behind the banner on screen. It is a popover, not a
 * page; "All activity" opens the Activity page.
 */
export default function ActivityTray({
  compact = false,
  current = false,
  ...props
}: ActivityTrayProps & {
  compact?: boolean;
  /** The Activity page is open. */
  current?: boolean;
}) {
  const {
    runs,
    runLimit,
    activeRunKey,
    unseenRuns,
    workspaceActive,
    workspaceTurns = NO_CONVERSATIONS,
    workspaceAttention,
    tasksAttention,
    onOpenRun,
    onCancelRun,
    onDismissRuns,
    onConfigureRuns,
    onOpenConversations,
    onOpenConversation,
    onOpenAutomations,
    onActivity,
  } = props;
  const [open, setOpen] = useState(false);
  const anchor = useRef<HTMLButtonElement>(null);
  // The approval banner is already under "Needs you" below.
  const banners = useWaitingBanners();
  const notices = banners.waiting.filter(
    (banner) => banner.id !== "approval-waiting",
  );
  const responding = workspaceTurns.length || (workspaceActive ? 1 : 0);
  const running =
    runs.filter((run) => run.status === "running").length + responding;
  const queued = runs.filter((run) => run.status === "queued").length;
  const updates = unseenRuns.size + (tasksAttention ? 1 : 0) + notices.length;
  // What is happening, most pressing first. The row has room for one; the
  // control's name carries them all.
  const parts = [
    workspaceAttention && "Needs you",
    running > 0 && `${running} running`,
    queued > 0 && `${queued} queued`,
    updates > 0 && plural(updates, "update"),
  ].filter((part): part is string => Boolean(part));
  const live = parts.length > 0;
  const summary = parts.join(" · ");
  const attention =
    workspaceAttention ||
    tasksAttention ||
    runs.some(
      (run) =>
        unseenRuns.has(run.key) && (run.status === "failed" || run.partial),
    );
  const close = () => setOpen(false);
  const choose = (action?: () => void) => () => {
    close();
    action?.();
  };
  return (
    <>
      {compact ? (
        <NavIcon
          ref={anchor}
          icon="activity"
          label={summary ? `Activity: ${summary}` : "Activity"}
          current={current}
          aria-haspopup="dialog"
          aria-expanded={open}
          onClick={() => setOpen((value) => !value)}
        >
          {live && (
            <span className="nav-icon-mark">
              <Badge
                kind={attention ? "attention" : "running"}
                label={attention ? "needs you" : "running"}
              />
            </span>
          )}
        </NavIcon>
      ) : (
        <button
          ref={anchor}
          type="button"
          className="nav-row nav-activity"
          aria-label={summary ? `Activity: ${summary}` : "Activity"}
          aria-current={current ? "page" : undefined}
          aria-haspopup="dialog"
          aria-expanded={open}
          data-live={live || undefined}
          onClick={() => setOpen((value) => !value)}
        >
          {running > 0 ? (
            <span className="flex h-[18px] w-[18px] shrink-0 items-center justify-center">
              <WorkStatus state="running" size="row" label="" />
            </span>
          ) : (
            <Icon name="activity" />
          )}
          <span className="nav-row-label">Activity</span>
          {live && <span className="nav-activity-summary">{parts[0]}</span>}
        </button>
      )}
      <Popover
        open={open}
        onClose={close}
        anchorRef={anchor}
        label="Activity"
        side={compact ? "right" : "top"}
        align={compact ? "end" : "start"}
        width={304}
        className="p-1.5"
      >
        <div className="nav-activity-panel">
          {(workspaceAttention || tasksAttention) && (
            <>
              <div className="nav-activity-label">Needs you</div>
              {workspaceAttention && (
                <button
                  type="button"
                  className="nav-activity-item"
                  onClick={choose(onOpenConversations)}
                >
                  <Badge kind="attention" label="needs you" />A conversation
                  needs your approval
                </button>
              )}
              {tasksAttention && (
                <button
                  type="button"
                  className="nav-activity-item"
                  onClick={choose(onOpenAutomations)}
                >
                  <Badge kind="attention" label="Automation update" />
                  An automation has an update
                </button>
              )}
            </>
          )}
          {notices.length > 0 && (
            <>
              <div className="nav-activity-label">Notices</div>
              {notices.map((notice) => (
                <button
                  key={notice.id}
                  type="button"
                  className="nav-activity-item"
                  onClick={choose(() => banners.show(notice.id))}
                >
                  <Icon size="md" name="info" className="shrink-0" />
                  <span className="min-w-0 truncate">{notice.label}</span>
                </button>
              ))}
            </>
          )}
          {responding > 0 && (
            <>
              <div className="nav-activity-label">Conversations</div>
              {workspaceTurns.length ? (
                workspaceTurns.map((turn) => (
                  <button
                    key={turn.sessionId}
                    type="button"
                    className="nav-activity-item"
                    onClick={choose(
                      onOpenConversation
                        ? () => onOpenConversation(turn.sessionId)
                        : onOpenConversations,
                    )}
                  >
                    <WorkStatus state="running" size="row" label="" />
                    <span className="min-w-0 truncate">
                      {turn.title
                        ? `Responding in “${turn.title}”`
                        : "The assistant is responding"}
                    </span>
                  </button>
                ))
              ) : (
                <button
                  type="button"
                  className="nav-activity-item"
                  onClick={choose(onOpenConversations)}
                >
                  <WorkStatus state="running" size="row" label="" />
                  The assistant is responding
                </button>
              )}
            </>
          )}
          {onOpenRun && (
            <ReviewRunList
              runs={runs}
              limit={runLimit}
              activeRunKey={activeRunKey}
              unseen={unseenRuns}
              onOpen={(key) => {
                close();
                onOpenRun(key);
              }}
              onCancel={(run) => onCancelRun?.(run)}
              onDismiss={(key) => onDismissRuns?.(key)}
              onConfigure={
                onConfigureRuns ? choose(onConfigureRuns) : undefined
              }
            />
          )}
          {!live && !runs.length && (
            <div className="px-1">
              <EmptyState compact title="Nothing is running." />
            </div>
          )}
          <button
            type="button"
            className="nav-activity-all"
            onClick={choose(onActivity)}
          >
            All activity
            <Icon size="sm" name="arrow" />
          </button>
        </div>
      </Popover>
    </>
  );
}
