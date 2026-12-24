import { useEffect } from "react";
import { turnIn } from "./useActiveTurn";
import { terminalKey } from "./useAdoptedSubmission";
import type { WorkspaceConversationState } from "./useWorkspaceConversationRuntime";

/**
 * Follows a queued message the host sends by itself in the conversation on
 * screen. The page made no submission for it, so the host's running turn is
 * what says it is starting, and the transcript is read again once it has.
 */
export default function useHostSentTurn({
  activeRef,
  activeTurns,
  completedTurnsRef,
  hydrate,
  queueRevision,
  sessionId,
  submissionIn,
}: Pick<
  WorkspaceConversationState,
  | "activeRef"
  | "activeTurns"
  | "completedTurnsRef"
  | "hydrate"
  | "queueRevision"
  | "sessionId"
  | "submissionIn"
>) {
  const turn = turnIn(activeTurns, sessionId);
  const hostSent =
    turn && !turn.automated && !turn.composer && !submissionIn(sessionId)
      ? turn
      : null;
  const started = hostSent?.turnId
    ? terminalKey(hostSent.epoch, hostSent.threadId, hostSent.turnId)
    : null;
  useEffect(() => {
    if (started && !completedTurnsRef.current.has(started)) void hydrate();
  }, [started, queueRevision, completedTurnsRef, hydrate]);
  return {
    /** A queued message is on its way and has no turn yet. */
    startingQueued: Boolean(hostSent && !hostSent.turnId && !activeRef.current),
  };
}
