import type { DecodedConversationEvent } from "../../lib/workbench/events";
import { conversationProvider } from "../../lib/workspaceProviders";
import { useCallback, useEffect } from "react";
import { listenNative } from "../../lib/nativeEvents";
import { runtimeClient } from "../../lib/workbench/runtimeClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { turnFailureReason, withReason } from "../../lib/workspaceTurnLabels";
import { reportConnectionWarning, reportProblem } from "./reportProblem";
import { addTurnText } from "./turnText";
import { observeLiveActivity } from "./liveActivity";
import { REQUEST_EVENT_KINDS } from "./pendingRequests";
import { streamFlushDelay } from "./streamStore";
import { terminalKey, useAdoptedSubmission } from "./useAdoptedSubmission";
import { turnIn } from "./useActiveTurn";
import type { SessionSnapshot } from "../../lib/workbench/sessionTypes";
import type { WorkspaceConversationRuntime } from "./useWorkspaceConversationRuntime";
import type { PendingSubmission } from "./conversationRuntimeTypes";

// Private event bridge: registration stays separate so the page preserves effect order.
const FILE_CHANGE_LIMIT = 32;
/** Running turns whose answer so far is kept for a return to their conversation. */
const TURN_TEXT_LIMIT = 16;

/** A plain sentence for a response that ended without completing. */
function endedMessage(status: string, reason?: string | null) {
  if (status === "interrupted") return "Response stopped.";
  if (status === "connection closed")
    return "The connection to the assistant closed before the response finished.";
  if (status === "failed") return withReason("The response failed", reason);
  return withReason("The response did not finish", reason);
}

export type WorkbenchEventBridge = Pick<
  WorkspaceConversationRuntime,
  | "activeRef"
  | "activeTurns"
  | "activeTurnsRef"
  | "backgroundSendsRef"
  | "clearStream"
  | "completedTurnsRef"
  | "draftEditRevision"
  | "draftStore"
  | "draftOwedRef"
  | "hydrate"
  | "missedProblemsRef"
  | "observeActiveTurn"
  | "refreshActiveTurn"
  | "refreshRequests"
  | "refreshSessionRecord"
  | "requestEventsRef"
  | "sessionRef"
  | "setActive"
  | "setError"
  | "setFileChanges"
  | "setModels"
  | "setNotice"
  | "setPendingUser"
  | "setQueueRevision"
  | "setRequests"
  | "setStream"
  | "setSubmissionOwner"
  | "setSubmitting"
  | "setWarnings"
  | "snapshotRef"
  | "streamBufferRef"
  | "streamFlushRef"
  | "streamItemRef"
  | "streamStore"
  | "submissionIn"
  | "submissionOwner"
  | "submissionRef"
  | "submittingRef"
  | "turnTextRef"
> & {
  persistDraft: (sessionId: string, draft: string) => Promise<SessionSnapshot>;
};

