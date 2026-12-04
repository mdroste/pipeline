import useConversationIndex from "../hooks/useConversationIndex";
import SegmentedControl from "../ui/SegmentedControl";
// Chat lists share the active Workspace's session actions and paged metadata.
// A separate outlet lets the project pane retain its editors while the list is open.
import {
  createContext,
  useContext,
  useState,
  type ComponentProps,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";
import useModalDialog from "../hooks/useModalDialog";
import type { WorkbenchSession } from "../lib/workbench/sessionTypes";
import { ConversationMenu } from "./WorkspaceConversationActions";
import Badge from "../ui/Badge";
import IconButton from "../ui/IconButton";
import { Icon } from "../ui/icons";

export const ProjectChatsContext = createContext<ReactNode>(null);
export function ProjectChatsOutlet({ fallback }: { fallback: ReactNode }) {
  return useContext(ProjectChatsContext) ?? fallback;
}
export function UnfiledChatsDialog({
  children,
  onClose,
}: {
  children: ReactNode;
  onClose: () => void;
}) {
  const ref = useModalDialog<HTMLDivElement>(onClose, true, true);
  return createPortal(
    <div
      className="workspace-picker-backdrop"
      onPointerDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        ref={ref}
        role="dialog"
        aria-modal="true"
        aria-label="Unfiled conversations"
        tabIndex={-1}
        className="workspace-tool-picker"
      >
        <div className="workspace-picker-heading">
          <h2>No project</h2>
          <IconButton label="Close conversations" onClick={onClose}>
            <Icon name="close" />
          </IconButton>
        </div>
        {children}
      </div>
    </div>,
    document.body,
  );
}
type Actions = Omit<
  ComponentProps<typeof ConversationMenu>,
  "session" | "disabled"
>;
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
  background?: { sessionId: string; waiting: number } | null;
}) {
  const [query, setQuery] = useState("");
  const project =
    workspaceId === undefined ? sessions[0]?.workspaceId : workspaceId;
  const searching = Boolean(query.trim());
  const index = useConversationIndex(
    searching,
    showArchived,
    query,
    !project,
    false,
    project,
  );
  const listed = searching
    ? index.conversations.map(
        ({ session }) => sessions.find((s) => s.id === session.id) ?? session,
      )
    : sessions.filter((s) => Boolean(s.archivedAt) === showArchived);
  return (
    <section aria-label="Conversations" className="focused-page">
      <header>
        <div>
          <h1>Conversations</h1>
          <p>Conversations and their working drafts.</p>
        </div>
        {onCreateSession && (
          <button
            type="button"
            className="ui-page-button primary"
            disabled={disabled}
            onClick={onCreateSession}
          >
            New conversation
          </button>
        )}
      </header>
      <input
        className="focused-search"
        type="search"
        aria-label="Find a conversation"
        placeholder="Find a conversation…"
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
      <ul className="focused-chat-list">
        {listed.map((session) => {
          const loaded = sessions.find((s) => s.id === session.id);
          return (
            <li key={session.id}>
              <button
                type="button"
                className="focused-chat-open"
                disabled={disabled}
                aria-current={session.id === sessionId ? "true" : undefined}
                onClick={() => onSelectSession(session.id)}
              >
                <strong>{session.title}</strong>
                <small>
                  {[
                    session.id === sessionId ? "Current conversation" : null,
                    "draft" in session && session.draft ? "Unsent draft" : null,
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </small>
              </button>
              {background?.sessionId === session.id && (
                <Badge
                  kind={background.waiting ? "attention" : "running"}
                  label={
                    background.waiting ? "Needs your approval" : "Responding"
                  }
                />
              )}
              {conversationActions && loaded && (
                <ConversationMenu
                  session={loaded}
                  disabled={disabled}
                  {...conversationActions(loaded)}
                />
              )}
            </li>
          );
        })}
      </ul>
      {searching && index.loading && (
        <p role="status">Searching conversations…</p>
      )}
      {searching && index.error && (
        <p role="alert">
          {index.error}{" "}
          <button className="ui-button" onClick={index.refresh}>
            Retry
          </button>
        </p>
      )}
      {!listed.length && !(searching && (index.loading || index.error)) && (
        <p role="status">
          {query
            ? "No matching conversations."
            : showArchived
              ? "No archived conversations."
              : "No conversations yet."}
        </p>
      )}
      {(searching ? index.more : hasOlderSessions) && (
        <button
          type="button"
          className="ui-page-button"
          disabled={disabled}
          onClick={searching ? index.loadMore : onLoadOlderSessions}
        >
          {searching ? "More matches" : "Show older conversations"}
        </button>
      )}
    </section>
  );
}
