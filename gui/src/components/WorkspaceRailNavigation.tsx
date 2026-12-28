import { useLayoutEffect, useRef, useState } from "react";
import ProjectLocation from "./ProjectLocation";
import {
  workspaceSections,
  type WorkspaceDestination,
} from "../lib/workspaceNavigation";
import type {
  WorkbenchSession,
  Workspace,
} from "../lib/workbench/sessionTypes";
import RailConversations from "./nav-rail/RailConversations";
import type { ConversationActions } from "./WorkspaceConversationActions";
import WorkspaceProjectNavigation from "./WorkspaceProjectNavigation";

/** Conversations sit in their own list below the sections, not in a row. */
const projectSections = workspaceSections.filter(
  (section) => section.id !== "conversations",
);

/**
 * The open project's place in the primary sidebar: the way to another project,
 * its six sections, and below them its most recent conversations. The Workspace
 * page portals this into the sidebar, so every action here runs through the
 * page's own save and busy gates. With no project, it lists unfiled
 * conversations.
 */
export default function WorkspaceRailNavigation({
  project,
  compact,
  onSwitcherVisible,
  projects,
  destination,
  sessions,
  hasOlderSessions = false,
  onLoadOlderSessions,
  sessionId,
  chatOpen,
  background,
  disabled,
  onNavigate,
  onSelectSession,
  onCreateSession,
  onSelectProject,
  onNewProject,
  onRenameProject,
  onAllProjects,
  conversationActions,
}: {
  project: Workspace | null;
  compact?: boolean;
  onSwitcherVisible?: (visible: boolean) => void;
  projects: Workspace[];
  destination: WorkspaceDestination;
  sessions: WorkbenchSession[];
  /** Older conversations remain past the list's last page. */
  hasOlderSessions?: boolean;
  onLoadOlderSessions?: () => void;
  sessionId: string | null;
  /** The conversation fills the page, so its row is the current location. */
  chatOpen: boolean;
  /** Conversations other than this one with a response running. */
  background: readonly { sessionId: string; waiting: number }[] | null;
  disabled: boolean;
  onNavigate: (destination: WorkspaceDestination) => void;
  onSelectSession: (id: string) => void;
  onCreateSession: () => void;
  onSelectProject: (id: string) => void;
  onNewProject: () => void;
  onRenameProject?: (id: string) => void;
  onAllProjects?: () => void;
  conversationActions: (session: WorkbenchSession) => ConversationActions;
}) {
  const context = useRef<HTMLDivElement>(null);
  const [visible, setVisible] = useState(true);
  // Keep the space occupied by the rail row even while it is out of sight.
  // The desk takes over if the row scrolls away or the group is closed.
  useLayoutEffect(() => {
    if (!context.current || compact) return;
    const observer =
      typeof IntersectionObserver !== "undefined"
        ? new IntersectionObserver(
            ([entry]) => {
              setVisible(entry.intersectionRatio >= 0.9);
            },
            { threshold: 0.9 },
          )
        : null;
    observer?.observe(context.current);
    return () => observer?.disconnect();
  }, [compact, project?.id]);
  useLayoutEffect(() => {
    onSwitcherVisible?.(!!project && !compact && visible);
    return () => onSwitcherVisible?.(false);
  }, [compact, project?.id, visible, onSwitcherVisible]);
  return (
    <>
      {project && (
        <>
          {compact ? (
            <div className="nav-label truncate">{project.name}</div>
          ) : (
            <div ref={context} className="nav-project-context" inert={!visible}>
              <ProjectLocation
                projectId={project.id}
                name={project.name}
                disabled={disabled || !visible}
                rail={{
                  project,
                  projects,
                  onSelectProject,
                  onNewProject,
                  onRenameProject,
                  onAllProjects,
                  onNavigate,
                }}
              />
            </div>
          )}
          <WorkspaceProjectNavigation
            projectName={project.name}
            key={project.id}
            sections={projectSections}
            // A conversation filling the page is the current place instead.
            destination={chatOpen ? null : destination}
            disabled={disabled}
            onNavigate={onNavigate}
          />
        </>
      )}
      <RailConversations
        label={project ? "Conversations" : "Unfiled conversations"}
        sessions={sessions}
        hasOlderSessions={hasOlderSessions}
        onLoadOlderSessions={onLoadOlderSessions}
        sessionId={sessionId}
        chatOpen={chatOpen}
        background={background}
        disabled={disabled}
        onSelectSession={onSelectSession}
        onCreateSession={onCreateSession}
        onShowAll={project ? () => onNavigate("conversations") : undefined}
        showAllCurrent={!chatOpen && destination === "conversations"}
        conversationActions={conversationActions}
      />
    </>
  );
}
