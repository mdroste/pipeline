import { startTiming } from "../lib/performanceTrace";
import { appEvents } from "../lib/appEvents";
import { providerName } from "../lib/workspaceProviders";
import useSecondModel from "../hooks/workspace/useSecondModel";
import type { AppRoute } from "../lib/router";
import { useWorkspacePageController } from "../hooks/useWorkspacePageController";
import WorkspaceMenu from "./WorkspaceMenu";
import WorkspaceComposerToolbar from "./workspace/WorkspaceComposerToolbar";
import VoiceChat from "./workspace/VoiceChat";
import { isMac } from "../lib/platform";
import WorkspaceRailNavigation from "./WorkspaceRailNavigation";
import WorkspaceChatList, { ProjectChatsContext } from "./WorkspaceChatList";
import { useWorkspaceRail } from "./workspace/useWorkspaceRail";
import { workspaceDestinations } from "../lib/workspaceNavigation";
import WorkspaceDesk from "./WorkspaceDesk";
import WorkspaceConversationView from "./WorkspaceConversationView";
import WorkspaceContextTray from "./WorkspaceContextTray";
import {
  lazy,
  memo,
  Suspense,
  useCallback,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
} from "react";
import { createPortal } from "react-dom";
import { conversationClient } from "../lib/workbench/conversationClient";
import { workbenchErrorMessage } from "../lib/workbenchError";
import "./WorkspaceNavigation.css";
import "./WorkspaceInspector.css";
import RequestCard from "./WorkspaceRequestCard";
import WorkspaceBackgroundTurnNotice from "./WorkspaceBackgroundTurnNotice";
import useComposerFileDrop from "../hooks/useComposerFileDrop";
import IconButton from "../ui/IconButton";
import { MenuItem, MenuSeparator } from "../ui/Menu";
import { Icon } from "../ui/icons";
import WorkspaceIcon from "./WorkspaceIcon";
import WorkspaceComposerMenu from "./WorkspaceComposerMenu";
import WorkspaceInspectors from "./workspace/WorkspaceInspectors";
import WorkspaceDialogs from "./workspace/WorkspaceDialogs";
import type { ReviewHandoff } from "../lib/workbench/releaseTypes";
import ReportIssueLink from "./ReportIssueLink";
import type { FileLocation } from "../lib/fileLinks";
import type { WorkbenchSession } from "../lib/workbench/sessionTypes";
import { listedSessions } from "../lib/workspaceSessionState";
import useConversationTabs, {
  neighbourTab,
} from "../hooks/workspace/useConversationTabs";
import ConversationTabs from "./workspace/ConversationTabs";
import {
  AutomationFilesDialog,
  ConversationMenuItems,
} from "./WorkspaceConversationActions";

const WorkspaceProjectSurface = lazy(() => import("./WorkspaceProjectSurface"));
const ConversationArtifacts = lazy(() => import("./ConversationArtifacts"));
const WorkspaceTaskCards = lazy(() => import("./WorkspaceTaskCards"));
const WorkspaceHarnessEditor = lazy(() => import("./WorkspaceHarnessEditor"));
/** Placeholder title until the first exchange is auto-titled or the user renames. */
const DEFAULT_TITLE = "New conversation";

