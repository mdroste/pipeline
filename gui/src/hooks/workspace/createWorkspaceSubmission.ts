import { type Dispatch, type SetStateAction, type RefObject } from "react";
import { runtimeClient } from "../../lib/workbench/runtimeClient";
import { newOperation } from "../../lib/workspaceSessionState";
import type { WorkspaceSessionPersistence } from "./useWorkspaceSessionPersistence";
import type { SendOptions, SubmissionIntents } from "./submissionIntents";
import { secondSubmissionId } from "../../lib/secondModel";
interface SubmissionPresentation {
  contextBusyRef: RefObject<boolean>;
  followLatestRef: RefObject<boolean>;
  setSelectedMessage: Dispatch<SetStateAction<string | null>>;
  setJumpTarget: Dispatch<SetStateAction<string | null>>;
  setTranscriptPage: Dispatch<SetStateAction<number>>;
}
/** Transport ordering: claim, await persistence barriers, dispatch, acknowledge. */
export function createWorkspaceSubmission(
  intents: SubmissionIntents,
  persistence: Pick<
    WorkspaceSessionPersistence,
    "selectionSaveRef" | "draftSaveRef" | "editDraft" | "persistDraft"
  >,
  finishSubmission: (status: string, reason?: string | null) => void,
  presentation: SubmissionPresentation,
) {
  return async (options?: SendOptions) => {
    const ticket = intents.begin(presentation.contextBusyRef.current, options);
    if (!ticket) return false;
    presentation.followLatestRef.current = true;
    presentation.setSelectedMessage(null);
    presentation.setJumpTarget(null);
    presentation.setTranscriptPage(0);
    let dispatched = false;
    try {
      await persistence.selectionSaveRef.current;
      await persistence.draftSaveRef.current.catch(() => undefined);
      dispatched = true;
      const result = await runtimeClient.sendTurn({
        sessionId: ticket.sessionId,
        text: ticket.text,
        clientSubmissionId: ticket.second
          ? secondSubmissionId(ticket.second.kind)
          : newOperation("submission"),
        // The host gives the second model its own model and thinking.
        model: ticket.second ? null : ticket.model || null,
        effort: ticket.second ? null : ticket.effort || null,
        ...(ticket.second ? { second: ticket.second } : {}),
      });
      await intents.acknowledge(ticket, result, persistence, finishSubmission);
      return true;
    } catch (cause) {
      await intents.fail(ticket, cause, dispatched, persistence);
      return false;
    }
  };
}
