import { useCallback, useEffect, useRef } from "react";
import { flushDrafts } from "../../lib/flushDrafts";
import { conversationClient } from "../../lib/workbench/conversationClient";
import {
  addressChanged,
  mergeSessionSnapshot,
  newOperation,
  saveWorkspaceDraft,
} from "../../lib/workspaceSessionState";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { conversationProvider } from "../../lib/workspaceProviders";
import { savedSecondModel, type SecondChoice } from "../../lib/secondModel";
import type { WorkspaceConversationState } from "./useWorkspaceConversationRuntime";
import type { ChatApprovalMode } from "../../lib/workbench/runtimeTypes";
import useDraftRecipient from "./useDraftRecipient";

type PersistenceContext = Pick<
  WorkspaceConversationState,
  | "sessionId"
  | "snapshot"
  | "runtime"
  | "sessionRef"
  | "snapshotRef"
  | "activeRef"
  | "submittingRef"
  | "draftStore"
  | "draftEditRevision"
  | "draftOwedRef"
  | "setSnapshot"
  | "setError"
  | "setModel"
  | "setEffort"
  | "setRuntime"
>;
/** Drafts and model selections share this one revision-ordered write lane. */
export function useWorkspaceSessionPersistence({
  sessionId,
  snapshot,
  runtime,
  sessionRef,
  snapshotRef,
  activeRef,
  submittingRef,
  draftStore,
  draftEditRevision,
  draftOwedRef,
  setSnapshot,
  setError,
  setModel,
  setEffort,
  setRuntime,
}: PersistenceContext) {
  const destination = useDraftRecipient(
    snapshot?.session.id === sessionId ? snapshot.session : null,
  );
  const readRecipient = destination.read;
  // The writes are serialized, but a second-model change must never mask
  // failure of the primary model's save or prevent its rollback.
  const selectionSaveRef = useRef<Promise<void>>(Promise.resolve());
  const secondSaveRef = useRef<Promise<void>>(Promise.resolve());
  // A just-completed save may not have rendered yet when Send resumes.
  const savedRevision = useRef(new Map<string, number>());
  const sessionWriteRef = useRef<Promise<unknown>>(Promise.resolve());
  const draftSaveRef = useRef<Promise<unknown>>(Promise.resolve());
  const persistDraft = useCallback(
    (selectedSession: string, text: string, expectedSent?: string) => {
      const recipient = readRecipient(selectedSession);
      // Navigation can flush a draft while its debounce save is in flight.
      const pending = sessionWriteRef.current
        .catch(() => undefined)
        .then(() =>
          saveWorkspaceDraft(
            selectedSession,
            text,
            expectedSent,
            Boolean(activeRef.current) &&
              sessionRef.current === selectedSession,
            recipient,
          ),
        )
        .then((next) => {
          savedRevision.current.set(selectedSession, next.session.revision);
          if (sessionRef.current === selectedSession)
            setSnapshot((old) => mergeSessionSnapshot(old, next));
          return next;
        });
      draftSaveRef.current = pending;
      sessionWriteRef.current = pending;
      return pending;
    },
    [readRecipient],
  );

  // Track only drafts with an outstanding queue write. The visible store
  // forgets a draft on navigation and a completed flush removes its cache.
  const queueWrites = useRef(new Map<string, { text: string }>());
  const editDraft = (text: string) => {
    const writing = sessionId && queueWrites.current.get(sessionId);
    if (writing) writing.text = text;
    // A message box left meanwhile can still finish an edit, which must not
    // reach the conversation now on screen.
    const here = sessionRef.current === sessionId;
    if (here) draftEditRevision.current += 1;
    if (sessionId)
      try {
        localStorage.setItem(`pipeline.pendingDraft.${sessionId}`, text);
      } catch {
        /* Server debounce remains available. */
      }
    if (here && sessionId) draftStore.set(sessionId, text);
  };
  const beginQueue = (sent: string) => {
    if (!sessionId) return;
    const pending = { text: sent };
    queueWrites.current.set(sessionId, pending);
    return (accepted: boolean) => {
      if (queueWrites.current.get(sessionId) !== pending) return;
      queueWrites.current.delete(sessionId);
      if (!accepted) return;
      const attached =
        sessionRef.current === sessionId &&
        snapshotRef.current?.session.id === sessionId;
      const latest = attached ? draftStore.get(sessionId) : pending.text;
      if (!latest.startsWith(sent)) return;
      const rest = latest.slice(sent.length).trimStart();
      editDraft(rest);
      if (!attached)
        void persistDraft(sessionId, rest, latest).catch(() => undefined);
    };
  };
  useEffect(
    () => () => {
      const id = sessionRef.current;
      if (
        id &&
        snapshotRef.current?.session.id === id &&
        draftOwedRef.current !== id &&
        !submittingRef.current
      )
        void persistDraft(id, draftStore.get(id)).catch(() => undefined);
    },
    [persistDraft, draftStore],
  );
  // Only sending depends on a selection save. Leaving must still work when
  // one failed, or that one failure would hold the researcher on this page.
  const saveCurrentDraft = useCallback(async () => {
    flushDrafts();
    await Promise.allSettled([selectionSaveRef.current, secondSaveRef.current]);
    const id = sessionRef.current;
    if (
      id &&
      snapshotRef.current?.session.id === id &&
      draftOwedRef.current !== id &&
      !submittingRef.current
    )
      await persistDraft(id, draftStore.get(id));
  }, [persistDraft, draftStore]);

  /**
   * Saves the model, thinking and connection. `approvalMode` and `mode` save
   * the Access choice with them; a null `mode` follows the inherited one.
   */
  const saveSelection = (
    nextModel: string,
    nextEffort: string,
    nextRuntime = runtime,
    approvalMode?: ChatApprovalMode,
    mode?: "inspect" | "edit" | null,
  ) => {
    const access = approvalMode !== undefined || mode !== undefined;
    const selectedSession = sessionRef.current;
    if (!selectedSession) return;
    const pending = sessionWriteRef.current
      .catch(() => undefined)
      .then(async () => {
        const latest =
          await conversationClient.sessionSnapshot(selectedSession);
        const overrides: Record<string, unknown> = {
          ...latest.session.overrides,
          runtime: nextRuntime,
          model: nextModel || null,
          effort: nextEffort || null,
          ...(approvalMode ? { approvalMode } : {}),
          ...(mode ? { mode } : {}),
        };
        if (mode === null) delete overrides.mode;
        const updated = await conversationClient.updateSession({
          sessionId: latest.session.id,
          expectedRevision: latest.session.revision,
          operationId: newOperation("model-selection"),
          overrides,
        });
        savedRevision.current.set(selectedSession, updated.record.revision);
        if (sessionRef.current === selectedSession) {
          setSnapshot((old) =>
            mergeSessionSnapshot(old, {
              ...latest,
              session: updated.record,
              sequence: updated.sequence,
            }),
          );
        }
      });
    sessionWriteRef.current = pending;
    selectionSaveRef.current = pending;
    void pending.catch((cause) => {
      // The failed choice is reverted below, so it must not hold back a later
      // send in this conversation or any other. A send already waiting on this
      // save still fails, because it was going out with that choice.
      const latest = selectionSaveRef.current === pending;
      if (latest) selectionSaveRef.current = Promise.resolve();
      if (sessionRef.current !== selectedSession) return;
      setError(
        access
          ? `Couldn't save the access setting: ${workbenchErrorMessage(cause)}. Choose it again to retry.`
          : `Couldn't save the model selection: ${workbenchErrorMessage(cause)}. Select the model again to retry.`,
      );
      // Show what is saved, so selecting the same model again counts as a
      // change. A newer selection speaks for itself.
      const saved = snapshotRef.current;
      if (!latest || !saved) return;
      if (saved.session.id !== selectedSession) return;
      const { overrides } = saved.session;
      setRuntime(conversationProvider(overrides.runtime));
      setModel(typeof overrides.model === "string" ? overrides.model : "");
      setEffort(typeof overrides.effort === "string" ? overrides.effort : "");
    });
  };

  // A send waits for this save, so choosing a second model and asking it can
  // be one click.
  const saveSecondModel = async (next: SecondChoice | null) => {
    const selectedSession = sessionRef.current;
    if (!selectedSession) return;
    const pending = sessionWriteRef.current
      .catch(() => undefined)
      .then(async () => {
        const latest =
          await conversationClient.sessionSnapshot(selectedSession);
        const updated = await conversationClient.updateSession({
          sessionId: latest.session.id,
          expectedRevision: latest.session.revision,
          operationId: newOperation("second-model"),
          overrides: {
            ...latest.session.overrides,
            secondModel: savedSecondModel(next),
          },
        });
        savedRevision.current.set(selectedSession, updated.record.revision);
        if (sessionRef.current === selectedSession)
          setSnapshot((old) =>
            mergeSessionSnapshot(old, {
              ...latest,
              session: updated.record,
              sequence: updated.sequence,
            }),
          );
      });
    sessionWriteRef.current = pending;
    secondSaveRef.current = pending;
    return pending.then(
      () => true,
      (cause) => {
        if (secondSaveRef.current === pending)
          secondSaveRef.current = Promise.resolve();
        if (sessionRef.current === selectedSession)
          setError(
            `The second model could not be saved: ${workbenchErrorMessage(cause)}. Choose it again to retry.`,
          );
        return false;
      },
    );
  };

  return {
    persistDraft,
    editDraft,
    beginQueue,
    saveCurrentDraft,
    saveSelection,
    saveSecondModel,
    selectionSaveRef,
    secondSaveRef,
    savedRevision,
    destination,
    draftSaveRef,
  };
}
export type WorkspaceSessionPersistence = ReturnType<
  typeof useWorkspaceSessionPersistence
