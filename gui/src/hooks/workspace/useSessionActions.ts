import { conversationClient } from "../../lib/workbench/conversationClient";
import type { WorkbenchSession } from "../../lib/workbench/sessionTypes";
import { couldnt, workbenchErrorMessage } from "../../lib/workbenchError";
import type { WorkspacePageController } from "../useWorkspacePageController";
import useConversationTabs, { neighbourTab } from "./useConversationTabs";

/**
 * The project's conversation tabs, and what the menus of a tab, a sidebar row
 * and a list row do. They share an owner because deleting or moving a
 * conversation takes its tab with it.
 */
export default function useSessionActions(
  {
    actions: { exporting, exportSession },
    chrome: { harnessEditor },
    context: { contextBusy },
    conversation: { setError },
    mutations,
    navigation: { closeSession, selectSession },
    selection: { sessionId, workspaceId },
  }: WorkspacePageController,
  sessions: readonly WorkbenchSession[],
) {
  const reportError = (cause: unknown) =>
    setError(workbenchErrorMessage(cause));
  const tabs = useConversationTabs(workspaceId, sessionId, sessions);
  // A conversation deleted or moved to another project leaves this project's
  // tabs; one moved here from elsewhere gets its tab when it is selected.
  const deleteSession = async (session: WorkbenchSession) => {
    const deleted = await mutations.deleteSession(session);
    if (deleted) tabs.forget(session.id, session.workspaceId);
  };
  const moveSession = async (
    session: WorkbenchSession,
    target: string | null,
  ) => {
    const moved = await mutations.moveSession(session, target);
    if (moved && target !== session.workspaceId)
      tabs.forget(session.id, session.workspaceId);
    return moved;
  };
  const closeTab = (id: string) => {
    if (contextBusy || harnessEditor) return;
    const next = id === sessionId ? neighbourTab(tabs.tabs, id) : undefined;
    if (next === undefined) {
      tabs.close(id);
      return;
    }
    void (next ? selectSession(next) : closeSession())
      .then((changed) => {
        if (changed) tabs.close(id);
      })
      .catch(reportError);
  };
  const askToMove = (session: WorkbenchSession) => {
    mutations.setMoveError(null);
    mutations.setMoveTarget(session);
  };
  const menuFor = (session: WorkbenchSession) => ({
    onRename: () => void mutations.renameSession(session).catch(reportError),
    onGenerateTitle: () =>
      void mutations
        .generateTitle(session)
        .catch((cause) => setError(couldnt("generate a title", cause))),
    onMove: () => askToMove(session),
    onRevealFiles: session.workspaceId
      ? undefined
      : () =>
          void conversationClient
            .revealConversationFolder(session.id)
            .catch(reportError),
    onExport: () => void exportSession(session),
    exporting,
    onArchive: () => void mutations.archiveSession(session).catch(reportError),
    onDelete: () => void deleteSession(session).catch(reportError),
  });
  return {
    tabs: tabs.tabs,
    moveTab: tabs.move,
    closeTab,
    menuFor,
    askToMove,
    moveSession,
    reportError,
  };
}
export type SessionActions = ReturnType<typeof useSessionActions>;
