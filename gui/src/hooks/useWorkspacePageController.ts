import { useConversationTransitions } from "./workspace/useConversationTransitions";
import {
  readOptionalPreference,
  writeOptionalPreference,
} from "../lib/optionalPreference";
import { useWorkspaceConversationRuntime } from "./workspace/useWorkspaceConversationRuntime";
import { useWorkspaceConversationEvents } from "./workspace/useWorkspaceConversationEvents";
import {
  activityNotices,
  conversationActivity,
} from "./workspace/conversationActivity";
import { createWorkspaceSubmission } from "./workspace/createWorkspaceSubmission";
import {
  useWorkspaceSessionPersistence,
  useWorkspaceDraftAutosave,
} from "./workspace/useWorkspaceSessionPersistence";
import { useWorkspaceSessionMutations } from "./workspace/useWorkspaceSessionMutations";
import {
  useWorkspaceChrome,
  useWorkspaceChromeSession,
  useWorkspaceSurfacePreference,
} from "./workspace/useWorkspaceChrome";
import useWorkspaceModelCatalog from "./useWorkspaceModelCatalog";
import useWorkspaceSessionList, {
  useOlderSessions,
} from "./useWorkspaceSessionList";
import useWorkspaceRequestResolution from "./useWorkspaceRequestResolution";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useConversationActions } from "./useConversationActions";
import useHostSentTurn from "./workspace/useHostSentTurn";
import useWorkspaceEntry from "./useWorkspaceEntry";
import { newOperation } from "../lib/workspaceSessionState";
import useWorkspaceTranscript from "./useWorkspaceTranscript";
import useMessageEntry from "./useMessageEntry";
import { isWorkspaceDestination } from "../lib/workspaceNavigation";
import { router } from "../lib/router";
import { payloadText, roleFor } from "../lib/workspaceTranscript";
import { deskClient, type ContextItem } from "../lib/deskClient";
import {
  secondKind,
  type SecondKind,
  savedSecondModel,
  secondModelSetting,
} from "../lib/secondModel";
import type { SendOptions } from "./workspace/submissionIntents";
import { appEvents } from "../lib/appEvents";
import { clearDeskObjects } from "../lib/deskLayout";
import { asContextItems } from "../lib/workspaceAttachments";
import {
  useWorkspaceRouteEntry,
  type WorkspaceEntryTarget,
} from "./useWorkspaceRouteEntry";
import { preloadTranscript } from "../components/transcriptPreload";
import { workspaceClient } from "../lib/workbench/workspaceClient";
import { conversationClient } from "../lib/workbench/conversationClient";
import { workbenchErrorMessage } from "../lib/workbenchError";
import type { WorkbenchEvent } from "../lib/workbench/runtimeTypes";
import type {
  WorkbenchSession,
  Workspace,
} from "../lib/workbench/sessionTypes";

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
  const [workspaces, setWorkspaces] = useState<Workspace[]>([]);
  const [workspaceId, setWorkspaceId] = useState<string | null>(
    () =>
      entryTarget?.projectId ??
      (entryTarget?.sessionId
        ? null
        : readOptionalPreference("pipeline.workspace.workspaceId")),
  );
  const [sessions, setSessions] = useState<WorkbenchSession[]>([]);
  const [sessionId, setSessionId] = useState<string | null>(() =>
    entryTarget?.sessionId || entryTarget?.projectId
      ? null
      : readOptionalPreference("pipeline.workspace.sessionId"),
  );
  const [contextBusy, setContextBusy] = useState(false);
  const contextBusyRef = useRef(false);
  const chrome = useWorkspaceChrome(workspaceId, entrySurface, contextBusyRef);
  const {
    inspector,
    setInspector,
    projectRequest,
    setProjectRequest,
    resetRequest,
    destination,
    setDestinationState,
    conversationMenuRef,
    assistantRequest,
    setAssistantRequest,
    harnessEditor,
    setHarnessEditor,
    inspectorTriggerRef,
    surface,
    setSurface,
    projectDialog,
    setProjectDialog,
    recordDestination,
    navigateProject,
    openInspector,
    closeInspector,
  } = chrome;
  const conversation = useWorkspaceConversationRuntime(sessionId, setSessions);
  const {
    snapshot,
    setSnapshot,
    models,
    setModels,
    model,
    setModel,
    runtime,
    setRuntime,
    effort,
    setEffort,
    draft,
    setDraft,
    streamStore,
    pendingUser,
    active,
    submitting,
    requests,
    setRequests,
    refreshRequests,
    error,
    setError,
    notice,
    warnings,
    submissionOwner,
    activeTurns,
    queueRevision,
    backgroundSendsRef,
    fileChanges,
    sessionRef,
    snapshotRef,
    activeRef,
    hydrate,
    refreshSessionRecord,
    acceptSnapshot,
  } = conversation;
  const [selectedMessage, setSelectedMessage] = useState<string | null>(null);
  const [jumpTarget, setJumpTarget] = useState<string | null>(null);
  const messageRef = useRef<HTMLTextAreaElement>(null);
  const transcriptRef = useRef<HTMLDivElement>(null);
  const followLatestRef = useRef(true);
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
    setSurface,
    setProjectRequest,
    setAssistantRequest,
    setProjectDialog,
  });
  const navigationGeneration = useRef(0);
  const workspaceRef = useRef(workspaceId);
  workspaceRef.current = workspaceId;
  const sessionListSequence = useRef(0);
  // A route entry being applied still names where the researcher is going; the
  // state on the way there must not replace it as the place to reopen.
  const enteringRoute = useRef(Boolean(entryTarget));
  // A deep link can name a conversation in another project, or one absent
  // from the first page. Wait for its project before choosing a list and
  // for its saved provider before connecting a model catalog.
  const [initialRoute, setInitialRoute] = useState(
    Boolean(entryTarget?.sessionId),
  );
  const resolving = initialRoute && Boolean(entryTarget?.sessionId);
  const openingSession =
    sessionId ?? (resolving ? (entryTarget?.sessionId ?? null) : null);
  // A conversation a route entry opened in another project. It may be archived
  // or on a later page, so that project's list must not choose a different one.
  const routedSession = useRef<string | null>(null);
  const persistence = useWorkspaceSessionPersistence(conversation);
  const { editDraft, saveCurrentDraft, saveSelection, saveSecondModel } =
    persistence;
  const [archivedScope, setArchivedScope] = useState<string | null | undefined>(
    undefined,
  );
  const showArchived = archivedScope === workspaceId;
  const setShowArchived = (enabled: boolean) =>
    setArchivedScope(enabled ? workspaceId : undefined);
  const olderSessions = useOlderSessions(
    workspaceRef,
    sessionListSequence,
    setSessions,
    showArchived,
    setError,
  );
  const { position: sessionPosition, setHasOlder } = olderSessions;
  const sessionPaging = useMemo(
    () => ({ position: sessionPosition, setHasOlder }),
    [sessionPosition, setHasOlder],
  );
  const loadSessions = useWorkspaceSessionList(
    workspaceRef,
    sessionListSequence,
    setSessions,
    setSessionId,
    showArchived,
    setError,
    sessionPaging,
  );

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
    runtime,
    setModels,
    setError,
  );

  const lastListScope = useRef<string | null | undefined>(undefined);
  useEffect(() => {
    if (resolving) return;
    const keepSelection = lastListScope.current === workspaceId;
    lastListScope.current = workspaceId;
    const routed = routedSession.current;
    routedSession.current = null;
    void loadSessions(
      workspaceId,
      showArchived,
      keepSelection || (routed !== null && routed === sessionRef.current),
    );
  }, [loadSessions, workspaceId, resolving]);

  // The sidebar switches projects in place. Reveal the new desk only after
  // it mounts, so an assistant-only layout cannot hide the requested Overview.
  const selectedProject = useRef<string | null>(null);
  useEffect(() => {
    writeOptionalPreference("pipeline.workspace.workspaceId", workspaceId);
    if (workspaceId && selectedProject.current === workspaceId) {
      selectedProject.current = null;
      setProjectRequest((request) => request + 1);
    }
  }, [workspaceId, setProjectRequest]);

  useEffect(() => {
    writeOptionalPreference("pipeline.workspace.sessionId", sessionId);
  }, [sessionId]);

  useEffect(() => {
    if (
      sessionId &&
      snapshot?.session.id === sessionId &&
      snapshot.session.workspaceId === workspaceId
    ) {
      try {
        localStorage.setItem(
          `pipeline.workspace.lastSession.${workspaceId ?? "unfiled"}`,
          sessionId,
        );
      } catch {
        /* Optional preference. */
      }
    }
  }, [sessionId, workspaceId, snapshot?.session.id]);

  useEffect(() => {
    if (enteringRoute.current) return;
    router.remember({
      page: "workspace",
      surface,
      ...(workspaceId ? { projectId: workspaceId, destination } : {}),
      ...(sessionId ? { sessionId } : {}),
    });
  }, [workspaceId, sessionId, surface, destination]);

  useWorkspaceChromeSession(chrome, sessionId);

  useEffect(
    () =>
      conversation.reconcileSelection(() => {
        showLatestWindow();
        setSelectedMessage(null);
        setJumpTarget(null);
        followLatestRef.current = true;
      }),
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

  const selectProject = useCallback(
    async (id: string | null) => {
      if (contextBusyRef.current || harnessEditor) return;
      const generation = ++navigationGeneration.current;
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
        setDraft("");
        setSessions([]);
        setWorkspaceId(id);
      }
      setSurface(id ? "project" : "chat");
      setInspector(null);
    },
    [harnessEditor, saveCurrentDraft, workspaceId, setDestinationState],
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
        setDraft("");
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
    ],
  );

  /** Leaves no conversation selected, as when its last tab closes. */
  const closeSession = async () => {
    if (contextBusyRef.current || harnessEditor) return false;
    const generation = ++navigationGeneration.current;
    await saveCurrentDraft();
    if (generation !== navigationGeneration.current) return false;
    setSnapshot(null);
    setDraft("");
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
    setDraft("");
    setSessionId(created.record.id);
    if (!workspaceId) setSurface("chat");
    setAssistantRequest((value) => value + 1);
  };

  useWorkspaceSurfacePreference(surface);
  const openProject = () => {
    void saveCurrentDraft()
      .then(() => setSurface("project"))
      .catch((cause) => setError(workbenchErrorMessage(cause)));
  };

  const projectCreated = async (created: Workspace) => {
    ++navigationGeneration.current;
    await saveCurrentDraft();
    setWorkspaces((old) => [
      created,
      ...old.filter((item) => item.id !== created.id),
    ]);
    setWorkspaceId(created.id);
    setSessionId(null);
    setSnapshot(null);
    setDraft("");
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
        const { projectClient } = await import("../lib/projectClient");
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
    [loadSessions, saveCurrentDraft, workspaceId],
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
  }, [sessionId, workspaceId, openResearchConversation]);
  const updateProjectWorkspace = useCallback(
    (next: Workspace) =>
      setWorkspaces((old) => [next, ...old.filter((w) => w.id !== next.id)]),
    [],
  );
  useEffect(
    () =>
      appEvents.on("projects-changed", ({ updated }) => {
        if (updated) updateProjectWorkspace(updated);
      }),
    [updateProjectWorkspace],
  );

  const sessionMutations = useWorkspaceSessionMutations({
    workspaceId,
    showArchived,
    sessionRef,
    saveCurrentDraft,
    loadSessions,
    refreshSessionRecord,
    hydrate,
    setSnapshot,
    setSessionId,
    setDraft,
    setSessions,
    setWorkspaceId,
    setError,
  });
  const {
    moveTarget,
    setMoveTarget,
    moving,
    moveError,
    setMoveError,
    archiveSession,
    renameSession,
    generateTitle,
    deleteSession,
    moveSession,
  } = sessionMutations;

  const conversationActions = useConversationActions({
    sessionId,
    sessionRef,
    snapshotRef,
    activeRef,
    hydrate,
  });

  const resolve = useWorkspaceRequestResolution(
    setRequests,
    refreshRequests,
    conversation,
  );

  const {
    allRenderedItems,
    renderedItems,
    transcriptStart,
    transcriptEnd,
    showLatest: showLatestWindow,
    showNewer,
    showAround,
    loadEarlier,
    loadingEarlier,
  } = useWorkspaceTranscript(snapshot, setSnapshot, setError);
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
    {
      contextBusyRef,
      followLatestRef,
      setSelectedMessage,
      setJumpTarget,
      showLatest: showLatestWindow,
    },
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
    const text = draft.trim();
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
  const outlineEntries = useMemo(
    () =>
      allRenderedItems
        .map((item) => ({
          id: item.id,
          text: payloadText(item),
          role: roleFor(item),
        }))
        .filter((item) => item.text),
    [allRenderedItems],
  );
  const jumpToMessage = (id: string) => {
    const index = allRenderedItems.findIndex((item) => item.id === id);
    if (index < 0) return;
    followLatestRef.current = false;
    showAround(index);
    setSelectedMessage(id);
    setJumpTarget(id);
  };
  useMessageEntry({
    target: entryTarget,
    sessionId:
      sessionId && snapshot?.session.id === sessionId ? sessionId : undefined,
    items: allRenderedItems,
    olderCursor: snapshot?.olderCursor,
    loadingEarlier,
    loadEarlier,
    jumpToMessage,
    unmark: (id) =>
      setSelectedMessage((selected) => (selected === id ? null : selected)),
    onMissing: () =>
      conversation.setNotice("That message is no longer in this conversation."),
  });
  useEffect(() => {
    if (!jumpTarget) return;
    const reveal = () => {
      const target = document.getElementById(`workspace-message-${jumpTarget}`);
      if (!target) return false;
      target.scrollIntoView({ block: "start" });
      target.focus({ preventScroll: true });
      setJumpTarget(null);
      return true;
    };
    if (reveal() || !transcriptRef.current) return;
    // The first message can mount after the transcript chunk arrives,
    // without a change to the page or its items.
    const observer = new MutationObserver(() => {
      if (reveal()) observer.disconnect();
    });
    observer.observe(transcriptRef.current, { childList: true, subtree: true });
    return () => observer.disconnect();
  }, [jumpTarget, renderedItems]);
  // WorkspaceConversationView keeps the latest message pinned while following.
  const latest = () => {
    showLatestWindow();
    setSelectedMessage(null);
    setJumpTarget(null);
    followLatestRef.current = true;
    const container = transcriptRef.current;
    if (container) container.scrollTop = container.scrollHeight;
  };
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
  const activity = useMemo(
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
    // eslint-disable-next-line react-hooks/exhaustive-deps -- earlierSends stands for the ref
    [activeTurns, submissionOwner, earlierSends, requests, sessions, sessionId],
  );
  const backgroundNotices = useMemo(
    () => activityNotices(activity, sessionId),
    [activity, sessionId],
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
  useWorkspaceRouteEntry(
    entryRequest,
    entryTarget,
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
          if (entered && entryRequest > 0 && landing === "project") {
            clearDeskObjects(entered);
            appEvents.emit("workspace-destination", {
              workspaceId: entered,
              tab: target.destination,
            });
          }
        }
        setSurface(landing);
        setInspector(null);
        setEntryApplied(entryRequest);
      } finally {
        if (current()) {
          enteringRoute.current = false;
          setInitialRoute(false);
        }
      }
    },
    (cause) => setError(workbenchErrorMessage(cause)),
  );

  const currentWorkspace =
    workspaces.find((item) => item.id === workspaceId) ?? null;

  return {
    layout: {
      navigationError: chrome.navigationError,
      clearNavigationError: () => chrome.setNavigationError(null),
      conversationMenuRef,
    },
    inspector: {
      inspector,
      openInspector,
      closeInspector,
      setInspector,
      inspectorTriggerRef,
      harnessEditor,
      setHarnessEditor,
    },
    navigation: {
      workspaces,
      workspaceId,
      sessions,
      showArchived,
      setShowArchived,
      hasOlderSessions: olderSessions.hasOlder,
      loadOlderSessions: olderSessions.loadOlder,
      sessionId,
      projectRequest,
      resetRequest,
      destination,
      assistantRequest,
      surface,
      projectDialog,
      setProjectDialog,
      loadSessions,
      selectProject,
      selectSession,
      createSession,
      closeSession,
      openProject,
      projectCreated,
      openResearchConversation,
      updateProjectWorkspace,
      recordDestination,
      navigateProject,
      currentWorkspace,
      setProjectRequest,
    },
    conversation: {
      snapshot,
      models,
      model,
      setModel,
      runtime,
      setRuntime,
      effort,
      setEffort,
      streamStore,
      pendingUser,
      active,
      submitting,
      requests,
      startingQueued,
      queueRevision,
      hydrate,
      send,
      sendBoth,
      liveSecond,
      resolve,
      visibleRequests,
      requestItem,
      activity,
      backgroundNotices,
      runningSessions,
      notice,
      warnings,
      acceptSnapshot,
      sessionRef,
      setSnapshot,
      ...conversationActions,
    },
    persistence: {
      destination: persistence.destination,
      draft,
      editDraft,
      saveCurrentDraft,
      saveSelection,
      saveSecondModel,
    },
    context: { contextBusy, setContextBusy, contextBusyRef },
    mutations: {
      moveTarget,
      setMoveTarget,
      moving,
      moveError,
      setMoveError,
      archiveSession,
      renameSession,
      generateTitle,
      deleteSession,
      moveSession,
    },
    feedback: { error, setError },
    transcript: {
      selectedMessage,
      jumpTarget,
      messageRef,
      transcriptRef,
      renderedItems,
      outlineEntries,
      jumpToMessage,
      latest,
      allRenderedItems,
      transcriptStart,
      transcriptEnd,
      showNewer,
      loadEarlier,
      loadingEarlier,
      followLatestRef,
    },
  };
}
