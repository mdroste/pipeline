import { useCallback, useEffect, useRef, type RefObject } from "react";
import { preloadTranscript } from "../../components/transcriptPreload";
import { appEvents } from "../../lib/appEvents";
import { deskClient, type ContextItem } from "../../lib/deskClient";
import { clearDeskObjects } from "../../lib/deskLayout";
import { conversationClient } from "../../lib/workbench/conversationClient";
import type {
  WorkbenchSession,
  Workspace,
} from "../../lib/workbench/sessionTypes";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { asContextItems } from "../../lib/workspaceAttachments";
import { confirmDiscardUnsavedText } from "../../lib/unsavedText";
import { isWorkspaceDestination } from "../../lib/workspaceNavigation";
import { newOperation } from "../../lib/workspaceSessionState";
import {
  useWorkspaceRouteEntry,
  type WorkspaceEntryTarget,
} from "../useWorkspaceRouteEntry";
import type { WorkspaceChrome } from "./useWorkspaceChrome";
import type { WorkspaceConversationRuntime } from "./useWorkspaceConversationRuntime";
import type {
  ProjectSessions,
  WorkspaceSelection,
} from "./useWorkspaceSelection";

/**
 * Every way the page opens another project or conversation. Each saves the
 * draft first, and one started later replaces one still under way. Opening
 * another project closes this one's views, so it first asks about text typed
 * into them that is not saved; a route is asked about before it is committed.
 */
