import AddToDashboard from "./dashboard/AddToDashboard";
import SegmentedControl from "../ui/SegmentedControl";
import { useState } from "react";
import type { IndexedConversation } from "../hooks/useConversationIndex";
import { appEvents } from "../lib/appEvents";
import { projectDate, type ProjectIndexItem } from "../lib/projectIndex";
import { conversationClient } from "../lib/workbench/conversationClient";
import { workbenchErrorMessage } from "../lib/workbenchError";
import { newOperation } from "../lib/workspaceSessionState";
import ReportIssueLink from "./ReportIssueLink";
import Button from "../ui/Button";
import EmptyState from "../ui/EmptyState";
import Notice from "../ui/Notice";
import Skeleton from "../ui/Skeleton";
import { MoveConversationDialog } from "./WorkspaceConversationActions";
import { ContextMenu, MenuGroups, MenuItem, useContextMenu } from "../ui";

export type ChatFilter = "all" | "unfiled" | "archived";
const FILTERS: Array<[ChatFilter, string]> = [
  ["all", "All conversations"],
  ["unfiled", "No project"],
  ["archived", "Archived"],
];

/** Chats share the Projects home, but project membership is always optional. */
export default function ProjectChats({
  conversations,
  loadMore,
  loadMoreError,
  projects,
  loading,
  error,
  search,
  filter,
  onFilter,
  onOpen,
  onOpenProject,
}: {
  conversations: IndexedConversation[];
  loadMore?: () => void;
  /** Why the last "Load more" failed; the rows above remain. */
  loadMoreError?: string | null;
  projects: ProjectIndexItem[];
  loading: boolean;
  error: string | null;
  search: string;
  filter: ChatFilter;
  onFilter: (filter: ChatFilter) => void;
  onOpen: (id: string) => Promise<unknown>;
  onOpenProject: (id: string) => Promise<void>;
}) {
  const [pending, setPending] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const [moveTarget, setMoveTarget] = useState<
    IndexedConversation["session"] | null
  >(null);
  const [moveError, setMoveError] = useState<string | null>(null);
  const [moving, setMoving] = useState(false);
  const rowMenu = useContextMenu<IndexedConversation["session"]>();
  const term = search.trim().toLocaleLowerCase();
  // The index owns query matching, scope and pagination.
  const visible = conversations;
  const open = async (action: () => Promise<unknown>) => {
    if (pending) return;
    setPending(true);
    setActionError(null);
    try {
      await action();
    } catch (cause) {
      setActionError(workbenchErrorMessage(cause));
    } finally {
      setPending(false);
    }
  };
  const startMove = (session: IndexedConversation["session"]) => {
    setMoveError(null);
    setMoveTarget(session);
  };
  const move = async (workspaceId: string | null) => {
    if (!moveTarget || moving) return;
    setMoving(true);
    setMoveError(null);
    try {
      const latest = await conversationClient.sessionSnapshot(moveTarget.id);
      await conversationClient.moveSession({
        sessionId: moveTarget.id,
        workspaceId,
        expectedRevision: latest.session.revision,
        operationId: newOperation("move-session"),
      });
      appEvents.emit("conversations-changed", {});
      setMoveTarget(null);
    } catch (cause) {
      setMoveError(workbenchErrorMessage(cause));
    } finally {
      setMoving(false);
    }
  };
  return (
    <section className="project-index-chats" aria-label="Conversations">
      <div className="project-index-section-heading">
        <h2>Conversations</h2>
        <AddToDashboard
          item={{
            kind: "chats",
            scope: filter === "unfiled" ? "unfiled" : "all",
            archived: filter === "archived",
            query: search.trim(),
          }}
        />
      </div>
      <SegmentedControl
        label="Show conversations"
        value={filter}
        onChange={onFilter}
        className="project-chat-filters"
        options={FILTERS.map(([value, label]) => ({ value, label }))}
      />
      {(error || actionError) && (
        <Notice role="alert" tone="error">
          {actionError ?? error}
          <ReportIssueLink />
        </Notice>
      )}
      {loading && !visible.length && (
        <Skeleton label="Loading conversations" lines={3} />
      )}
      {!loading && !error && !visible.length && (
        <EmptyState
          title={
            term
              ? "No matches."
              : filter === "archived"
                ? "No archived conversations."
                : filter === "unfiled"
                  ? "No unfiled conversations."
                  : "No conversations yet."
          }
          action={
            filter !== "all" && !term ? (
              <Button size="sm" onClick={() => onFilter("all")}>
                Show all conversations
              </Button>
            ) : undefined
          }
        />
      )}
      {visible.map(({ session, projectName }) => (
        <article
          className="ui-page-row project-chat-row"
          key={session.id}
          onContextMenu={pending ? undefined : rowMenu.onContextMenu(session)}
        >
          <button
            type="button"
            className="project-index-name"
            disabled={pending}
            onClick={() => void open(() => onOpen(session.id))}
          >
            {session.title}
          </button>
          <p className="project-home-meta">
            {session.workspaceId ? (
              <button
                type="button"
                className="project-home-link"
                aria-label={`Open project ${projectName}`}
                disabled={pending}
                onClick={() =>
                  void open(() => onOpenProject(session.workspaceId!))
                }
              >
                {projectName}
              </button>
            ) : (
              "No project"
            )}
            {" · "}
            {projectDate(session.updatedAt)}
            {session.archivedAt ? " · Archived" : ""}
          </p>
          <Button
            size="sm"
            className="project-chat-move"
            aria-label={`Move ${session.title} to project`}
            disabled={pending}
            onClick={() => startMove(session)}
          >
            {session.workspaceId ? "Change project…" : "Move to project…"}
          </Button>
        </article>
      ))}
      <ContextMenu
        menu={rowMenu}
        label={`Actions for ${rowMenu.target?.title ?? "conversation"}`}
      >
        {rowMenu.target && (
          <MenuGroups
            groups={[
              [
                <MenuItem
                  onSelect={() => void open(() => onOpen(rowMenu.target!.id))}
                >
                  Open
                </MenuItem>,
                Boolean(rowMenu.target.workspaceId) && (
                  <MenuItem
                    onSelect={() =>
                      void open(() =>
                        onOpenProject(rowMenu.target!.workspaceId!),
                      )
                    }
                  >
                    Open project
                  </MenuItem>
                ),
              ],
              [
                <MenuItem onSelect={() => startMove(rowMenu.target!)}>
                  {rowMenu.target.workspaceId
                    ? "Change project…"
                    : "Move to project…"}
                </MenuItem>,
              ],
            ]}
          />
        )}
      </ContextMenu>
      {loadMore && (
        <button
          className="ui-page-button"
          disabled={loading}
          onClick={loadMore}
        >
          Load more conversations
        </button>
      )}
      {loadMore && loadMoreError && (
        <Notice role="alert" tone="error">
          {loadMoreError}
        </Notice>
      )}
      {moveTarget && (
        <MoveConversationDialog
          session={moveTarget}
          workspaces={projects.map((project) => ({
            ...project,
            archivedAt: null,
          }))}
          busy={moving}
          error={moveError}
          onMove={(id) => void move(id)}
          onClose={() => setMoveTarget(null)}
        />
      )}
    </section>
  );
}
