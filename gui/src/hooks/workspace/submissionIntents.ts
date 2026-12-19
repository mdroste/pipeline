/** Submission transitions are owned by the conversation runtime. The transport
 * adapter receives a ticket and intents, never mutable model refs. */
import { conversationClient } from "../../lib/workbench/conversationClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { reportProblem } from "./reportProblem";
import { busyMessage, terminalKey } from "./useAdoptedSubmission";
import { turnIn } from "./useActiveTurn";
import type { WorkspaceSessionPersistence } from "./useWorkspaceSessionPersistence";
import type { WorkspaceConversationState } from "./useWorkspaceConversationRuntime";
import type { PendingSubmission } from "./conversationRuntimeTypes";

import type {
  SecondTurnRequest,
  SendTurnResult,
} from "../../lib/workbench/runtimeTypes";

/** A send that differs from the composer's own. */
export interface SendOptions {
  /** Reserved when the caller needs to follow this exact answer. */
  clientSubmissionId?: string;
  /** A final transcription is an ordinary message with normal draft recovery. */
  spokenText?: string;
  /** Sent in place of the composer's text, which stays where it is. */
  text?: string;
  /** The second model takes the turn. */
  second?: SecondTurnRequest;
}
type SubmissionRuntime = Pick<
  WorkspaceConversationState,
  | "hydrationGeneration"
  | "sessionId"
  | "snapshotRef"
  | "draft"
  | "active"
  | "submittingRef"
  | "submissionRef"
  | "backgroundSendsRef"
  | "submissionIn"
  | "setSubmitting"
  | "setSubmissionOwner"
  | "clearStream"
  | "setError"
  | "setNotice"
  | "setWarnings"
  | "setPendingUser"
  | "setDraft"
  | "draftEditRevision"
  | "runtime"
  | "model"
  | "effort"
  | "completedTurnsRef"
  | "sessionRef"
  | "activeRef"
  | "setActive"
  | "refreshRequests"
  | "hydrate"
  | "refreshActiveTurn"
  | "missedProblemsRef"
>;

type Persistence = Pick<
  WorkspaceSessionPersistence,
  "editDraft" | "persistDraft"
