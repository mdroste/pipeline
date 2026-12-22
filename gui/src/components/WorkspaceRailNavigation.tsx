import { displayPath } from "../lib/displayPath";
import { useRef, useState } from "react";
import {
  workspaceSections,
  type WorkspaceDestination,
} from "../lib/workspaceNavigation";
import type {
  WorkbenchSession,
  Workspace,
} from "../lib/workbench/sessionTypes";
import Badge from "../ui/Badge";
import { Icon } from "../ui/icons";
import { Menu, MenuItem, MenuSeparator } from "../ui/Menu";
import { NavChild, NavMark } from "./nav-rail/NavRows";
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
  const [switching, setSwitching] = useState(false);
  const switcher = useRef<HTMLButtonElement>(null);
  return (
    <>
      {project && (
        <>
          <div className="nav-project-context">
            <NavChild
              ref={switcher}
              strong
              label={project.name}
              // The mark of every project row, as under Projects → Recent.
              leading={<NavMark icon="project" />}
              ariaLabel={`Switch project: ${project.name}`}
              title={
                project.missingRootAt
                  ? `${project.name} · Folder not found`
                  : project.root
                    ? `${project.name} · ${displayPath(project.root)}`
                    : project.name
              }
              disabled={disabled}
              aria-haspopup="menu"
              aria-expanded={switching}
              onClick={() => setSwitching((value) => !value)}
              suffix={
                project.missingRootAt ? (
                  <Badge kind="attention" label="Folder not found" />
                ) : (
                  <Icon name="chevron-down" className="nav-switch-mark" />
                )
              }
            />
          </div>
          <Menu
            open={switching}
            onClose={() => setSwitching(false)}
            anchorRef={switcher}
            label="Switch project"
            side="right"
            align="start"
            width={256}
          >
            {projects
              .filter((item) => !item.archivedAt)
              .map((item) => (
                <MenuItem
                  key={item.id}
                  checked={item.id === project.id}
                  onSelect={() => onSelectProject(item.id)}
                >
                  {item.name}
                </MenuItem>
              ))}
            <MenuSeparator />
            <MenuItem onSelect={() => onAllProjects?.()}>All projects</MenuItem>
            <MenuSeparator />
            <MenuItem onSelect={onNewProject}>New project</MenuItem>
            {onRenameProject && (
              <MenuItem onSelect={() => onRenameProject(project.id)}>
                Rename project…
              </MenuItem>
            )}
            <MenuItem onSelect={() => onNavigate("project-settings")}>
              Project settings
            </MenuItem>
          </Menu>
          <WorkspaceProjectNavigation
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
