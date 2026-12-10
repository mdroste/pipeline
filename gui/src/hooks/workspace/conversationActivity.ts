import type {
  ActiveTurn,
  WorkbenchEvent,
} from "../../lib/workbench/runtimeTypes";
import type { WorkbenchSession } from "../../lib/workbench/sessionTypes";
import type { SubmissionOwner } from "./conversationRuntimeTypes";

/** Work in a conversation the one on screen can't show. */
export interface ConversationActivity {
  sessionId: string;
  title: string | null;
  /** Approvals its response is waiting on. */
  waiting: number;
  /** An Automation's turn, which the Automations page stops. */
  automated: boolean;
}

/**
 * Every other conversation with a response running or an approval waiting,
 * oldest turn first, and an Automation's turn in the one on screen. Each
 * conversation responds on its own, so a response elsewhere never holds this
 * composer.
 */
export function conversationActivity({
  turns,
  owners,
  requests,
  sessions,
  sessionId,
}: {
  turns: readonly ActiveTurn[] | undefined;
  /** The page's own sends, which the host may not list yet. */
  owners: readonly SubmissionOwner[];
  requests: readonly WorkbenchEvent[];
  sessions: readonly Pick<WorkbenchSession, "id" | "title">[];
  sessionId: string | null;
}): ConversationActivity[] {
  const ids = [
    ...(turns ?? []).map((turn) => turn.sessionId),
    ...owners.map((owner) => owner.sessionId),
    ...requests.map((request) => request.sessionId),
  ].filter(
    (id, at, all): id is string => Boolean(id) && all.indexOf(id) === at,
  );
  return ids.flatMap((id) => {
    const turn = turns?.find((running) => running.sessionId === id) ?? null;
    if (id === sessionId && !turn?.automated) return [];
    const thread =
      turn?.threadId ??
      owners.find((owner) => owner.sessionId === id)?.threadId ??
      null;
    return [
      {
        sessionId: id,
        title:
          sessions.find((session) => session.id === id)?.title ??
          turn?.title ??
          null,
        waiting:
          id === sessionId
            ? 0
            : requests.filter(
                (request) =>
                  request.sessionId === id ||
                  (!!thread && request.params?.threadId === thread),
              ).length,
        automated: Boolean(turn?.automated),
      },
    ];
  });
}

/** What the page says about that work: approvals elsewhere, an Automation here. */
export const activityNotices = (
  activity: readonly ConversationActivity[],
  sessionId: string | null,
) =>
  activity.filter((item) => item.waiting > 0 || item.sessionId === sessionId);
