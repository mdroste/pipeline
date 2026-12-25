import type { RefObject } from "react";
import { runtimeClient } from "../../lib/workbench/runtimeClient";
import { newOperation } from "../../lib/workspaceSessionState";
import type { WorkspaceSessionPersistence } from "./useWorkspaceSessionPersistence";
import type { SendOptions, SubmissionIntents } from "./submissionIntents";
import { secondSubmissionId } from "../../lib/secondModel";
/** Transport ordering: claim, await persistence barriers, dispatch, acknowledge. */
export function createWorkspaceSubmission(
  intents: SubmissionIntents,
  persistence: Pick<
    WorkspaceSessionPersistence,
    | "selectionSaveRef"
    | "secondSaveRef"
    | "savedRevision"
    | "destination"
    | "draftSaveRef"
    | "editDraft"
    | "persistDraft"
  >,
  finishSubmission: (status: string, reason?: string | null) => void,
  contextBusyRef: RefObject<boolean>,
  /** Shows the newest messages, where the sent one appears. */
  showNewest: () => void,
) {
  return async (options?: SendOptions) => {
    const ticket = intents.begin(contextBusyRef.current, options);
    if (!ticket) return false;
    showNewest();
    let dispatched = false;
    try {
      await Promise.all([
        persistence.selectionSaveRef.current,
        persistence.secondSaveRef.current,
      ]);
      await persistence.draftSaveRef.current.catch(() => undefined);
      // Keep the recipient and the sent text together even if the window
      // closes during setup, before a refusal can restore the composer.
      if (!ticket.keepDraft && persistence.destination.read(ticket.sessionId))
        await persistence.persistDraft(ticket.sessionId, ticket.text);
      dispatched = true;
      const result = await runtimeClient.sendTurn({
        sessionId: ticket.sessionId,
        text: ticket.text,
        clientSubmissionId: ticket.second
          ? secondSubmissionId(ticket.second.kind)
          : (ticket.clientSubmissionId ?? newOperation("submission")),
        // The host gives the second model its own model and thinking.
        model: ticket.second ? null : ticket.model || null,
        effort: ticket.second ? null : ticket.effort || null,
        ...(ticket.second
          ? { second: ticket.second }
          : {
              expectedPrimary: {
                runtime: ticket.runtime,
                revision: Math.max(
                  ticket.revision,
                  persistence.savedRevision.current.get(ticket.sessionId) ?? 0,
                ),
                ...(ticket.keepDraft ? { generatedReply: true } : {}),
              },
            }),
      });
      await intents.acknowledge(ticket, result, persistence, finishSubmission);
      return true;
    } catch (cause) {
      await intents.fail(ticket, cause, dispatched, persistence);
      return false;
    }
  };
}