export default function useSessionNavigation({
  selection,
  chrome,
  conversation,
  loadSessions,
  saveCurrentDraft,
  contextBusyRef,
  setContextBusy,
  composerFocusFor,
  entry,
}: {
  selection: WorkspaceSelection;
  chrome: WorkspaceChrome;
  conversation: WorkspaceConversationRuntime;
  loadSessions: ProjectSessions["loadSessions"];
  saveCurrentDraft: () => Promise<void>;
  contextBusyRef: RefObject<boolean>;
  setContextBusy: (busy: boolean) => void;
  /** The conversation being opened, which takes keyboard focus once it loads. */
  composerFocusFor: RefObject<string | null>;
  entry: {
    request: number;
    target: WorkspaceEntryTarget | undefined;
    onApplied: (request: number) => void;
  };
}) {
  const {
    workspaceId,
    setWorkspaceId,
    workspaceRef,
    setWorkspaces,
    selectedProject,
    sessions,
    setSessions,
    sessionId,
    setSessionId,
    sessionListSequence,
    enteringRoute,
    setInitialRoute,
    resolving,
    routedSession,
  } = selection;
  const {
    harnessEditor,
    setAssistantRequest,
    setDestinationState,
    setInspector,
    setProjectDialog,
    setSurface,
  } = chrome;
  const { hydrate, sessionRef, setError, setSnapshot, snapshotRef } =
    conversation;
  const navigationGeneration = useRef(0);

  const selectProject = useCallback(
    async (id: string | null) => {
      if (contextBusyRef.current || harnessEditor) return;
      const generation = ++navigationGeneration.current;
      if (id !== workspaceId && !(await confirmDiscardUnsavedText())) return;
      if (generation !== navigationGeneration.current) return;
      await saveCurrentDraft();
      if (generation !== navigationGeneration.current) return;
      if (id) {
        clearDeskObjects(id);
        setDestinationState({ workspaceId: id, tab: "overview" });
        if (id === workspaceId)
          appEvents.emit("workspace-destination", {
            workspaceId: id,
            tab: "overview",
          });
        else selectedProject.current = id;
      }
      if (id !== workspaceId) {
        setSnapshot(null);
        setSessionId(null);
        setSessions([]);
        setWorkspaceId(id);
      }
      setSurface(id ? "project" : "chat");
      setInspector(null);
    },
    [
      harnessEditor,
      saveCurrentDraft,
      workspaceId,
      contextBusyRef,
      selectedProject,
      setDestinationState,
      setInspector,
      setSessionId,
      setSessions,
      setSnapshot,
      setSurface,
      setWorkspaceId,
    ],
  );

  // Opening the selected conversation again changes no state, so nothing else
  // would load one whose first load failed.
  const retryFailedLoad = useCallback(
    (id: string) => {
      if (snapshotRef.current?.session.id === id) return;
      setError(null);
      void hydrate(id);
    },
    [hydrate],
  );

  const selectSession = useCallback(
    async (id: string) => {
      if (contextBusyRef.current || harnessEditor) return false;
      const generation = ++navigationGeneration.current;
      if (id !== sessionId && sessions.find((s) => s.id === id)?.started)
        void preloadTranscript();
      await saveCurrentDraft();
      if (generation !== navigationGeneration.current) return false;
      if (id !== sessionId) {
        composerFocusFor.current = id;
        setSnapshot(null);
      }
      setSessionId(id);
      if (id === sessionId) retryFailedLoad(id);
      if (!workspaceId) setSurface("chat");
      setAssistantRequest((value) => value + 1);
      return true;
    },
    [
      harnessEditor,
      retryFailedLoad,
      saveCurrentDraft,
      sessionId,
      workspaceId,
      sessions,
      composerFocusFor,
      contextBusyRef,
      setAssistantRequest,
      setSessionId,
      setSnapshot,
      setSurface,
    ],
  );

  /** Leaves no conversation selected, as when its last tab closes. */
  const closeSession = async () => {
    if (contextBusyRef.current || harnessEditor) return false;
    const generation = ++navigationGeneration.current;
    await saveCurrentDraft();
    if (generation !== navigationGeneration.current) return false;
    setSnapshot(null);
    setSessionId(null);
    return true;
  };

  const createSession = async () => {
    if (contextBusyRef.current || harnessEditor) return;
    const generation = ++navigationGeneration.current;
    await saveCurrentDraft();
    if (generation !== navigationGeneration.current) return;
    const created = await conversationClient.createSession({
      workspaceId,
      title: "New conversation",
      operationId: newOperation("create-session"),
    });
    if (
      generation !== navigationGeneration.current ||
      workspaceId !== workspaceRef.current
    )
      return;
    await loadSessions(workspaceId, undefined, true);
    if (
      generation !== navigationGeneration.current ||
      workspaceId !== workspaceRef.current
    )
      return;
    appEvents.emit("conversations-changed", {});
    composerFocusFor.current = created.record.id;
    setSnapshot(null);
    setSessionId(created.record.id);
    if (!workspaceId) setSurface("chat");
    setAssistantRequest((value) => value + 1);
  };

  const projectCreated = async (created: Workspace) => {
    ++navigationGeneration.current;
    await saveCurrentDraft();
    setWorkspaces((old) => [
      created,
      ...old.filter((item) => item.id !== created.id),
    ]);
    // The project exists either way. Opening it closes the views of the one
    // on screen, so the researcher may stay there and open it later.
    if (!(await confirmDiscardUnsavedText())) {
      setProjectDialog(false);
      return;
    }
    setWorkspaceId(created.id);
    setSessionId(null);
    setSnapshot(null);
    setSurface("project");
    setProjectDialog(false);
    await loadSessions(created.id);
  };

  const openResearchConversation = useCallback(
    async (text: string, checkpoint?: string, contextItems?: ContextItem[]) => {
      if (!workspaceId) return;
      const generation = ++navigationGeneration.current;
      await saveCurrentDraft();
      if (generation !== navigationGeneration.current) return;
      let session: WorkbenchSession;
      if (checkpoint) {
        const { projectClient } = await import("../../lib/projectClient");
        session = await projectClient.taskSession(workspaceId, checkpoint);
      } else {
        session = (
          await conversationClient.createSession({
            workspaceId,
            // The default title, so the first reply names the conversation.
            title: "New conversation",
            operationId: newOperation("selection-chat"),
          })
        ).record;
        session = (
          await conversationClient.updateSession({
            sessionId: session.id,
            expectedRevision: session.revision,
            operationId: newOperation("selection-context"),
            draft: text,
          })
        ).record;
      }
      if (
        generation !== navigationGeneration.current ||
        workspaceId !== workspaceRef.current
      )
        return;
      await loadSessions(workspaceId, undefined, true);
      if (contextItems?.length)
        await deskClient.saveContext(
          session.id,
          { revision: 0, items: [] },
          contextItems,
        );
      if (
        generation !== navigationGeneration.current ||
        workspaceId !== workspaceRef.current
      )
        return;
      appEvents.emit("conversations-changed", {});
      setSessionId(session.id);
      setSurface("project");
      setAssistantRequest((value) => value + 1);
    },
    [
      loadSessions,
      saveCurrentDraft,
      workspaceId,
      workspaceRef,
      setAssistantRequest,
      setSessionId,
      setSurface,
    ],
  );
  useEffect(() => {
    return appEvents.on("context-add", (detail) => {
      if (
        sessionId ||
        !workspaceId ||
        detail.workspaceId !== workspaceId ||
        !detail.objects.length ||
        contextBusyRef.current
      )
        return;
      contextBusyRef.current = true;
      setContextBusy(true);
      void openResearchConversation(
        "Work with this exact research source.",
        undefined,
        asContextItems(detail.objects),
      )
        .catch((cause) => setError(workbenchErrorMessage(cause)))
        .finally(() => {
          contextBusyRef.current = false;
          setContextBusy(false);
        });
    });
  }, [
    sessionId,
    workspaceId,
    openResearchConversation,
    contextBusyRef,
    setContextBusy,
    setError,
  ]);
  useWorkspaceRouteEntry(
    entry.request,
    entry.target,
    async (target, current) => {
      enteringRoute.current = true;
      if (target.messageId) void preloadTranscript();
      try {
        const generation = ++navigationGeneration.current;
        await saveCurrentDraft();
        const selected = target.sessionId
          ? await conversationClient.sessionSnapshot(target.sessionId)
          : null;
        if (!current() || generation !== navigationGeneration.current) return;
        const project = selected
          ? selected.session.workspaceId
          : target.projectId;
        if (
          project !== undefined &&
          (project !== workspaceId ||
            (target.sessionId !== undefined &&
              target.sessionId !== sessionRef.current))
        ) {
          conversation.navigateTo(target.sessionId ?? null);
          sessionListSequence.current++;
          routedSession.current =
            resolving || project !== workspaceRef.current
              ? (target.sessionId ?? null)
              : null;
          composerFocusFor.current = target.sessionId ?? null;
          setWorkspaceId(project);
          setSessionId(target.sessionId ?? null);
          if (project !== workspaceId) setSessions([]);
          // The sequence above retired any list load in flight, and an
          // unchanged project starts no other. The target may be archived or
          // on a later page, so the list must not choose a different one.
          else if (!resolving) void loadSessions(project, false, true);
        } else if (target.sessionId) {
          retryFailedLoad(target.sessionId);
        }
        const entered = project ?? workspaceId;
        const landing =
          target.surface ?? (target.sessionId ? "chat" : "project");
        if (target.destination && isWorkspaceDestination(target.destination)) {
          setDestinationState({
            workspaceId: entered,
            tab: target.destination,
          });
          // A link names where to land, so a research item left open must not
          // cover it. A relaunch (request 0) restores the view as it was left.
          if (entered && entry.request > 0 && landing === "project") {
            clearDeskObjects(entered);
            appEvents.emit("workspace-destination", {
              workspaceId: entered,
              tab: target.destination,
            });
          }
        }
        setSurface(landing);
        setInspector(null);
        entry.onApplied(entry.request);
      } finally {
        if (current()) {
          enteringRoute.current = false;
          setInitialRoute(false);
        }
      }
    },
    (cause) => setError(workbenchErrorMessage(cause)),
  );

  return {
    selectProject,
    selectSession,
    createSession,
    closeSession,
    projectCreated,
    openResearchConversation,
  };
}
