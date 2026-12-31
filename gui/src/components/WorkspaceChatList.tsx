import useConversationIndex from "../hooks/useConversationIndex";
import SegmentedControl from "../ui/SegmentedControl";
// Chat lists share the active Workspace's session actions and paged metadata.
// A separate outlet lets the project pane retain its editors while the list is open.
import {
  createContext,
  useContext,
  useMemo,
  useState,
  type ComponentProps,
  type ReactNode,
} from "react";
import type { WorkbenchSession } from "../lib/workbench/sessionTypes";
import {
  AutomationFilesDialog,
  ConversationMenu,
  ConversationMenuItems,
} from "./WorkspaceConversationActions";
import { ContextMenu, useContextMenu } from "../ui/ContextMenu";
import Badge from "../ui/Badge";
import EmptyState from "../ui/EmptyState";
import ListRow from "../ui/ListRow";
import Notice from "../ui/Notice";
import Spinner from "../ui/Spinner";
import Button from "../ui/Button";
import TextField from "../ui/TextField";

export const ProjectChatsContext = createContext<ReactNode>(null);
export function ProjectChatsOutlet({ fallback }: { fallback: ReactNode }) {
  return useContext(ProjectChatsContext) ?? fallback;
}
type Actions = Omit<
  ComponentProps<typeof ConversationMenu>,
  "session" | "disabled"
>;

/**
 * A project's conversations: the Conversations section of the project. The
 * loaded pages list without a search; a search reads the conversation index,
 * so it also finds conversations on pages not loaded yet.
 */
export default function WorkspaceChatList({
  sessions,
  workspaceId,
  sessionId,
  hasOlderSessions,
  onLoadOlderSessions,
  disabled = false,
  showArchived = false,
  onArchived,
  onSelectSession,
  onCreateSession,
  conversationActions,
  background,
}: {
  sessions: WorkbenchSession[];
  workspaceId?: string | null;
  sessionId?: string | null;
  hasOlderSessions?: boolean;
  onLoadOlderSessions?: () => void;
  disabled?: boolean;
  showArchived?: boolean;
  onArchived?: (value: boolean) => void;
  onSelectSession: (id: string) => void;
  onCreateSession?: () => void;
  conversationActions?: (session: WorkbenchSession) => Actions;
  /** Conversations other than the open one with a response running. */
  background?: readonly { sessionId: string; waiting: number }[] | null;
}) {
  const [query, setQuery] = useState("");
  // Approvals waiting in each conversation with a response running.
  const running = new Map(
    (background ?? []).map((item) => [item.sessionId, item.waiting]),
  );
  const rowMenu = useContextMenu<WorkbenchSession>();
  const menuSession = rowMenu.target;
  const [filesFor, setFilesFor] = useState<string | null>(null);
  const project =
    workspaceId === undefined ? sessions[0]?.workspaceId : workspaceId;
  const searching = Boolean(query.trim());
  const index = useConversationIndex({
    enabled: searching,
    archived: showArchived,
    query,
    unfiled: !project,
    workspaceId: project,
  });
  const byId = useMemo(
    () => new Map(sessions.map((s) => [s.id, s])),
    [sessions],
  );
  const listed = searching
    ? index.conversations.map(({ session }) => byId.get(session.id) ?? session)
    : sessions.filter((s) => Boolean(s.archivedAt) === showArchived);
  return (
    <section aria-label="Conversations" className="space-y-3">
      <div
        className="flex flex-wrap items-center gap-2"
        role="group"
        aria-label="Conversation controls"
      >
        <TextField
          type="search"
          label="Search conversations"
          hideLabel
          className="min-w-0 flex-1"
          placeholder="Search conversations…"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
        {onArchived && (
          <SegmentedControl
            label="Show conversations"
            disabled={disabled}
            value={showArchived ? "archived" : "current"}
            onChange={(value) => onArchived(value === "archived")}
            options={[
              { value: "current", label: "Current" },
              { value: "archived", label: "Archived" },
            ]}
          />
        )}
        {onCreateSession && (
          <Button disabled={disabled} onClick={onCreateSession}>
            New conversation
          </Button>
        )}
      </div>
      {listed.length > 0 && (
        <ul className="ui-list">
          {listed.map((session) => {
            const loaded = byId.get(session.id);
            const current = session.id === sessionId;
            const waiting = running.get(session.id);
            return (
              <li
                key={session.id}
                onContextMenu={
                  conversationActions && loaded && !disabled
                    ? rowMenu.onContextMenu(loaded)
                    : undefined
                }
              >
                <ListRow
                  level={3}
                  title={session.title}
                  meta={[
                    current ? "Open now" : null,
                    loaded?.draft?.trim() ? "Unsent draft" : null,
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                  line={
                    waiting !== undefined && (
                      <Badge
                        showLabel
                        kind={waiting ? "attention" : "running"}
                        label={
                          waiting ? "Waiting for your approval" : "Responding"
                        }
                      />
                    )
                  }
                  time={session.updatedAt}
                  disabled={disabled}
                  aria-current={current ? "true" : undefined}
                  onClick={() => onSelectSession(session.id)}
                  actions={
                    conversationActions &&
                    loaded && (
                      <ConversationMenu
                        session={loaded}
                        disabled={disabled}
                        {...conversationActions(loaded)}
                      />
                    )
                  }
                />
              </li>
            );
          })}
        </ul>
      )}
      {menuSession && conversationActions && (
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
      {searching && index.loading && (
        <Spinner inline label="Searching conversations…" />
      )}
      {searching && index.error && (
        <Notice
          role="alert"
          tone="error"
          action={
            <Button size="sm" onClick={index.refresh}>
              Retry
            </Button>
          }
        >
          {index.error}
        </Notice>
      )}
      {!listed.length && !(searching && (index.loading || index.error)) && (
        <EmptyState
          compact
          title={
            query
              ? "No matches."
              : showArchived
                ? "No archived conversations."
                : "No conversations yet."
          }
        />
      )}
      {(searching ? index.more : hasOlderSessions) && (
        <Button
          disabled={disabled}
          onClick={searching ? index.loadMore : onLoadOlderSessions}
        >
          {searching ? "Show more" : "Show older conversations"}
        </Button>
      )}
      {searching && index.moreError && (
        <Notice role="alert" tone="error">
          {index.moreError}
        </Notice>
      )}
    </section>
  );
}