function WorkspacePage({
  onAllProjects,
  onOpenConversation,
  onSaveHandlerChange,
  entryTarget,
  entryRequest = 0,
  entrySurface,
  newProjectRequest = 0,
  onNewProjectRequestHandled,
  onReviewHandoff,
  onTasks,
}: {
  onAllProjects?: () => void;
  /** Opens any conversation, including one in another project. */
  onOpenConversation?: (sessionId: string) => void;
  onSaveHandlerChange?: (save: (() => Promise<boolean>) | null) => void;
  entryTarget?: Extract<AppRoute, { page: "workspace" }>;
  entryRequest?: number;
  entrySurface?: "chat" | "project";
  newProjectRequest?: number;
  onNewProjectRequestHandled?: () => void;
  onTasks?: (sessionId: string, taskId?: string) => void;
  onReviewHandoff?: (handoff: ReviewHandoff) => void;
}) {
  const {
    layout: {
      toolPickerOpen,
      setToolPickerOpen,
      conversationMenuRef,
      navigationError,
      clearNavigationError,
    },
    inspector: {
      inspector,
      harnessEditor,
      setHarnessEditor,
      openInspector,
      closeInspector,
      setInspector,
    },
    navigation: {
      workspaces,
      workspaceId,
      sessions,
      showArchived,
      setShowArchived,
      hasOlderSessions,
      loadOlderSessions,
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
      submittingRef,
      hydrate,
      exportCurrent,
      stopCurrent,
      stopping,
      exporting,
      actionError,
      actionNotice,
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
      setSubmitting,
    },
    persistence: {
      destination: draftDestination,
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
      deleteSession: deleteSessionRecord,
      moveSession: moveSessionRecord,
    },
    feedback: { error, setError },
    transcript: {
      selectedMessage,
      messageRef,
      transcriptRef,
      renderedItems,
      outlineEntries,
      jumpToMessage,
      latest,
      allRenderedItems,
      transcriptStart,
      transcriptEnd,
      setTranscriptPage,
      loadEarlier,
      loadingEarlier,
      followLatestRef,
    },
  } = useWorkspacePageController({
    entryTarget,
    entryRequest,
    entrySurface,
    newProjectRequest,
    onNewProjectRequestHandled,
  });
  const secondModel = useSecondModel({
    destination: draftDestination,
    sessionId,
    snapshot,
    runtime,
    live: liveSecond,
    send,
    sendBoth,
    saveSecondModel,
  });
  const [conversationFirst, setConversationFirst] = useState(0);
  const [automationFilesFor, setAutomationFilesFor] = useState<string | null>(
    null,
  );
  const artifactsId = useId();
  const artifactScope =
    snapshot && snapshot.session.id === sessionId
      ? JSON.stringify([
          sessionId,
          snapshot.workspace?.id,
          snapshot.workspace?.root,
          snapshot.session.overrides?.projectCheckpointId,
        ])
      : null;
  const [artifactSelection, setArtifactSelection] = useState<{
    scope: string;
    location: FileLocation | null;
  } | null>(null);
  const artifactsOpen = artifactSelection?.scope === artifactScope;
  if (artifactSelection && !artifactsOpen) setArtifactSelection(null);
  const collapseArtifacts = useCallback(() => setArtifactSelection(null), []);
  const openArtifacts = useCallback(
    (location: FileLocation | null) => {
      if (artifactScope)
        setArtifactSelection({ scope: artifactScope, location });
    },
    [artifactScope],
  );
  const assistantPane = useRef<HTMLElement>(null);
  const setComposerBusy = (value: boolean) => {
    contextBusyRef.current = value;
    setContextBusy(value);
    if (value) setInspector(null);
  };
  const [pendingAttachment, setPendingAttachment] = useState<{
    sessionId: string;
    paths: string[];
    view: "import" | "documents";
  } | null>(null);
  const dropState = useComposerFileDrop({
    targetRef: assistantPane,
    workspaceId:
      snapshot?.session.id === sessionId ? snapshot?.session.workspaceId : null,
    projectId: workspaceId,
    sessionId,
    blocked: submitting || Boolean(active) || contextBusy || harnessEditor,
    onBusy: setComposerBusy,
    onError: setError,
    onNeedsProject: (paths) => {
      if (sessionId) setPendingAttachment({ sessionId, paths, view: "import" });
    },
  });
  const [projectBrief, setProjectBrief] = useState<string | null>(null);

  const [entryTiming] = useState(() => startTiming("workspace-entry"));
  useEffect(() => {
    if (!entryTiming) return;
    const frame = requestAnimationFrame(entryTiming);
    return () => cancelAnimationFrame(frame);
  }, [entryTiming]);
  useEffect(() => {
    onSaveHandlerChange?.(async () => {
      if (contextBusy || harnessEditor) {
        setError("Finish the open editor before leaving this project.");
        return false;
      }
      try {
        await saveCurrentDraft();
        return true;
      } catch (cause) {
        setError(workbenchErrorMessage(cause));
        return false;
      }
    });
    return () => onSaveHandlerChange?.(null);
  }, [
    onSaveHandlerChange,
    saveCurrentDraft,
    contextBusy,
    harnessEditor,
    setError,
  ]);

  const { rail, dismissRail } = useWorkspaceRail(
    workspaceId,
    currentWorkspace?.name ?? null,
    createSession,
    navigateProject,
    setError,
    destination,
    contextBusy || harnessEditor,
  );
  // The project pane is memoized, so typing here leaves it alone. Its callbacks
  // stay stable and run the latest closures.
  const paneActions = useRef({
    createSession,
    onAllProjects,
    onReviewHandoff,
    selectSession,
  });
  paneActions.current = {
    createSession,
    onAllProjects,
    onReviewHandoff,
    selectSession,
  };
  const resumeSession = useCallback(async (id: string) => {
    await paneActions.current.selectSession(id);
  }, []);
  const startConversation = useCallback(
    () => paneActions.current.createSession(),
    [],
  );
  const showAllProjects = useCallback(
    () => paneActions.current.onAllProjects?.(),
    [],
  );
  const handOffReview = useCallback(
    (handoff: ReviewHandoff) => paneActions.current.onReviewHandoff?.(handoff),
    [],
  );
  const openConversationFirst = useCallback(
    () => setConversationFirst((request) => request + 1),
    [],
  );
  const currentSession = snapshot?.session;
  const paneSessions = useMemo(
    () =>
      sessions.map((session) =>
        currentSession?.id === session.id ? currentSession : session,
      ),
    [sessions, currentSession],
  );
  // Conversation lists leave out conversations that were opened and never
  // used. The open one joins them with its first message, and one replying
  // elsewhere stays.
  const openStarted =
    Boolean(active) ||
    submitting ||
    Boolean(
      currentSession?.id === sessionId &&
      (snapshot?.turns.length || snapshot?.items.length),
    );
  const shownSessions = useMemo(
    () =>
      listedSessions(sessions, [
        openStarted ? sessionId : null,
        ...activity.map((item) => item.sessionId),
      ]),
    [sessions, openStarted, sessionId, activity],
  );
  const projectSessions = useMemo(
    () =>
      shownSessions.map((session) =>
        currentSession?.id === session.id ? currentSession : session,
      ),
    [shownSessions, currentSession],
  );
  const reportError = (cause: unknown) =>
    setError(workbenchErrorMessage(cause));
  const conversationTabs = useConversationTabs(
    workspaceId,
    sessionId,
    paneSessions,
  );
  // A conversation deleted or moved to another project leaves this project's
  // tabs; one moved here from elsewhere gets its tab when it is selected.
  const deleteSession = async (session: WorkbenchSession) => {
    const deleted = await deleteSessionRecord(session);
    if (deleted) conversationTabs.forget(session.id, session.workspaceId);
  };
  const moveSession = async (
    session: WorkbenchSession,
    target: string | null,
  ) => {
    const moved = await moveSessionRecord(session, target);
    if (moved && target !== session.workspaceId)
      conversationTabs.forget(session.id, session.workspaceId);
    return moved;
  };
  const closeTab = (id: string) => {
    if (contextBusy || harnessEditor) return;
    const next =
      id === sessionId ? neighbourTab(conversationTabs.tabs, id) : undefined;
    if (next === undefined) {
      conversationTabs.close(id);
      return;
    }
    void (next ? selectSession(next) : closeSession())
      .then((changed) => {
        if (changed) conversationTabs.close(id);
      })
      .catch(reportError);
  };
  const conversationActions = (session: WorkbenchSession) => ({
    onRename: () => void renameSession(session).catch(reportError),
    onGenerateTitle: () =>
      void generateTitle(session).catch((cause) =>
        setError(
          `Title could not be generated: ${workbenchErrorMessage(cause)}`,
        ),
      ),
    onMove: () => {
      setMoveError(null);
      setMoveTarget(session);
    },
    onRevealFiles: session.workspaceId
      ? undefined
      : () =>
          void conversationClient
            .revealConversationFolder(session.id)
            .catch(reportError),
    onArchive: () => void archiveSession(session).catch(reportError),
    onDelete: () => void deleteSession(session).catch(reportError),
  });
  // The project's Conversations section. The project pane is memoized, so the
  // list reaches it through context and keeps the page's current actions. It
  // is built only while the section is open, so a streaming reply elsewhere
  // does not redraw it.
  const conversationList =
    workspaceId && destination === "conversations" ? (
      <WorkspaceChatList
        sessions={shownSessions}
        workspaceId={workspaceId}
        sessionId={sessionId}
        hasOlderSessions={hasOlderSessions}
        onLoadOlderSessions={() => void loadOlderSessions()}
        disabled={contextBusy || harnessEditor}
        showArchived={showArchived}
        onArchived={setShowArchived}
        onSelectSession={(id) => void selectSession(id).catch(reportError)}
        onCreateSession={() => void createSession().catch(reportError)}
        conversationActions={conversationActions}
        background={activity}
      />
    ) : null;
  return (
    <div className="workspace-chat-shell flex h-full min-h-0 min-w-0 bg-surface">
      {rail?.slot &&
        createPortal(
          <WorkspaceRailNavigation
            key={workspaceId ?? "unfiled"}
            project={currentWorkspace}
            projects={workspaces}
            destination={destination}
            sessions={shownSessions}
            hasOlderSessions={hasOlderSessions}
            onLoadOlderSessions={() => void loadOlderSessions()}
            sessionId={sessionId}
            chatOpen={surface === "chat"}
            background={activity}
            disabled={contextBusy || harnessEditor}
            onNavigate={(view) => {
              dismissRail();
              navigateProject(view);
            }}
            onSelectSession={(id) => {
              dismissRail();
              void selectSession(id).catch(reportError);
            }}
            onCreateSession={() => {
              dismissRail();
              void createSession().catch(reportError);
            }}
            onSelectProject={(id) => {
              dismissRail();
              void selectProject(id).catch(reportError);
            }}
            onNewProject={() => {
              dismissRail();
              setProjectDialog(true);
            }}
            onAllProjects={() => {
              dismissRail();
              onAllProjects?.();
            }}
            conversationActions={conversationActions}
          />,
          rail.slot,
        )}
      <WorkspaceDialogs
        workspaceId={workspaceId}
        destination={destination}
        toolPickerOpen={toolPickerOpen}
        navigateProject={navigateProject}
        setToolPickerOpen={setToolPickerOpen}
        projectDialog={projectDialog}
        setProjectDialog={setProjectDialog}
        projectCreated={projectCreated}
        moveTarget={moveTarget}
        workspaces={workspaces}
        moving={moving}
        moveError={moveError}
        moveSession={moveSession}
        setMoveTarget={setMoveTarget}
      />
      {automationFilesFor && (
        <AutomationFilesDialog
          sessionId={automationFilesFor}
          onClose={() => setAutomationFilesFor(null)}
        />
      )}
      <ProjectChatsContext.Provider value={conversationList}>
        <WorkspaceDesk
          key={workspaceId ?? "unfiled"}
          workspaceId={workspaceId}
          projectName={currentWorkspace?.name}
          toolLabel={
            destination === "edits" || destination === "version-control"
              ? "Changes"
              : workspaceDestinations[destination].label
          }
          onTools={workspaceId ? () => setToolPickerOpen(true) : undefined}
          toolsDisabled={contextBusy || harnessEditor}
          attentionCount={
            visibleRequests.length +
            backgroundNotices.reduce((count, item) => count + item.waiting, 0)
          }
          active={Boolean(active) || submitting}
          onStop={active ? () => void stopCurrent() : undefined}
          stopping={stopping}
          feedback={
            navigationError ? (
              <p role="alert" className="ui-notice ui-notice--error">
                {navigationError}{" "}
                <span>
                  Save the current draft, then choose the destination again.
                </span>{" "}
                <button
                  className="ui-button ui-button--quiet ui-button--sm"
                  onClick={clearNavigationError}
                >
                  Dismiss
                </button>
              </p>
            ) : actionError ? (
              <p role="alert" className="p-3 text-sm text-danger">
                {actionError}
                <ReportIssueLink />
              </p>
            ) : actionNotice ? (
              <p role="status" className="p-3 text-sm">
                {actionNotice}
              </p>
            ) : null
          }
          assistantFeedback={
            <>
              {warnings.map((warning) => (
                <p key={warning} role="status" className="p-3 text-sm">
                  {warning}
                </p>
              ))}
              {error && (
                <p role="alert" className="p-3 text-sm text-danger">
                  {error}{" "}
                  <button
                    type="button"
                    className="underline"
                    onClick={() => setError(null)}
                  >
                    Dismiss
                  </button>
                  <ReportIssueLink />
                </p>
              )}
            </>
          }
          assistantRequest={assistantRequest}
          projectRequest={projectRequest}
          resetRequest={resetRequest}
          conversationFirstRequest={conversationFirst}
          artifacts={
            artifactsOpen && snapshot
              ? {
                  id: artifactsId,
                  onCollapse: collapseArtifacts,
                  content: (
                    <Suspense
                      fallback={
                        <p
                          className="px-4 py-2 text-ui-meta text-ink-muted"
                          role="status"
                        >
                          Loading conversation files…
                        </p>
                      }
                    >
                      <ConversationArtifacts
                        key={snapshot.session.id}
                        snapshot={snapshot}
                        active={Boolean(active)}
                        initial={artifactSelection.location}
                        onClose={collapseArtifacts}
                      />
                    </Suspense>
                  ),
                }
              : undefined
          }
          project={
            workspaceId || (harnessEditor && snapshot) ? (
              <>
                {workspaceId && (
                  <div
                    hidden={harnessEditor}
                    className="workspace-retained-view"
                  >
                    <Suspense
                      fallback={
                        <section className="workspace-panel-loading">
                          Opening project…
                        </section>
                      }
                    >
                      <WorkspaceProjectSurface
                        key={workspaceId}
                        workspaceId={workspaceId}
                        sessionId={sessionId}
                        sessions={projectSessions}
                        onResumeSession={resumeSession}
                        onStartConversation={startConversation}
                        onAllProjects={
                          onAllProjects ? showAllProjects : undefined
                        }
                        destination={destination}
                        onDestination={recordDestination}
                        navigationInSidebar
                        snapshot={snapshot}
                        onSnapshot={acceptSnapshot}
                        onConversation={openResearchConversation}
                        onConversationFirst={openConversationFirst}
                        onProjectBrief={setProjectBrief}
                        onWorkspaceChanged={updateProjectWorkspace}
                        onReviewHandoff={
                          onReviewHandoff ? handOffReview : undefined
                        }
                      />
                    </Suspense>
                  </div>
                )}
                {snapshot && harnessEditor && (
                  <Suspense
                    fallback={
                      <section className="workspace-panel-loading">
                        Opening agent profiles…
                      </section>
                    }
                  >
                    <WorkspaceHarnessEditor
                      key={snapshot.session.id}
                      snapshot={snapshot}
                      onSnapshot={acceptSnapshot}
                      beforeChange={saveCurrentDraft}
                      disabled={Boolean(active) || submitting}
                      onBusy={(value) => {
                        contextBusyRef.current = value;
                        setContextBusy(value);
                      }}
                      onClose={() => {
                        setHarnessEditor(false);
                        setInspector("settings");
                      }}
                    />
                  </Suspense>
                )}
              </>
            ) : null
          }
        >
          <section
            ref={assistantPane}
            className="workspace-assistant relative flex min-h-0 min-w-0 flex-1 flex-col"
            onKeyDown={(event) => {
              if (
                event.key === "Escape" &&
                inspector &&
                !contextBusyRef.current
              ) {
                event.stopPropagation();
                closeInspector();
              }
            }}
          >
            <header className="workspace-chat-header workspace-chat-header-tabs">
              <button
                type="button"
                className="workspace-conversation-browser"
                aria-label="Browse conversations"
                title="Browse and search conversations"
                disabled={contextBusy || harnessEditor}
                onClick={() =>
                  appEvents.emit("open-search", { kind: "Conversations" })
                }
              >
                <Icon name="assistant" className="h-4 w-4" />
                <span>Conversations</span>
                <Icon name="chevron-down" className="h-3 w-3" />
              </button>
              <span className="workspace-conversation-header-space" />
              {/* The tabs name the conversation on screen. */}
              <div className="sr-only">
                {workspaceId ? (
                  <h2>{snapshot?.session.title ?? DEFAULT_TITLE}</h2>
                ) : (
                  <h1>{snapshot?.session.title ?? DEFAULT_TITLE}</h1>
                )}
                {(active || submitting) && (
                  <p role="status">
                    {(liveSecond && secondModel.view?.name) ||
                      providerName(runtime)}{" "}
                    is working…
                  </p>
                )}
              </div>
              {workspaceId && (
                <button
                  type="button"
                  className="workspace-conversation-new"
                  aria-label="New conversation"
                  disabled={contextBusy || harnessEditor}
                  onClick={() =>
                    void createSession().catch((cause) =>
                      setError(workbenchErrorMessage(cause)),
                    )
                  }
                >
                  <Icon name="plus" className="h-3.5 w-3.5" />
                  <span>New</span>
                </button>
              )}
              <IconButton
                label="Conversation files"
                size="sm"
                tooltipSide="bottom"
                aria-controls={artifactsOpen ? artifactsId : undefined}
                aria-expanded={artifactsOpen}
                disabled={!artifactScope}
                onClick={() =>
                  artifactsOpen ? collapseArtifacts() : openArtifacts(null)
                }
              >
                <Icon name="folder" />
              </IconButton>
              <WorkspaceMenu
                label="Conversation menu"
                triggerRef={conversationMenuRef}
                disabled={!snapshot || contextBusy || harnessEditor}
              >
                <MenuItem
                  onSelect={() =>
                    appEvents.emit("open-search", { kind: "Conversations" })
                  }
                >
                  Switch conversation…
                </MenuItem>
                <MenuSeparator />
                <MenuItem
                  onSelect={() =>
                    openInspector(
                      "outline",
                      conversationMenuRef.current ?? undefined,
                    )
                  }
                >
                  Outline
                </MenuItem>
                <MenuItem
                  onSelect={() =>
                    openInspector(
                      "context",
                      conversationMenuRef.current ?? undefined,
                    )
                  }
                >
                  Context
                </MenuItem>
                <MenuItem
                  onSelect={() =>
                    openInspector(
                      "activity",
                      conversationMenuRef.current ?? undefined,
                    )
                  }
                >
                  Activity & follow-ups
                </MenuItem>
                <MenuSeparator />
                <MenuItem
                  disabled={exporting}
                  onSelect={() => void exportCurrent()}
                >
                  {exporting ? "Exporting…" : "Export conversation"}
                </MenuItem>
                {snapshot && (
                  <MenuItem
                    onSelect={() =>
                      void archiveSession(snapshot.session).catch((cause) =>
                        setError(workbenchErrorMessage(cause)),
                      )
                    }
                  >
                    {snapshot.session.archivedAt
                      ? "Restore conversation"
                      : "Archive conversation"}
                  </MenuItem>
                )}
              </WorkspaceMenu>
              {conversationTabs.tabs.length > 0 ? (
                <ConversationTabs
                  tabs={conversationTabs.tabs}
                  active={sessionId}
                  working={Boolean(active) || submitting}
                  running={runningSessions}
                  disabled={contextBusy || harnessEditor}
                  onSelect={(id) => {
                    if (id !== sessionId)
                      void selectSession(id).catch(reportError);
                  }}
                  onClose={closeTab}
                  onMove={conversationTabs.move}
                  conversationItems={(id) => {
                    const session = paneSessions.find(
                      (candidate) => candidate.id === id,
                    );
                    return (
                      session && (
                        <ConversationMenuItems
                          session={session}
                          onShowAutomationFiles={() =>
                            setAutomationFilesFor(id)
                          }
                          {...conversationActions(session)}
                        />
                      )
                    );
                  }}
                />
              ) : (
                <span className="workspace-conversation-tabs-empty">
                  {snapshot?.session.title ?? DEFAULT_TITLE}
                </span>
              )}
            </header>
            {/* The brief heads the conversation only when the chat stands
              alone; beside the overview it would repeat what is on screen. */}
            {workspaceId && projectBrief && (
              <p
                className="workspace-chat-brief hidden [[data-layout=assistant]_&]:block"
                title={projectBrief}
              >
                {projectBrief}
              </p>
            )}
            <WorkspaceConversationView
              assistantName={providerName(runtime)}
              voiceChat={
                isMac &&
                snapshot &&
                snapshot.session.id === sessionId &&
                !harnessEditor &&
                !inspector &&
                !stopping && (
                  <VoiceChat
                    key={JSON.stringify([sessionId, runtime, model, effort])}
                    snapshot={snapshot}
                    assistant={providerName(runtime)}
                    busy={Boolean(active || submitting || pendingUser)}
                    onSend={(spokenText, clientSubmissionId) =>
                      send({ spokenText, clientSubmissionId })
                    }
                  />
                )
              }
              second={secondModel.view}
              header={null}
              onOpenFile={openArtifacts}
              dropState={dropState}
              inspectorOpen={Boolean(inspector)}
              inspectorTitle={
                inspector === "settings"
                  ? "Assistant settings"
                  : inspector === "context"
                    ? "Conversation context"
                    : inspector === "outline"
                      ? "Outline"
                      : "Activity"
              }
              onCloseInspector={closeInspector}
              inspector={
                <WorkspaceInspectors
                  inspector={inspector}
                  sessionId={sessionId}
                  snapshot={snapshot}
                  running={Boolean(active) || submitting}
                  contextBusy={contextBusy}
                  runtime={runtime}
                  model={model}
                  effort={effort}
                  outlineEntries={outlineEntries}
                  selectedMessage={selectedMessage}
                  onJump={jumpToMessage}
                  closeInspector={closeInspector}
                  acceptSnapshot={acceptSnapshot}
                  saveCurrentDraft={saveCurrentDraft}
                  setError={setError}
                  onOpenSettings={() => setInspector("settings")}
                  onContextBusy={(value) => {
                    contextBusyRef.current = value;
                    setContextBusy(value);
                  }}
                  onEditHarness={() => {
                    setInspector(null);
                    setHarnessEditor(true);
                    setProjectRequest((value) => value + 1);
                  }}
                  onMove={
                    snapshot
                      ? () => {
                          setMoveError(null);
                          setMoveTarget(snapshot.session);
                        }
                      : undefined
                  }
                  onDispatch={(value) => {
                    submittingRef.current = value;
                    setSubmitting(value);
                  }}
                  onRefresh={() => hydrate()}
                  onBranch={async (id) => {
                    await loadSessions(workspaceId, undefined, true);
                    await selectSession(id);
                  }}
                />
              }
              composerControls={
                <WorkspaceComposerToolbar
                  models={models}
                  model={model}
                  effort={effort}
                  snapshot={snapshot}
                  disabled={
                    !snapshot || contextBusy || Boolean(active) || submitting
                  }
                  runtime={runtime}
                  setRuntime={setRuntime}
                  setModel={setModel}
                  setEffort={setEffort}
                  saveSelection={saveSelection}
                  second={secondModel.setting}
                  onSecondChange={secondModel.change}
                />
              }
              composerSetup={
                snapshot && (
                  <IconButton
                    label="Assistant settings"
                    tooltip={
                      typeof snapshot.session.overrides.mode === "string"
                        ? `Assistant settings · ${snapshot.session.overrides.mode === "inspect" ? "Read only" : "Allow edits"}`
                        : "Assistant settings"
                    }
                    disabled={contextBusy || harnessEditor}
                    onClick={(event) =>
                      openInspector("settings", event.currentTarget)
                    }
                  >
                    <WorkspaceIcon name="settings" size={18} />
                  </IconButton>
                )
              }
              snapshot={snapshot}
              renderedItems={renderedItems}
              totalItems={allRenderedItems.length}
              hasEarlier={Boolean(snapshot?.olderCursor)}
              loadingEarlier={loadingEarlier}
              pendingUser={pendingUser}
              streamStore={streamStore}
              selectedMessage={selectedMessage}
              transcriptStart={transcriptStart}
              transcriptEnd={transcriptEnd}
              transcriptRef={transcriptRef}
              messageRef={messageRef}
              error={error}
              notice={notice}
              warnings={warnings}
              draft={draft}
              canEditDraft={
                Boolean(sessionId && snapshot?.session.id === sessionId) &&
                !submitting &&
                !contextBusy
              }
              disabled={
                !sessionId ||
                snapshot?.session.id !== sessionId ||
                submitting ||
                Boolean(active) ||
                contextBusy
              }
              active={Boolean(active)}
              stopping={stopping}
              submitting={submitting}
              contextBusy={contextBusy}
              onDraft={editDraft}
              onSend={secondModel.sendMessage}
              onStop={() => void stopCurrent()}
              onNewConversation={
                sessionId
                  ? undefined
                  : () => void createSession().catch(reportError)
              }
              onLatest={latest}
              onEarlier={() => void loadEarlier()}
              onNewer={() => setTranscriptPage((v) => Math.max(0, v - 1))}
              followLatestRef={followLatestRef}
              requests={
                <>
                  {backgroundNotices.map((item) => (
                    <WorkspaceBackgroundTurnNotice
                      key={item.sessionId}
                      title={item.title}
                      waiting={item.waiting}
                      onOpen={() =>
                        onOpenConversation
                          ? onOpenConversation(item.sessionId)
                          : void selectSession(item.sessionId).catch((cause) =>
                              setError(workbenchErrorMessage(cause)),
                            )
                      }
                      onOpenAutomations={
                        item.automated && onTasks
                          ? () => onTasks(item.sessionId)
                          : undefined
                      }
                    />
                  ))}
                  {visibleRequests.map((request) => (
                    <RequestCard
                      key={`${request.epoch}:${String(request.requestId)}`}
                      event={request}
                      item={requestItem(request)}
                      onResolve={resolve}
                    />
                  ))}
                </>
              }
              contextTray={
                <>
                  {snapshot?.workspace && (
                    <WorkspaceContextTray
                      key={snapshot.session.id}
                      workspaceId={snapshot.workspace.id}
                      sessionId={snapshot.session.id}
                      disabled={contextBusy || Boolean(active) || submitting}
                      onError={setError}
                    />
                  )}{" "}
                </>
              }
              taskCards={
                sessionId && onTasks ? (
                  <Suspense fallback={null}>
                    <WorkspaceTaskCards
                      key={sessionId}
                      sessionId={sessionId}
                      onOpen={(id) => onTasks(sessionId, id)}
                    />
                  </Suspense>
                ) : null
              }
              composerMenu={
                <WorkspaceComposerMenu
                  key={sessionId ?? "empty"}
                  snapshot={snapshot}
                  disabled={submitting || Boolean(active) || contextBusy}
                  onSnapshot={acceptSnapshot}
                  onBusy={setComposerBusy}
                  onMoveToProject={(id, view) => {
                    if (!snapshot) return Promise.resolve(false);
                    setPendingAttachment((current) => ({
                      sessionId: snapshot.session.id,
                      paths:
                        current?.sessionId === snapshot.session.id
                          ? current.paths
                          : [],
                      view,
                    }));
                    return moveSession(snapshot.session, id);
                  }}
                  onProjectCreated={updateProjectWorkspace}
                  moveError={moveError}
                  resumeView={
                    pendingAttachment?.sessionId === sessionId
                      ? pendingAttachment.view
                      : undefined
                  }
                  pendingFiles={
                    pendingAttachment?.sessionId === sessionId
                      ? pendingAttachment.paths
                      : undefined
                  }
                  onPendingFilesConsumed={() => setPendingAttachment(null)}
                  onTasks={
                    sessionId && onTasks ? () => onTasks(sessionId) : undefined
                  }
                />
              }
            />
          </section>
        </WorkspaceDesk>
      </ProjectChatsContext.Provider>
    </div>
  );
}

// Memoized so a background review event that redraws the app shell leaves the
// page alone. The shell passes state values and callbacks that keep their
// identity, so a skipped render never hides a change.
export default memo(WorkspacePage);
