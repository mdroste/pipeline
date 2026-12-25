import { useCallback, useEffect, useRef, useState } from "react";
import { appEvents } from "../lib/appEvents";
import { workspaceClient } from "../lib/workbench/workspaceClient";
import type { Workspace } from "../lib/workbench/sessionTypes";
import { workbenchErrorMessage } from "../lib/workbenchError";
import { useConversationActions } from "./useConversationActions";
import useWorkspaceEntry from "./useWorkspaceEntry";
import useWorkspaceModelCatalog from "./useWorkspaceModelCatalog";
import type { WorkspaceEntryTarget } from "./useWorkspaceRouteEntry";
import useConversationActivity from "./workspace/useConversationActivity";
import useConversationSends from "./workspace/useConversationSends";
import { useConversationTransitions } from "./workspace/useConversationTransitions";
import useHostSentTurn from "./workspace/useHostSentTurn";
import useSessionNavigation from "./workspace/useSessionNavigation";
import useTranscriptReading from "./workspace/useTranscriptReading";
import {
  useWorkspaceChrome,
  useWorkspaceChromeSession,
  useWorkspaceSurfacePreference,
} from "./workspace/useWorkspaceChrome";
import { useWorkspaceConversationEvents } from "./workspace/useWorkspaceConversationEvents";
import { useWorkspaceConversationRuntime } from "./workspace/useWorkspaceConversationRuntime";
import {
  useProjectSessions,
  useSelectionEffects,
  useWorkspaceSelection,
} from "./workspace/useWorkspaceSelection";
import { useWorkspaceSessionMutations } from "./workspace/useWorkspaceSessionMutations";
import {
  useWorkspaceDraftAutosave,
  useWorkspaceSessionPersistence,
} from "./workspace/useWorkspaceSessionPersistence";

