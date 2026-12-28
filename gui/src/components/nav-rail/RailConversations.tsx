import { useState } from "react";
import type { WorkbenchSession } from "../../lib/workbench/sessionTypes";
import Badge from "../../ui/Badge";
import { ContextMenu, useContextMenu } from "../../ui/ContextMenu";
import EmptyState from "../../ui/EmptyState";
import IconButton from "../../ui/IconButton";
import { Icon } from "../../ui/icons";
import {
  AutomationFilesDialog,
  ConversationMenu,
  ConversationMenuItems,
  type ConversationActions,
} from "../WorkspaceConversationActions";
import { NavChild } from "./NavRows";

/** Conversations listed before "All conversations"; the open one always stays listed. */
const SHOWN_SESSIONS = 3;

type Running = { sessionId: string; waiting: number };

const runningBadge = (running: readonly Running[]) => {
  const waiting = running.some((item) => item.waiting);
  return (
    <Badge
      kind={waiting ? "attention" : "running"}
      label={waiting ? "Needs your approval" : "Responding"}
    />
  );
};

/**
 * The sidebar's short list of conversations, under a project's sections or for
 * conversations with no project. It shows the most recent few and always the
 * open one. A project's "All conversations" opens the project's conversation list;
 * without `onShowAll`, the list grows in place.
 */
export default function RailConversations({
  label,
  sessions,
  hasOlderSessions = false,
  onLoadOlderSessions,
  sessionId,
  chatOpen,
  background,
  disabled,
  onSelectSession,
  onCreateSession,
  onShowAll,
  showAllCurrent = false,
  conversationActions,
}: {
  label: string;
  sessions: WorkbenchSession[];
  hasOlderSessions?: boolean;
  onLoadOlderSessions?: () => void;
  sessionId: string | null;
  /** The open conversation fills the page instead of sitting beside a view. */
  chatOpen: boolean;
  background: readonly Running[] | null;
  disabled: boolean;
  onSelectSession: (id: string) => void;
  onCreateSession: () => void;
  onShowAll?: () => void;
  /** The complete list that "All conversations" opens is on screen. */
  showAllCurrent?: boolean;
  conversationActions: (session: WorkbenchSession) => ConversationActions;
}) {
  const [expanded, setExpanded] = useState(false);
  const rowMenu = useContextMenu<WorkbenchSession>();
  const menuSession = rowMenu.target;
  const [filesFor, setFilesFor] = useState<string | null>(null);
  const listed =
    expanded && !onShowAll
      ? sessions
      : sessions.filter(
          (session, index) =>
            index < SHOWN_SESSIONS || session.id === sessionId,
        );
  // A reply running in a conversation past the short list still shows.
  const unlisted = (background ?? []).filter(
    (item) =>
      item.sessionId !== sessionId &&
      !listed.some((session) => session.id === item.sessionId),
  );
  const total = `${sessions.length}${hasOlderSessions ? "+" : ""}`;
  return (
    <>
      <div className="nav-label">
        <span>{label}</span>
        <IconButton
          size="sm"
          label="New conversation"
          tooltipSide="right"
          disabled={disabled}
          onClick={onCreateSession}
        >
          <Icon name="plus" className="h-3.5 w-3.5" />
        </IconButton>
      </div>
      <nav aria-label="Conversations" className="nav-slot">
        {!sessions.length && (
          <div className="px-1">
            <EmptyState compact title="No conversations yet." />
          </div>
        )}
        {listed.map((session) => {
          const running = background?.find(
            (item) => item.sessionId === session.id,
          );
          return (
            <div
              key={session.id}
              className="nav-session"
              onContextMenu={
                disabled ? undefined : rowMenu.onContextMenu(session)
              }
            >
              <NavChild
                label={session.title}
                current={
                  session.id !== sessionId ? false : chatOpen ? true : "open"
                }
                disabled={disabled}
                onClick={() => onSelectSession(session.id)}
                suffix={
                  running ? (
                    runningBadge([running])
                  ) : session.archivedAt ? (
                    <span className="sr-only">Archived</span>
                  ) : undefined
                }
              />
              <span className="nav-session-menu">
                <ConversationMenu
                  session={session}
                  disabled={disabled}
                  {...conversationActions(session)}
                />
              </span>
            </div>
          );
        })}
        {onShowAll
          ? (sessions.length > 0 || hasOlderSessions) && (
              <NavChild
                quiet
                label={`All conversations · ${total}`}
                current={showAllCurrent}
                disabled={disabled}
                onClick={onShowAll}
                suffix={unlisted.length ? runningBadge(unlisted) : undefined}
              />
            )
          : (listed.length < sessions.length ||
              expanded ||
              hasOlderSessions) && (
              <NavChild
                quiet
                label={expanded ? "Show fewer" : `Show more · ${total}`}
                aria-expanded={expanded}
                onClick={() => setExpanded((value) => !value)}
                suffix={
                  !expanded && unlisted.length
                    ? runningBadge(unlisted)
                    : undefined
                }
              />
            )}
        {!onShowAll && expanded && hasOlderSessions && (
          <NavChild
            quiet
            label="Show older conversations"
            onClick={() => onLoadOlderSessions?.()}
          />
        )}
      </nav>
      {menuSession && (
        <ContextMenu menu={rowMenu} label={`Actions for ${menuSession.title}`}>
          <ConversationMenuItems
            session={menuSession}
            onOpen={() => onSelectSession(menuSession.id)}
            onShowAutomationFiles={() => setFilesFor(menuSession.id)}
            {...conversationActions(menuSession)}
          />
        </ContextMenu>
      )}
      {filesFor && (
        <AutomationFilesDialog
          sessionId={filesFor}
          onClose={() => setFilesFor(null)}
        />
      )}
    </>
  );
}
