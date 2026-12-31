import { useMemo, useRef } from "react";
import type { WorkspacePageController } from "../../hooks/useWorkspacePageController";
import type { SessionActions } from "../../hooks/workspace/useSessionActions";
import type { WorkbenchSession } from "../../lib/workbench/sessionTypes";
import WorkspaceChatList from "../WorkspaceChatList";

/**
 * The project's Conversations section. The project pane is memoized, so the
 * list reaches it through context and keeps the page's current actions. It
 * is built only while the section is open, so a streaming reply elsewhere
 * does not redraw it.
 */
export default function useConversationList(
  page: WorkspacePageController,
  sessionActions: SessionActions,
  sessions: WorkbenchSession[],
) {
  const { workspaceId, sessionId } = page.selection;
  const { destination, harnessEditor } = page.chrome;
  const { contextBusy } = page.context;
  const { hasOlderSessions, showArchived } = page.projectSessions;
  const background = page.activity.elsewhere;
  const latest = useRef({ page, sessionActions });
  latest.current = { page, sessionActions };
  return useMemo(() => {
    if (!workspaceId || destination !== "conversations") return null;
    // Each action runs the page's latest closure when it is chosen.
    const report = (cause: unknown) =>
      latest.current.sessionActions.reportError(cause);
    const menuFor = (session: WorkbenchSession) => {
      const menu = () => latest.current.sessionActions.menuFor(session);
      return {
        onRename: () => menu().onRename(),
        onGenerateTitle: () => menu().onGenerateTitle(),
        onMove: () => menu().onMove(),
        onRevealFiles: menu().onRevealFiles && (() => menu().onRevealFiles?.()),
        onExport: () => menu().onExport(),
        onArchive: () => menu().onArchive(),
        onDelete: () => menu().onDelete(),
      };
    };
    return (
      <WorkspaceChatList
        sessions={sessions}
        workspaceId={workspaceId}
        sessionId={sessionId}
        hasOlderSessions={hasOlderSessions}
        onLoadOlderSessions={() =>
          void latest.current.page.projectSessions.loadOlderSessions()
        }
        disabled={contextBusy || harnessEditor}
        showArchived={showArchived}
        onArchived={(value) =>
          latest.current.page.projectSessions.setShowArchived(value)
        }
        onSelectSession={(id) =>
          void latest.current.page.navigation.selectSession(id).catch(report)
        }
        onCreateSession={() =>
          void latest.current.page.navigation.createSession().catch(report)
        }
        conversationActions={menuFor}
        background={background}
      />
    );
  }, [
    workspaceId,
    destination,
    sessions,
    sessionId,
    hasOlderSessions,
    contextBusy,
    harnessEditor,
    showArchived,
    background,
  ]);
}
