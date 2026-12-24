import { useEffect, useRef, useState, type RefObject } from "react";
import {
  savedSecondModel,
  secondKind,
  secondModelSetting,
  type SecondKind,
} from "../../lib/secondModel";
import { newOperation } from "../../lib/workspaceSessionState";
import { createWorkspaceSubmission } from "./createWorkspaceSubmission";
import type { SendOptions } from "./submissionIntents";
import type { WorkspaceConversationRuntime } from "./useWorkspaceConversationRuntime";
import type { WorkspaceSessionPersistence } from "./useWorkspaceSessionPersistence";

/**
 * Sends the open conversation's messages: the draft or another text, to the
 * conversation's own model, its second model, or one after the other.
 */
export default function useConversationSends(
  conversation: WorkspaceConversationRuntime,
  persistence: WorkspaceSessionPersistence,
  finishSubmission: (status: string, reason?: string | null) => void,
  contextBusyRef: RefObject<boolean>,
  /** Shows the newest messages, where the sent one appears. */
  showNewest: () => void,
) {
  const { active, draftStore, sessionId, snapshot, submitting } = conversation;
  // What this page last sent, so the answer arriving carries the right name
  // before the saved turn says whose it is.
  const [sentSecond, setSentSecond] = useState<SecondKind | null | undefined>(
    undefined,
  );
  useEffect(() => {
    if (!active && !submitting && sentSecond !== undefined)
      setSentSecond(undefined);
  }, [active, submitting, sentSecond]);
  const liveSecond =
    active || submitting
      ? sentSecond !== undefined
        ? sentSecond
        : secondKind(
            snapshot?.turns.find((turn) => !turn.terminalAt)
              ?.clientSubmissionId,
          )
      : null;
  const submit = createWorkspaceSubmission(
    conversation.submission,
    persistence,
    finishSubmission,
    contextBusyRef,
    showNewest,
  );
  const send = (options?: SendOptions) => {
    setSentSecond(options?.second?.kind ?? null);
    if (options?.second && options.second.expected === undefined) {
      return submit({
        ...options,
        second: {
          ...options.second,
          expected: savedSecondModel(
            secondModelSetting(snapshot?.session.overrides),
          ),
        },
      });
    }
    return submit(options);
  };
  // A message for both models: the second answers it once the first has,
  // without seeing that answer. The conversation has to stay open until then.
  const bothRef = useRef<{
    sessionId: string;
    text: string;
    firstSubmissionId: string;
    expected: ReturnType<typeof savedSecondModel>;
  } | null>(null);
  const sendBoth = async (
    expected = savedSecondModel(
      secondModelSetting(snapshot?.session.overrides),
    ),
  ) => {
    const text = draftStore.get(sessionId).trim();
    if (!sessionId || !text || !expected) return false;
    const queued = {
      expected,
      sessionId,
      text,
      // The host reads this name and leaves the conversation free for the
      // second half, so a queued message never comes between them.
      firstSubmissionId: newOperation("submission-both"),
    };
    bothRef.current = queued;
    const accepted = await send({
      clientSubmissionId: queued.firstSubmissionId,
    });
    if (!accepted && bothRef.current === queued) bothRef.current = null;
    return accepted;
  };
  useEffect(() => {
    const queued = bothRef.current;
    if (!queued) return;
    if (queued.sessionId !== sessionId) {
      bothRef.current = null;
      return;
    }
    if (active || submitting || snapshot?.session.id !== sessionId) return;
    const first = snapshot.turns.find(
      (turn) => turn.clientSubmissionId === queued.firstSubmissionId,
    );
    if (!first?.terminalAt) return;
    bothRef.current = null;
    // A first answer that failed or was stopped leaves nothing to answer beside.
    if (first.state === "completed" && !secondKind(first.clientSubmissionId))
      void send({
        text: queued.text,
        second: {
          kind: "independent",
          firstSubmissionId: queued.firstSubmissionId,
          expected: queued.expected,
        },
      });
  }, [active, submitting, snapshot, sessionId]);
  return { liveSecond, send, sendBoth };
}