>;

/** Registered after selection reconciliation, before the native event bridge. */
export function useWorkspaceDraftAutosave(
  conversation: WorkspaceConversationState,
  persistence: WorkspaceSessionPersistence,
  contextBusy: boolean,
) {
  const {
    active,
    draftStore,
    pendingUser,
    sessionId,
    sessionRef,
    snapshot,
    submitting,
    setError,
  } = conversation;
  const {
    persistDraft,
    destination: { address },
  } = persistence;
  useEffect(() => {
    const current = snapshot;
    if (
      !current ||
      current.session.id !== sessionId ||
      submitting ||
      contextBusy
    )
      return;
    const selectedSession = current.session.id;
    let timer: number | undefined;
    // Each change starts the wait again, without drawing the page.
    const schedule = () => {
      window.clearTimeout(timer);
      const text = draftStore.get(selectedSession);
      if (
        current.session.draft === text &&
        !addressChanged(current.session, text ? address : null)
      )
        return;
      timer = window.setTimeout(() => {
        // The browser keeps the text until a save lands, so a conversation the
        // researcher has left loses nothing when this message is dropped.
        void persistDraft(selectedSession, text).catch((cause) => {
          if (sessionRef.current === selectedSession)
            setError(
              `Draft could not be saved: ${workbenchErrorMessage(cause)}`,
            );
        });
      }, 350);
    };
    schedule();
    const stop = draftStore.subscribe(schedule);
    return () => {
      stop();
      window.clearTimeout(timer);
    };
  }, [
    active,
    address,
    contextBusy,
    draftStore,
    pendingUser,
    persistDraft,
    sessionId,
    sessionRef,
    snapshot,
    submitting,
  ]);
}