>;
export function createSubmissionIntents(conversation: SubmissionRuntime) {
  const {
    hydrationGeneration,
    sessionId,
    snapshotRef,
    draft,
    active,
    submittingRef,
    submissionRef,
    backgroundSendsRef,
    submissionIn,
    setSubmitting,
    setSubmissionOwner,
    clearStream,
    setError,
    setNotice,
    setWarnings,
    setPendingUser,
    setDraft,
    draftEditRevision,
    runtime,
    model,
    effort,
    completedTurnsRef,
    sessionRef,
    activeRef,
    setActive,
    refreshRequests,
    hydrate,
    refreshActiveTurn,
  } = conversation;
  return {
    begin(contextBusy: boolean, options: SendOptions = {}) {
      if (
        options.spokenText !== undefined &&
        (draft ||
          sessionRef.current !== sessionId ||
          options.second ||
          options.text !== undefined)
      )
        return;
      const keepDraft = options.text !== undefined;
      const text = (options.text ?? options.spokenText ?? draft).trim();
      if (!sessionId || snapshotRef.current?.session.id !== sessionId || !text)
        return;
      if (active || submissionIn(sessionId) || contextBusy) return;
      const running = submissionRef.current;
      // A send still being dispatched holds the composer it came from. One in
      // another conversation runs on its own and never holds this one.
      if (submittingRef.current && !running) return;
      // The page follows its newest send; an earlier one keeps running in its
      // own conversation. One adopted after a reload is the host's to follow.
      if (running && !running.adopted)
        backgroundSendsRef.current.set(running.sessionId, running);
      hydrationGeneration.current += 1;
      submittingRef.current = true;
      setSubmitting(true);
      // A second opinion and an independent answer show no message of their
      // own: one has none, the other answers a message already on screen.
      const quiet = options.second
        ? options.second.kind !== "reply"
        : undefined;
      const submission: PendingSubmission = {
        sessionId,
        text,
        keepDraft: keepDraft || undefined,
        quiet,
      };
      submissionRef.current = submission;
      setSubmissionOwner({ sessionId, threadId: null });
      clearStream();
      setError(null);
      setNotice(null);
      setWarnings([]);
      setPendingUser(quiet ? null : text);
      if (!keepDraft) {
        setDraft("");
        try {
          localStorage.removeItem(`pipeline.pendingDraft.${sessionId}`);
        } catch {
          /* The host retains submission recovery. */
        }
      }
      const editRevisionAtSend = draftEditRevision.current; // see catch
      return {
        sessionId,
        text,
        submission,
        editRevisionAtSend,
        runtime,
        revision: snapshotRef.current.session.revision,
        model,
        effort,
        keepDraft,
        clientSubmissionId: options.clientSubmissionId,
        second: options.second ?? null,
      };
    },
    async acknowledge(
      ticket: SubmissionTicket,
      result: SendTurnResult,
      { persistDraft }: Persistence,
      finishSubmission: (
        status: string,
        reason?: string | null,
        owner?: PendingSubmission,
      ) => void,
    ) {
      const { sessionId, text, submission, editRevisionAtSend } = ticket;
      Object.assign(submission, {
        threadId: result.threadId,
        turnId: result.turnId,
        epoch: result.epoch,
      });
      const newest = submissionRef.current === submission;
      if (newest) setSubmissionOwner({ sessionId, threadId: result.threadId });
      // With nothing typed since, what the host left saved is the sent message,
      // which would return on reopen and could be sent twice.
      if (
        !ticket.keepDraft &&
        result.draftCleared === false &&
        draftEditRevision.current === editRevisionAtSend
      )
        void persistDraft(sessionId, "", text)
          .catch(() => conversationClient.sessionSnapshot(sessionId))
          .then((latest) => {
            if (
              sessionRef.current === sessionId &&
              draftEditRevision.current === editRevisionAtSend
            )
              setDraft(latest.session.draft);
          })
          .catch((error) => setError(workbenchErrorMessage(error)));
      const key = terminalKey(result.epoch, result.threadId, result.turnId);
      const terminal =
        completedTurnsRef.current.get(key) ??
        completedTurnsRef.current.get(terminalKey(result.epoch, "", ""));
      if (terminal) {
        completedTurnsRef.current.delete(key);
        finishSubmission(terminal.status, terminal.reason, submission);
      } else if (sessionRef.current === sessionId) {
        const turn = { threadId: result.threadId, turnId: result.turnId };
        activeRef.current = turn;
        setActive(turn);
        setSubmitting(false);
      }
      if (newest) submittingRef.current = false;
      void refreshRequests().catch(() => undefined);
    },
    async fail(
      ticket: SubmissionTicket,
      cause: unknown,
      dispatched: boolean,
      { editDraft, persistDraft }: Persistence,
    ) {
      const { sessionId, text, submission, editRevisionAtSend, keepDraft } =
        ticket;
      const what = ticket.second?.kind === "opinion" ? "Request" : "Message";
      if (submissionRef.current === submission) {
        submittingRef.current = false;
        submissionRef.current = null;
        setSubmissionOwner(null);
      } else if (backgroundSendsRef.current.get(sessionId) === submission)
        backgroundSendsRef.current.delete(sessionId);
      if (sessionRef.current === sessionId) setSubmitting(false);
      // The host marks failures that happened before the message left
      // Pipeline, so those are restored as unsent rather than uncertain.
      const code = (cause as { code?: unknown } | null)?.code;
      const notSent = code === "turn_not_sent";
      const busy = code === "turn_busy";
      if (code === "accepted_turn_bookkeeping_failed") {
        // The assistant has the message and is answering it; only Pipeline's
        // own record of the send failed. The text must not come back as a
        // draft, where it would invite sending it twice.
        if (sessionRef.current === sessionId) setPendingUser(null);
        if (!keepDraft && draftEditRevision.current === editRevisionAtSend)
          await persistDraft(sessionId, "", text).catch(() => undefined);
        const detail = (cause as { message?: unknown }).message;
        reportProblem(
          conversation,
          sessionId,
          `${what} received, but Pipeline couldn’t finish recording it. The reply will still appear here, so don’t send it again.${typeof detail === "string" && detail.trim() ? ` ${detail.trim()}` : ""}`,
        );
        const turn = await refreshActiveTurn().then((turns) =>
          turns ? turnIn(turns, sessionId) : undefined,
        );
        if (
          sessionRef.current === sessionId &&
          turn?.threadId &&
          turn.turnId &&
          !completedTurnsRef.current.has(
            terminalKey(turn.epoch, turn.threadId, turn.turnId),
          )
        ) {
          const running = { threadId: turn.threadId, turnId: turn.turnId };
          activeRef.current = running;
          setActive(running);
        }
        await hydrate(sessionId);
        return;
      }
      if (!dispatched || notSent || busy) {
        const restore =
          !keepDraft &&
          (sessionRef.current !== sessionId ||
            draftEditRevision.current === editRevisionAtSend);
        if (sessionRef.current === sessionId) {
          setPendingUser(null);
          if (restore) setDraft(text);
        }
        if (restore)
          try {
            localStorage.setItem(`pipeline.pendingDraft.${sessionId}`, text);
          } catch {
            /* Keep the visible draft. */
          }
        const message = busy
          ? busyMessage(
              await refreshActiveTurn().then((turns) =>
                turns ? turnIn(turns, sessionId) : undefined,
              ),
              sessionId,
            )
          : notSent
            ? `${what} not sent: ${workbenchErrorMessage(cause)}`
            : `${what} not sent because its settings or draft could not be saved: ${workbenchErrorMessage(cause)}`;
        reportProblem(conversation, sessionId, message);
        if (notSent && (cause as { retryable?: boolean }).retryable)
          await hydrate(sessionId);
        return;
      }
      if (keepDraft) {
        if (sessionRef.current === sessionId) setPendingUser(null);
        reportProblem(
          conversation,
          sessionId,
          `Delivery is unconfirmed. Pipeline will not send it again automatically. ${workbenchErrorMessage(cause)}`,
        );
        await hydrate(sessionId);
        return;
      }
      if (sessionRef.current === sessionId) setPendingUser(null);
      else {
        try {
          localStorage.setItem(`pipeline.pendingDraft.${sessionId}`, text);
        } catch {
          /* The host keeps the saved draft until it accepts a message. */
        }
      }
      reportProblem(
        conversation,
        sessionId,
        `Delivery is unconfirmed. Your message is saved as a draft; Pipeline will not resend it automatically. ${workbenchErrorMessage(cause)}`,
      );
      await hydrate(sessionId);
      if (
        sessionRef.current === sessionId &&
        draftEditRevision.current === editRevisionAtSend
      )
        editDraft(text);
    },
  };
}
export interface SubmissionTicket {
  clientSubmissionId?: string;
  sessionId: string;
  text: string;
  submission: PendingSubmission;
  editRevisionAtSend: number;
  runtime: string;
  revision: number;
  model: string;
  effort: string;
  keepDraft: boolean;
  second: SecondTurnRequest | null;
}
export type SubmissionIntents = ReturnType<typeof createSubmissionIntents>;
