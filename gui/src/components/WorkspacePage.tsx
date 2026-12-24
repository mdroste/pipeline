import { localModelLabel } from "../lib/localModels";
import { connectionDescription } from "../lib/connections";
import { startTiming } from "../lib/performanceTrace";
import { assistantLabel } from "../lib/secondModel";
import useSecondModel from "../hooks/workspace/useSecondModel";
import type { AppRoute } from "../lib/router";
import { useWorkspacePageController } from "../hooks/useWorkspacePageController";
import WorkspaceComposerToolbar from "./workspace/WorkspaceComposerToolbar";
import VoiceChat from "./workspace/VoiceChat";
import { isMac } from "../lib/platform";
import WorkspaceRailNavigation from "./WorkspaceRailNavigation";
import { renameProject } from "./projectActions";
import WorkspaceChatList, { ProjectChatsContext } from "./WorkspaceChatList";
import { useWorkspaceRail } from "./workspace/useWorkspaceRail";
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
import RequestCard, { requestTitle } from "./WorkspaceRequestCard";
import WorkspaceBackgroundTurnNotice from "./WorkspaceBackgroundTurnNotice";
import useComposerFileDrop from "../hooks/useComposerFileDrop";
import Notice from "../ui/Notice";
import Spinner from "../ui/Spinner";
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
import ConversationHeader from "./workspace/ConversationHeader";
import type { SourceSummary } from "./workspace/ConversationEmptyState";
import { accessLabel } from "./workspace/conversationAccess";
import DeletedProjectNotice from "./workspace/DeletedProjectNotice";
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
    layout: { conversationMenuRef, navigationError, clearNavigationError },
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
      showNewer,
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
  // Back, a saved link or a relaunch can still open a deleted project.
  const deletedProject = currentWorkspace?.archivedAt ? currentWorkspace : null;
  const [automationFilesFor, setAutomationFilesFor] = useState<string | null>(
    null,
  );
  const artifactsId = useId();
  const artifactScope =
    snapshot && snapshot.session.id === sessionId
      ? JSON.stringify([
          sessionId,
          snapshot.workspace?.id,
          (snapshot.folder ?? snapshot.workspace)?.root,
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
  // The open conversation's sources, as its tray names them.
  const [sources, setSources] = useState<{
    sessionId: string;
    items: SourceSummary[];
  } | null>(null);
  const modelLabel = (id: string) =>
    models.find((choice) => choice.model === id)?.displayName ??
    localModelLabel(id);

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
        setError(`Couldn't generate a title: ${workbenchErrorMessage(cause)}`),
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
  // does not redraw it, and it keeps its identity while the researcher types.
  const listActions = useRef({
    conversationActions,
    createSession,
    loadOlderSessions,
    reportError,
    selectSession,
    setShowArchived,
  });
  listActions.current = {
    conversationActions,
    createSession,
    loadOlderSessions,
    reportError,
    selectSession,
    setShowArchived,
  };
  const conversationList = useMemo(() => {
    if (!workspaceId || destination !== "conversations") return null;
    const actions = () => listActions.current;
    // Each action runs the page's latest closure when it is chosen.
    const sessionActions = (session: WorkbenchSession) => {
      const latest = () => actions().conversationActions(session);
      const reveal = latest().onRevealFiles;
      return {
        onRename: () => latest().onRename(),
        onGenerateTitle: () => latest().onGenerateTitle(),
        onMove: () => latest().onMove(),
        onRevealFiles: reveal && (() => latest().onRevealFiles?.()),
        onArchive: () => latest().onArchive(),
        onDelete: () => latest().onDelete(),
      };
    };
    return (
      <WorkspaceChatList
        sessions={shownSessions}
        workspaceId={workspaceId}
        sessionId={sessionId}
        hasOlderSessions={hasOlderSessions}
        onLoadOlderSessions={() => void actions().loadOlderSessions()}
        disabled={contextBusy || harnessEditor}
        showArchived={showArchived}
        onArchived={(value) => actions().setShowArchived(value)}
        onSelectSession={(id) =>
          void actions().selectSession(id).catch(actions().reportError)
        }
        onCreateSession={() =>
          void actions().createSession().catch(actions().reportError)
        }
        conversationActions={sessionActions}
        background={activity}
      />
    );
  }, [
    workspaceId,
    destination,
    shownSessions,
    sessionId,
    hasOlderSessions,
    contextBusy,
    harnessEditor,
    showArchived,
    activity,
  ]);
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
            onRenameProject={(id) => {
              dismissRail();
              void renameProject(id);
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
          toolsDisabled={contextBusy || harnessEditor}
          attentionCount={
            visibleRequests.length +
            backgroundNotices.reduce((count, item) => count + item.waiting, 0)
          }
          active={Boolean(active) || submitting}
          onStop={active ? () => void stopCurrent() : undefined}
          stopping={stopping}
          feedback={
            <>
              {deletedProject && (
                <DeletedProjectNotice project={deletedProject} />
              )}
              {navigationError ? (
                <Notice
                  role="alert"
                  tone="error"
                  onDismiss={clearNavigationError}
                >
                  {navigationError} Save the current draft, then choose the
                  destination again.
                </Notice>
              ) : actionError ? (
                <Notice role="alert" tone="error">
                  {actionError}
                  <ReportIssueLink />
                </Notice>
              ) : actionNotice ? (
                <Notice role="status">{actionNotice}</Notice>
              ) : null}
            </>
          }
          assistantFeedback={
            <>
              {warnings.map((warning) => (
                <Notice key={warning} role="status" tone="warning">
                  {warning}
                </Notice>
              ))}
              {error && (
                <Notice
                  role="alert"
                  tone="error"
                  onDismiss={() => setError(null)}
                  dismissLabel="Dismiss error"
                >
                  {error}
                  <ReportIssueLink />
                </Notice>
              )}
            </>
          }
          assistantRequest={assistantRequest}
          projectRequest={projectRequest}
          resetRequest={resetRequest}
          artifacts={
            artifactsOpen && snapshot
              ? {
                  id: artifactsId,
                  onCollapse: collapseArtifacts,
                  content: (
                    <Suspense
                      fallback={<Spinner label="Loading conversation files…" />}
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
                          <Spinner label="Opening project…" />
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
                        <Spinner label="Opening assistant profiles…" />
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
            <ConversationHeader
              title={snapshot?.session.title ?? DEFAULT_TITLE}
              inProject={Boolean(workspaceId)}
              disabled={contextBusy || harnessEditor}
              hasConversation={Boolean(snapshot)}
              onNewConversation={
                workspaceId
                  ? () => void createSession().catch(reportError)
                  : undefined
              }
              files={{
                id: artifactsId,
                open: artifactsOpen,
                available: Boolean(artifactScope),
                onToggle: () =>
                  artifactsOpen ? collapseArtifacts() : openArtifacts(null),
              }}
              menuRef={conversationMenuRef}
              onPanel={(panel) =>
                openInspector(panel, conversationMenuRef.current ?? undefined)
              }
              exporting={exporting}
              onExport={() => void exportCurrent()}
              archived={snapshot ? Boolean(snapshot.session.archivedAt) : null}
              onArchive={() =>
                snapshot &&
                void archiveSession(snapshot.session).catch(reportError)
              }
              tabs={
                conversationTabs.tabs.length > 0 ? (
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
                )
              }
            />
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
              assistantName={assistantLabel(runtime)}
              liveModel={model ? modelLabel(model) : undefined}
              modelName={modelLabel}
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
                    assistant={assistantLabel(runtime)}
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
                    ? "What the assistant sees"
                    : inspector === "outline"
                      ? "Outline"
                      : "Activity and queued messages"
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
                  onSnapshot={acceptSnapshot}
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
              onDismissError={() => setError(null)}
              notice={notice}
              warnings={warnings}
              sources={
                sources?.sessionId === sessionId ? sources.items : undefined
              }
              accessLabel={
                snapshot
                  ? accessLabel(
                      snapshot.session.overrides,
                      runtime,
                      assistantLabel(runtime),
                      snapshot.inheritedMode,
                    )
                  : undefined
              }
              draft={draft}
              canEditDraft={
                Boolean(sessionId && snapshot?.session.id === sessionId) &&
                !submitting &&
                !contextBusy &&
                !deletedProject
              }
              disabled={
                !sessionId ||
                snapshot?.session.id !== sessionId ||
                submitting ||
                Boolean(active) ||
                contextBusy ||
                Boolean(deletedProject)
              }
              active={Boolean(active)}
              stopping={stopping}
              submitting={submitting}
              contextBusy={contextBusy}
              onDraft={editDraft}
              onSend={secondModel.sendMessage}
              onRetry={(text) => void send({ text })}
              onStop={() => void stopCurrent()}
              queue={
                snapshot
                  ? {
                      // A direct API request can't take a message once sent.
                      joinable:
                        connectionDescription(runtime)?.access !== "api",
                      model,
                      effort,
                      onDispatch: (value) => {
                        submittingRef.current = value;
                        setSubmitting(value);
                      },
                      onRefresh: () => hydrate(),
                      onError: setError,
                    }
                  : undefined
              }
              onNewConversation={
                sessionId
                  ? undefined
                  : () => void createSession().catch(reportError)
              }
              onLatest={latest}
              onEarlier={() => void loadEarlier()}
              onNewer={showNewer}
              followLatestRef={followLatestRef}
              background={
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
                </>
              }
              requestCount={visibleRequests.length}
              waitingFor={
                visibleRequests[0]
                  ? requestTitle(
                      visibleRequests[0],
                      requestItem(visibleRequests[0]),
                    )
                  : null
              }
              requests={visibleRequests.map((request) => (
                <RequestCard
                  key={`${request.epoch}:${String(request.requestId)}`}
                  event={request}
                  item={requestItem(request)}
                  onResolve={resolve}
                />
              ))}
              contextTray={
                <>
                  {snapshot?.workspace && (
                    <WorkspaceContextTray
                      key={snapshot.session.id}
                      workspaceId={snapshot.workspace.id}
                      sessionId={snapshot.session.id}
                      disabled={contextBusy || Boolean(active) || submitting}
                      onError={setError}
                      onSources={(id, items) =>
                        setSources({ sessionId: id, items })
                      }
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
