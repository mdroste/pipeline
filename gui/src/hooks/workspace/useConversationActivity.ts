import { useMemo } from "react";
import type { WorkbenchEvent } from "../../lib/workbench/runtimeTypes";
import type { WorkbenchSession } from "../../lib/workbench/sessionTypes";
import useWorkspaceRequestResolution from "../useWorkspaceRequestResolution";
import { activityNotices, conversationActivity } from "./conversationActivity";
import type { WorkspaceConversationState } from "./useWorkspaceConversationRuntime";

/** What waits on the researcher here, and what is running in other conversations. */
export default function useConversationActivity(
  conversation: WorkspaceConversationState,
  sessions: WorkbenchSession[],
) {
  const {
    active,
    activeTurns,
    backgroundSendsRef,
    fileChanges,
    requests,
    sessionId,
    snapshot,
    submissionOwner,
  } = conversation;
  const resolve = useWorkspaceRequestResolution(
    conversation.setRequests,
    conversation.refreshRequests,
    conversation,
  );
  const visibleRequests = requests.filter(
    (request) =>
      request.params?.threadId === snapshot?.activeBinding?.providerThreadId ||
      request.params?.threadId === active?.threadId ||
      (!!sessionId && request.sessionId === sessionId),
  );
  /** The pending file change an approval refers to: live events, then the saved transcript. */
  const requestItem = (request: WorkbenchEvent) => {
    const itemId = request.params?.itemId;
    if (typeof itemId !== "string") return null;
    return (
      fileChanges.get(itemId) ??
      snapshot?.items.find((item) => item.providerItemId === itemId)?.payload ??
      null
    );
  };
  // Work this conversation can't show: a response in one the researcher has
  // left, an approval waiting there, or an Automation here that hasn't started.
  // Earlier sends still running elsewhere; each change of them also sets state.
  const earlierSends = [...backgroundSendsRef.current.values()]
    .map((send) => `${send.sessionId}\n${send.threadId ?? ""}`)
    .join("\n");
  const elsewhere = useMemo(
    () =>
      conversationActivity({
        turns: activeTurns,
        owners: [
          ...(submissionOwner ? [submissionOwner] : []),
          ...[...backgroundSendsRef.current.values()].map((send) => ({
            sessionId: send.sessionId,
            threadId: send.threadId ?? null,
          })),
        ],
        requests,
        sessions,
        sessionId,
      }),
    // oxlint-disable-next-line react-hooks/exhaustive-deps -- earlierSends stands for the ref
    [activeTurns, submissionOwner, earlierSends, requests, sessions, sessionId],
  );
  const notices = useMemo(
    () => activityNotices(elsewhere, sessionId),
    [elsewhere, sessionId],
  );
  // Conversations with a response running, for their tabs.
  const runningSessions = useMemo(
    () =>
      new Set(
        [
          ...(activeTurns ?? []).map((turn) => turn.sessionId),
          submissionOwner?.sessionId,
          ...earlierSends.split("\n").filter((_, at) => at % 2 === 0),
        ].filter((id): id is string => Boolean(id)),
      ),
    [activeTurns, submissionOwner, earlierSends],
  );
  return {
    /** The approvals this conversation is waiting on. */
    requests: visibleRequests,
    requestItem,
    resolve,
    elsewhere,
    notices,
    runningSessions,
  };
}