export function useWorkspacePageController({
  entryTarget,
  entryRequest = 0,
  entrySurface,
  newProjectRequest = 0,
  onNewProjectRequestHandled,
}: {
  entryTarget?: WorkspaceEntryTarget;
  entryRequest?: number;
  entrySurface?: "chat" | "project";
  newProjectRequest?: number;
  onNewProjectRequestHandled?: () => void;
}) {
  const selection = useWorkspaceSelection(entryTarget);
  const { setWorkspaces, workspaceId, sessions, sessionId, openingSession } =
    selection;
  const [contextBusy, setContextBusy] = useState(false);
  const contextBusyRef = useRef(false);
  const chrome = useWorkspaceChrome(workspaceId, entrySurface, contextBusyRef);
  const { surface } = chrome;
  const conversation = useWorkspaceConversationRuntime(
    sessionId,
    selection.setSessions,
  );
  const { snapshot, refreshRequests, setError } = conversation;
  const messageRef = useRef<HTMLTextAreaElement>(null);
  // The conversation being opened, which takes keyboard focus once it loads.
  const composerFocusFor = useRef<string | null>(null);
  // The route entry the page has finished applying. Its pane is revealed in the
  // next commit, so the desk of a project being left keeps its layout and the
  // desk of the next project is already there to see the request.
  const [entryApplied, setEntryApplied] = useState(0);
  useWorkspaceEntry({
    workspaceId,
    entryRequest,
    entryApplied: entryTarget ? entryApplied : entryRequest,
    entrySurface,
    newProjectRequest,
    onNewProjectRequestHandled,
    setSurface: chrome.setSurface,
    setProjectRequest: chrome.setProjectRequest,
    setAssistantRequest: chrome.setAssistantRequest,
    setProjectDialog: chrome.setProjectDialog,
  });
  const persistence = useWorkspaceSessionPersistence(conversation);
  const { saveCurrentDraft } = persistence;
  const projectSessions = useProjectSessions(selection, setError);
  const { loadSessions, showArchived } = projectSessions;

  useEffect(() => {
    let disposed = false;
    // App-owned conversations remain available even when an installed Codex
    // update changes or temporarily breaks the optional live runtime.
    void workspaceClient
      .listWorkspaces(true)
      .then((listed) => {
        if (disposed) return;
        // A list begun before a rename can finish after the saved record arrives.
        setWorkspaces((current) => {
          const byId = new Map(current.map((item) => [item.id, item]));
          return listed.workspaces.map((item) => {
            const saved = byId.get(item.id);
            return saved && saved.revision > item.revision ? saved : item;
          });
        });
      })
      .catch((cause) => {
        if (!disposed) setError(workbenchErrorMessage(cause));
      });
    void refreshRequests(() => !disposed).catch((cause) => {
      if (!disposed) setError(workbenchErrorMessage(cause));
    });
    return () => {
      disposed = true;
    };
  }, [surface, openingSession]);

  useWorkspaceModelCatalog(
    surface,
    openingSession,
    snapshot?.session.id,
    conversation.runtime,
    conversation.setModels,
    setError,
  );
  useSelectionEffects(selection, projectSessions, chrome, conversation);
  useWorkspaceChromeSession(chrome, sessionId);

  useEffect(
    () => conversation.reconcileSelection(() => reading.showNewest()),
    [conversation.reconcileSelection],
  );

  useEffect(() => {
    if (!sessionId || snapshot?.session.id !== sessionId) return;
    if (composerFocusFor.current !== sessionId) return;
    composerFocusFor.current = null;
    messageRef.current?.focus({ preventScroll: true });
  }, [sessionId, snapshot?.session.id]);

  const { startingQueued } = useHostSentTurn(conversation);
  // The host is preparing the conversation's files, which a save would disturb.
  useWorkspaceDraftAutosave(
    conversation,
    persistence,
    contextBusy || startingQueued,
  );

  const { finishSubmission } = useWorkspaceConversationEvents(
    useConversationTransitions({
      ...conversation,
      persistDraft: persistence.persistDraft,
    }),
  );

  useWorkspaceSurfacePreference(surface);
  const updateProjectWorkspace = useCallback(
    (next: Workspace) =>
      setWorkspaces((old) => [next, ...old.filter((w) => w.id !== next.id)]),
    [setWorkspaces],
  );
  useEffect(
    () =>
      appEvents.on("projects-changed", ({ updated }) => {
        if (updated) updateProjectWorkspace(updated);
      }),
    [updateProjectWorkspace],
  );

  const mutations = useWorkspaceSessionMutations({
    workspaceId,
    showArchived,
    sessionRef: conversation.sessionRef,
    saveCurrentDraft,
    loadSessions,
    refreshSessionRecord: conversation.refreshSessionRecord,
    hydrate: conversation.hydrate,
    setSnapshot: conversation.setSnapshot,
    setSessionId: selection.setSessionId,
    setSessions: selection.setSessions,
    setWorkspaceId: selection.setWorkspaceId,
    setError,
  });
  const actions = useConversationActions({
    sessionId,
    sessionRef: conversation.sessionRef,
    snapshotRef: conversation.snapshotRef,
    activeRef: conversation.activeRef,
    hydrate: conversation.hydrate,
  });
  const reading = useTranscriptReading(conversation, entryTarget);
  const sends = useConversationSends(
    conversation,
    persistence,
    finishSubmission,
    contextBusyRef,
    reading.showNewest,
  );
  const activity = useConversationActivity(conversation, sessions);
  const navigation = useSessionNavigation({
    selection,
    chrome,
    conversation,
    loadSessions,
    saveCurrentDraft,
    contextBusyRef,
    setContextBusy,
    composerFocusFor,
    entry: {
      request: entryRequest,
      target: entryTarget,
      onApplied: setEntryApplied,
    },
  });

  // Each part belongs to the hook that made it; nothing is copied between them.
  return {
    selection,
    chrome,
    projectSessions,
    navigation,
    updateProjectWorkspace,
    conversation,
    startingQueued,
    persistence,
    transcript: reading,
    messageRef,
    sends,
    activity,
    actions,
    mutations,
    context: { contextBusy, setContextBusy, contextBusyRef },
  };
}
export type WorkspacePageController = ReturnType<
  typeof useWorkspacePageController
>;