/** Owns the native runtime event subscription and terminal-turn cleanup. */
export function useConversationTransitions({
  activeRef,
  activeTurns,
  activeTurnsRef,
  backgroundSendsRef,
  clearStream,
  completedTurnsRef,
  draftEditRevision,
  draftOwedRef,
  draftStore,
  hydrate,
  missedProblemsRef,
  observeActiveTurn,
  persistDraft,
  refreshActiveTurn,
  refreshRequests,
  refreshSessionRecord,
  requestEventsRef,
  sessionRef,
  setActive,
  setError,
  setFileChanges,
  setModels,
  setNotice,
  setPendingUser,
  setQueueRevision,
  setRequests,
  setStream,
  setSubmissionOwner,
  setSubmitting,
  setWarnings,
  snapshotRef,
  streamBufferRef,
  streamFlushRef,
  streamItemRef,
  streamStore,
  submissionIn,
  submissionOwner,
  submissionRef,
  submittingRef,
  turnTextRef,
}: WorkbenchEventBridge) {
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void listenNative("chatgpt:account-changed", () => {
      if (
        conversationProvider(snapshotRef.current?.session.overrides.runtime) !==
        "codex"
      )
        return;
      void runtimeClient
        .accountState()
        .then(async (account) => {
          if (
            disposed ||
            conversationProvider(
              snapshotRef.current?.session.overrides.runtime,
            ) !== "codex"
          )
            return;
          if (account.status === "chatgpt") {
            const catalog = await runtimeClient.modelCatalog();
            if (
              !disposed &&
              conversationProvider(
                snapshotRef.current?.session.overrides.runtime,
              ) === "codex"
            ) {
              setModels(catalog.models);
              setError(null);
            }
          } else {
            setModels([]);
          }
        })
        .catch(() => undefined);
    }).then((stop) => {
      if (disposed) stop();
      else unlisten = stop;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [setModels, setError]);

  // Lost events never arrive, so read what they would have said. The host has
  // already recovered the turn itself by the time this is sent.
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void listenNative("workbench:event-lagged", () => {
      if (disposed) return;
      void refreshRequests(() => !disposed).catch(() => undefined);
      void hydrate();
    }).then((stop) => {
      if (disposed) stop();
      else unlisten = stop;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [hydrate, refreshRequests]);

  // Show text that arrived just before a turn ended instead of dropping it.
  const flushStream = useCallback(() => {
    if (streamFlushRef.current !== null)
      window.clearTimeout(streamFlushRef.current);
    streamFlushRef.current = null;
    const rest = streamBufferRef.current;
    streamBufferRef.current = "";
    if (rest) setStream((old) => old + rest);
  }, [streamFlushRef, streamBufferRef, setStream]);

  // The finished prompt and streamed answer stay on screen until the
  // refreshed transcript replaces them, so the exchange never blinks out.
  const settleTurn = useCallback(
    async (selected: string) => {
      await runtimeClient.reconcileSession(selected).catch(() => false);
      if (sessionRef.current !== selected) return;
      await hydrate(selected);
      // hydrate keeps the screen when it fails or is superseded; never leave
      // a finished exchange as a live bubble.
      if (
        sessionRef.current === selected &&
        !submissionIn(selected) &&
        !activeRef.current
      ) {
        setPendingUser(null);
        clearStream();
      }
    },
    [hydrate, sessionRef, submissionIn, activeRef, setPendingUser, clearStream],
  );

  // Put a message back in its composer only when its turn was never
  // acknowledged. An acknowledged turn holds the message in its thread even
  // when the saved transcript (the newest items only) no longer reaches it,
  // and restoring it would let the researcher send it twice.
  const restorePrompt = useCallback(
    (
      owner: PendingSubmission,
      status: string,
      reason: string | null | undefined,
      editRevision: number,
    ) => {
      // A second opinion or a suggested reply never was the draft.
      if (owner.turnId || owner.keepDraft) return;
      const selected = sessionRef.current === owner.sessionId;
      if (selected && draftEditRevision.current !== editRevision) {
        setError(
          `${endedMessage(status, reason)} Its message is not in the conversation.`,
        );
        return;
      }
      // Persist to the originating conversation even after the user navigates.
      try {
        localStorage.setItem(
          `pipeline.pendingDraft.${owner.sessionId}`,
          owner.text,
        );
      } catch {
        /* Optional cache. */
      }
      void persistDraft(owner.sessionId, owner.text).catch(() => undefined);
      if (selected) draftStore.set(owner.sessionId, owner.text);
      reportProblem(
        { missedProblemsRef, sessionRef, setError },
        owner.sessionId,
        `${endedMessage(status, reason)} Its message was restored to this conversation.`,
      );
    },
    [
      missedProblemsRef,
      sessionRef,
      draftEditRevision,
      setError,
      persistDraft,
      draftStore,
    ],
  );

  // Ends the page's newest send, or the earlier send `which` names.
  const finishSubmission = useCallback(
    (status: string, reason?: string | null, which?: PendingSubmission) => {
      const owner = which ?? submissionRef.current;
      if (!owner) return;
      if (submissionRef.current === owner) {
        submissionRef.current = null;
        submittingRef.current = false;
        setSubmissionOwner(null);
      } else if (backgroundSendsRef.current.get(owner.sessionId) === owner)
        backgroundSendsRef.current.delete(owner.sessionId);
      else return;
      const selected = sessionRef.current === owner.sessionId;
      const editRevision = draftEditRevision.current;
      if (selected) {
        flushStream();
        activeRef.current = null;
        setSubmitting(false);
        setActive(null);
        if (status === "interrupted") setNotice(endedMessage(status));
        else if (status !== "completed") setError(endedMessage(status, reason));
      } else if (
        owner.turnId &&
        !["completed", "interrupted"].includes(status)
      ) {
        // An accepted message stays in the transcript, so nothing is restored
        // and this is the only word the researcher gets.
        reportProblem(
          { missedProblemsRef, sessionRef, setError },
          owner.sessionId,
          endedMessage(status, reason),
        );
      }
      void settleTurn(owner.sessionId)
        .then(() => {
          if (status !== "completed")
            restorePrompt(owner, status, reason, editRevision);
        })
        .catch(() => undefined);
    },
    [
      submissionRef,
      backgroundSendsRef,
      submittingRef,
      setSubmissionOwner,
      missedProblemsRef,
      sessionRef,
      draftEditRevision,
      flushStream,
      activeRef,
      setSubmitting,
      setActive,
      setNotice,
      setError,
      settleTurn,
      restorePrompt,
    ],
  );

  const observeAdoptedSend = useAdoptedSubmission({
    activeRef,
    activeTurns,
    completedTurnsRef,
    draftOwedRef,
    finishSubmission,
    hydrate,
    missedProblemsRef,
    sessionRef,
    setActive,
    setError,
    setPendingUser,
    setSubmissionOwner,
    setSubmitting,
    submissionOwner,
    submissionRef,
    submittingRef,
  });

  const observeEvent = useCallback(
    ({ event: payload }: DecodedConversationEvent, disposed: () => boolean) => {
      observeAdoptedSend(payload);
      observeActiveTurn(payload);
      if (REQUEST_EVENT_KINDS.has(payload.kind)) requestEventsRef.current += 1;
      const owner = submissionRef.current;
      const sends = [
        ...(owner ? [owner] : []),
        ...backgroundSendsRef.current.values(),
      ];
      // The send this page follows in the conversation on screen, if any.
      const ownerHere = submissionIn(sessionRef.current);
      const selectedSnapshot =
        snapshotRef.current?.session.id === sessionRef.current
          ? snapshotRef.current
          : null;
      const expectedThread =
        activeRef.current?.threadId ??
        selectedSnapshot?.activeBinding?.providerThreadId;
      const matchesThread = (threadId: unknown) =>
        !!expectedThread && threadId === expectedThread;
      const owns = (send: PendingSubmission | null) =>
        !!send?.threadId &&
        send.threadId === payload.threadId &&
        send.turnId === payload.turnId &&
        send.epoch === payload.epoch;
      const ownsHere = owns(ownerHere);

      if (payload.kind === "connectionClosed") {
        for (const [turn, said] of turnTextRef.current)
          if (said.epoch === payload.epoch) turnTextRef.current.delete(turn);
        completedTurnsRef.current.set(terminalKey(payload.epoch, "", ""), {
          status: "connection closed",
          reason: null,
        });
        // Each conversation's turn has its own connection, so this ends only
        // the sends it carried.
        for (const send of sends)
          if (send.epoch === payload.epoch)
            finishSubmission("connection closed", null, send);
        const hostHere = turnIn(activeTurnsRef.current, sessionRef.current);
        if (
          !ownerHere &&
          activeRef.current &&
          (hostHere?.epoch ?? payload.epoch) === payload.epoch
        ) {
          // A turn adopted from hydration cannot finish once its connection
          // is gone; leaving it active locks the composer until navigation.
          activeRef.current = null;
          setActive(null);
          clearStream();
          const selected = sessionRef.current;
          // Hydrate only when reconciliation settled the turn: hydrating an
          // unchanged snapshot would re-adopt the dead turn.
          if (selected)
            void runtimeClient
              .reconcileSession(selected)
              .then((changed) =>
                changed && sessionRef.current === selected
                  ? hydrate(selected)
                  : undefined,
              )
              .catch(() => undefined);
        }
        setRequests((old) =>
          old.filter((request) => request.epoch !== payload.epoch),
        );
      }

      // An automation may start a turn on the viewed conversation's thread;
      // adopt it so its deltas end in a real message, not a frozen bubble.
      if (
        payload.kind === "turnStarted" &&
        !ownerHere &&
        !activeRef.current &&
        matchesThread(payload.threadId) &&
        typeof payload.turnId === "string"
      ) {
        const selected = sessionRef.current;
        const threadId = String(payload.threadId),
          turnId = payload.turnId;
        setPendingUser(null);
        clearStream();
        void refreshActiveTurn().then((turns) => {
          const host = turnIn(turns, selected);
          if (
            disposed() ||
            sessionRef.current !== selected ||
            !host ||
            host.automated ||
            host.threadId !== threadId ||
            host.turnId !== turnId ||
            completedTurnsRef.current.has(
              terminalKey(payload.epoch, threadId, turnId),
            )
          )
            return;
          const turn = { threadId, turnId };
          activeRef.current = turn;
          setActive(turn);
        });
      }

      if (
        payload.kind === "queueChanged" &&
        payload.sessionId === sessionRef.current
      )
        setQueueRevision((revision) => revision + 1);

      if (
        payload.kind === "sessionTitleUpdated" &&
        typeof payload.sessionId === "string"
      )
        void refreshSessionRecord(payload.sessionId).catch(() => undefined);
      if (
        payload.kind === "sessionTitleFailed" &&
        payload.sessionId === sessionRef.current
      )
        setError(
          `Automatic title unavailable: ${workbenchErrorMessage(payload.error ?? "")}. Rename the conversation from its menu.`,
        );

      if (
        payload.kind === "protocolWarning" &&
        typeof payload.message === "string"
      ) {
        reportConnectionWarning(
          { missedProblemsRef, sessionRef, setError, setWarnings },
          sends.find((send) => send.epoch === payload.epoch)?.sessionId ??
            owner?.sessionId ??
            (activeRef.current ? sessionRef.current : null),
          payload.message,
        );
      }

      // The step the streamed response is taking, under its last message.
      observeLiveActivity(streamStore, payload, {
        record: matchesThread(payload.threadId) && (!ownerHere || ownsHere),
        sessionId: sessionRef.current,
        root: (selectedSnapshot?.folder ?? selectedSnapshot?.workspace)?.root,
      });

      if (
        (payload.kind === "itemStarted" || payload.kind === "itemCompleted") &&
        payload.itemKind === "fileChange" &&
        typeof payload.itemId === "string" &&
        payload.item &&
        typeof payload.item === "object"
      ) {
        const { itemId, item } = payload;
        setFileChanges((old) => {
          const changes = new Map(old);
          changes.delete(itemId);
          changes.set(itemId, item as Record<string, unknown>);
          if (changes.size > FILE_CHANGE_LIMIT)
            changes.delete(changes.keys().next().value!);
          return changes;
        });
      }

      // Keep every thread's requests: one may belong to a running turn in a
      // conversation the researcher has left. The page filters by thread.
      if (payload.kind === "serverRequest")
        setRequests((old) =>
          old.some(
            (item) =>
              item.requestId === payload.requestId &&
              item.epoch === payload.epoch,
          )
            ? old
            : [...old, payload],
        );
      if (payload.kind === "serverRequestResolved")
        setRequests((old) =>
          old.filter(
            (item) =>
              item.requestId !== payload.requestId ||
              item.epoch !== payload.epoch,
          ),
        );

      if (
        payload.kind === "agentMessageDelta" &&
        typeof payload.turnId === "string"
      ) {
        const said = turnTextRef.current;
        said.set(
          payload.turnId,
          Object.assign(
            addTurnText(
              said.get(payload.turnId) ?? null,
              payload.turnId,
              typeof payload.itemId === "string" ? payload.itemId : null,
              String(payload.delta ?? ""),
            ),
            { epoch: payload.epoch },
          ),
        );
        if (said.size > TURN_TEXT_LIMIT) said.delete(said.keys().next().value!);
      }

      if (
        payload.kind === "agentMessageDelta" &&
        matchesThread(payload.threadId) &&
        (!ownerHere || ownsHere)
      ) {
        // A turn can write several assistant messages (a preamble before a
        // tool call, then the answer); keep them apart as the transcript does.
        const itemId =
          typeof payload.itemId === "string" ? payload.itemId : null;
        const separator =
          itemId && streamItemRef.current && itemId !== streamItemRef.current
            ? "\n\n"
            : "";
        if (itemId) streamItemRef.current = itemId;
        streamBufferRef.current += separator + String(payload.delta ?? "");
        if (streamFlushRef.current === null)
          streamFlushRef.current = window.setTimeout(
            () => {
              const delta = streamBufferRef.current;
              streamBufferRef.current = "";
              streamFlushRef.current = null;
              if (delta && sessionRef.current === selectedSnapshot?.session.id)
                setStream((old) => old + delta);
            },
            streamFlushDelay(streamStore.get().length, streamStore.renderMs()),
          );
      }

      if (payload.kind === "turnCompleted") {
        if (typeof payload.turnId === "string")
          turnTextRef.current.delete(payload.turnId);
        const key = terminalKey(
          payload.epoch,
          payload.threadId,
          payload.turnId,
        );
        const status = String(payload.status ?? "failed");
        const reason = turnFailureReason(
          (payload.turn as { error?: unknown } | undefined)?.error,
        );
        completedTurnsRef.current.set(key, { status, reason });
        if (completedTurnsRef.current.size > 100) {
          const oldest = completedTurnsRef.current.keys().next().value;
          if (oldest) completedTurnsRef.current.delete(oldest);
        }
        const send = sends.find(owns);
        if (send) finishSubmission(status, reason, send);
        else if (
          !ownerHere &&
          matchesThread(payload.threadId) &&
          (!activeRef.current || activeRef.current.turnId === payload.turnId)
        ) {
          activeRef.current = null;
          setActive(null);
          flushStream();
          const selected = sessionRef.current;
          if (selected) void settleTurn(selected);
        }
      }
    },
    [
      finishSubmission,
      activeRef,
      clearStream,
      completedTurnsRef,
      flushStream,
      hydrate,
      missedProblemsRef,
      observeActiveTurn,
      observeAdoptedSend,
      refreshActiveTurn,
      refreshSessionRecord,
      sessionRef,
      setActive,
      setError,
      setFileChanges,
      setPendingUser,
      setQueueRevision,
      setRequests,
      setStream,
      setWarnings,
      settleTurn,
      snapshotRef,
      streamBufferRef,
      streamFlushRef,
      streamItemRef,
      streamStore,
      submissionIn,
      submissionRef,
      backgroundSendsRef,
      activeTurnsRef,
      turnTextRef,
    ],
  );

  const disposeEvents = useCallback(() => {
    if (streamFlushRef.current !== null)
      window.clearTimeout(streamFlushRef.current);
    streamFlushRef.current = null;
    streamBufferRef.current = "";
    streamItemRef.current = null;
  }, [streamFlushRef, streamBufferRef, streamItemRef]);
  return {
    finishSubmission,
    observeEvent,
    onSubscribed: refreshActiveTurn,
    disposeEvents,
  };
}
