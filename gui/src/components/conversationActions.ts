import { appEvents } from "../lib/appEvents";
import { conversationClient } from "../lib/workbench/conversationClient";
import { workbenchErrorMessage } from "../lib/workbenchError";
import { newOperation } from "../lib/workspaceSessionState";
import { confirmDialog, notify } from "./DialogService";

/**
 * Resolves true once the conversation is deleted, false if not confirmed.
 * Local files that could not be removed are reported, not thrown: the
 * conversation is gone either way.
 */
export async function deleteConversation(session: {
  id: string;
  title: string;
}): Promise<boolean> {
  if (
    !(await confirmDialog(
      "This deletes the conversation and its working files from this computer. The AI service it used may keep its own copy. Notes and sources stay with their project.",
      {
        title: `Delete “${session.title}”?`,
        confirmLabel: "Delete conversation",
        destructive: true,
      },
    ))
  )
    return false;
  try {
    await conversationClient.deleteSession({
      sessionId: session.id,
      operationId: newOperation("delete-session"),
    });
  } catch (cause) {
    if ((cause as { code?: string } | null)?.code !== "session_cleanup_pending")
      throw cause;
    // A toast, because the page shown next would clear a page error.
    notify(workbenchErrorMessage(cause), "error");
  }
  appEvents.emit("conversations-changed", {});
  return true;
}
