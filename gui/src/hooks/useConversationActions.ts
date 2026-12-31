import { useEffect, useRef, useState, type RefObject } from "react";
import { save } from "@tauri-apps/plugin-dialog";
import { conversationClient } from "../lib/workbench/conversationClient";
import { exportFileName } from "../lib/exportFileName";
import { runtimeClient } from "../lib/workbench/runtimeClient";
import { couldnt } from "../lib/workbenchError";
import type { WorkbenchSession } from "../lib/workbench/sessionTypes";

export function useConversationActions({
  sessionId,
  sessionRef,
  activeRef,
  hydrate,
}: {
  sessionId: string | null;
  sessionRef: RefObject<string | null>;
  activeRef: RefObject<{ threadId: string; turnId: string } | null>;
  hydrate: (sessionId: string) => Promise<void>;
}) {
  const [actionError, setActionError] = useState<string | null>(null);
  const [actionNotice, setActionNotice] = useState<string | null>(null);
  const [pendingStop, setPendingStop] = useState<string | null>(null);
  const [exporting, setExporting] = useState(false);
  const stops = useRef(new Set<string>());
  const exportPending = useRef(false);
  const key = (id: string, turn: { threadId: string; turnId: string }) =>
    JSON.stringify([id, turn.threadId, turn.turnId]);
  useEffect(() => {
    setActionError(null);
    setActionNotice(null);
  }, [sessionId]);

  const stopCurrent = async () => {
    const id = sessionRef.current;
    const turn = activeRef.current;
    if (!id || !turn || id !== sessionId) return;
    const request = key(id, turn);
    if (stops.current.has(request)) return;
    stops.current.add(request);
    setPendingStop(request);
    setActionError(null);
    setActionNotice(null);
    try {
      await runtimeClient.interruptTurn(turn.threadId, turn.turnId);
      // The terminal event owns cancellation state; an acknowledgement is not
      // evidence that the model has already stopped.
    } catch (cause) {
      let message = `${couldnt("stop the answer", cause)} It may still be running. Try Stop again.`;
      if (sessionRef.current === id) setActionError(message);
      try {
        await runtimeClient.reconcileSession(id);
        if (sessionRef.current === id) await hydrate(id);
      } catch (refreshError) {
        message += ` ${couldnt("refresh its status", refreshError)}`;
      }
      if (sessionRef.current === id) setActionError(message);
    } finally {
      stops.current.delete(request);
      setPendingStop((current) => (current === request ? null : current));
    }
  };

  /** The open conversation, or another one of the project from its menu. */
  const exportSession = async (
    session: Pick<WorkbenchSession, "id" | "title">,
  ) => {
    if (exportPending.current) return;
    exportPending.current = true;
    // The result shows above the conversation it was started from.
    const opened = sessionRef.current;
    setExporting(true);
    setActionError(null);
    setActionNotice(null);
    try {
      const path = await save({
        defaultPath: `${exportFileName(session.title, "conversation")}.md`,
        filters: [{ name: "Markdown", extensions: ["md"] }],
      });
      if (!path) return;
      await conversationClient.exportConversation(session.id, path);
      if (sessionRef.current === opened)
        setActionNotice(`Conversation exported to ${path}`);
    } catch (cause) {
      if (sessionRef.current === opened)
        setActionError(couldnt("export the conversation", cause));
    } finally {
      exportPending.current = false;
      setExporting(false);
    }
  };

  return {
    stopCurrent,
    exportSession,
    exporting,
    actionError,
    actionNotice,
    stopping: Boolean(
      sessionId &&
      activeRef.current &&
      pendingStop === key(sessionId, activeRef.current),
    ),
  };
}
