import {
  lazy,
  memo,
  Suspense,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { createPortal } from "react-dom";
import { useWorkspacePageController } from "../hooks/useWorkspacePageController";
import useConversationArtifacts from "../hooks/workspace/useConversationArtifacts";
import useConversationAttachments from "../hooks/workspace/useConversationAttachments";
import useSecondModel from "../hooks/workspace/useSecondModel";
import useSessionActions from "../hooks/workspace/useSessionActions";
import { startTiming } from "../lib/performanceTrace";
import type { AppRoute } from "../lib/router";
import {
  closesProjectViews,
  confirmDiscardUnsavedText,
  hasUnsavedText,
} from "../lib/unsavedText";
import { conversationClient } from "../lib/workbench/conversationClient";
import type { ReviewHandoff } from "../lib/workbench/releaseTypes";
import { workbenchErrorMessage } from "../lib/workbenchError";
import { listedSessions } from "../lib/workspaceSessionState";
import Notice from "../ui/Notice";
import Spinner from "../ui/Spinner";
import { renameProject } from "./projectActions";
import { ProjectChatsContext } from "./WorkspaceChatList";
import { AutomationFilesDialog } from "./WorkspaceConversationActions";
import WorkspaceDesk from "./WorkspaceDesk";
import WorkspaceRailNavigation from "./WorkspaceRailNavigation";
import ConversationPane from "./workspace/ConversationPane";
import DeletedProjectNotice from "./workspace/DeletedProjectNotice";
import useConversationList from "./workspace/useConversationList";
import { useWorkspaceRail } from "./workspace/useWorkspaceRail";
import WorkspaceDialogs from "./workspace/WorkspaceDialogs";
import "./WorkspaceNavigation.css";
import "./WorkspaceInspector.css";

const WorkspaceProjectSurface = lazy(() => import("./WorkspaceProjectSurface"));
const ConversationArtifacts = lazy(() => import("./ConversationArtifacts"));
const WorkspaceHarnessEditor = lazy(() => import("./WorkspaceHarnessEditor"));

function WorkspacePage({
  titleActions,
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
  titleActions?: HTMLDivElement | null;
  onAllProjects?: () => void;
  /** Opens any conversation, including one in another project. */
  onOpenConversation?: (sessionId: string) => void;
  onSaveHandlerChange?: (
    save: ((next?: AppRoute) => Promise<boolean>) | null,
  ) => void;
  entryTarget?: Extract<AppRoute, { page: "workspace" }>;
  entryRequest?: number;
  entrySurface?: "chat" | "project";
  newProjectRequest?: number;
  onNewProjectRequestHandled?: () => void;
  onTasks?: (sessionId: string, taskId?: string) => void;
  onReviewHandoff?: (handoff: ReviewHandoff) => void;
}) {
  const page = useWorkspacePageController({
    entryTarget,
    entryRequest,
    entrySurface,
    newProjectRequest,
    onNewProjectRequestHandled,
  });
  const {
    selection: { workspaces, workspaceId, sessions, sessionId },
    chrome,
    navigation: {
      selectProject,
      selectSession,
      createSession,
      projectCreated,
      openResearchConversation,
    },
    projectSessions: { hasOlderSessions, loadOlderSessions },
    conversation: {
      snapshot,
      active,
      submitting,
      acceptSnapshot,
      error,
      setError,
      warnings,
    },
    persistence: { saveCurrentDraft },
    activity,
    actions: { actionError, actionNotice, stopCurrent, stopping },
    mutations,
    context: { contextBusy, setContextBusy, contextBusyRef },
  } = page;
  const { destination, harnessEditor, navigateProject } = chrome;
  const currentWorkspace =
    workspaces.find((item) => item.id === workspaceId) ?? null;
  // Back, a saved link or a relaunch can still open a deleted project.
  const deletedProject = currentWorkspace?.archivedAt ? currentWorkspace : null;
  const [automationFilesFor, setAutomationFilesFor] = useState<string | null>(
    null,
  );
  // The desk below is drawn anew for each project. What must outlast a
  // conversation's move to another project is kept here.
  const secondModel = useSecondModel({
    destination: page.persistence.destination,
    sessionId,
    snapshot,
    runtime: page.conversation.runtime,
    live: page.sends.liveSecond,
    send: page.sends.send,
    sendBoth: page.sends.sendBoth,
    saveSecondModel: page.persistence.saveSecondModel,
  });
  const artifacts = useConversationArtifacts(sessionId, snapshot);
  const attachments = useConversationAttachments(page);
  const [projectBrief, setProjectBrief] = useState<string | null>(null);

  const [entryTiming] = useState(() => startTiming("workspace-entry"));
  useEffect(() => {
    if (!entryTiming) return;
    const frame = requestAnimationFrame(entryTiming);
    return () => cancelAnimationFrame(frame);
  }, [entryTiming]);
  // Read when the leave check runs, so a reply arriving does not register the
  // check again.
  const opened = useRef({ workspaceId, sessions, session: snapshot?.session });
  opened.current = { workspaceId, sessions, session: snapshot?.session };
  const closesProject = useCallback(async (next?: AppRoute) => {
    const { workspaceId, sessions, session } = opened.current;
    const id = next?.page === "workspace" ? next.sessionId : undefined;
    let project: string | null | undefined;
    if (id) {
      const listed =
        session?.id === id ? session : sessions.find((item) => item.id === id);
      // An archived conversation, or one on a later page of the list, is
      // looked up, as entering its route does.
      project = listed
        ? listed.workspaceId
        : await conversationClient.sessionSnapshot(id).then(
            (found) => found.session.workspaceId,
            () => undefined,
          );
    }
    return closesProjectViews(next, workspaceId, project);
  }, []);
  useEffect(() => {
    onSaveHandlerChange?.(async (next) => {
      if (contextBusy || harnessEditor) {
        setError("Finish the open editor before leaving this project.");
        return false;
      }
      // Text typed into the project's own views closes with them. Another
      // section or conversation of this project keeps them, so only a move
      // that leaves the project asks.
      if (
        hasUnsavedText() &&
        (await closesProject(next)) &&
        !(await confirmDiscardUnsavedText())
      )
        return false;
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
    closesProject,
  ]);

  const [switcherVisible, setSwitcherVisible] = useState(false);
  const { rail, dismissRail } = useWorkspaceRail(
    workspaceId,
    currentWorkspace?.name ?? null,
    createSession,
    navigateProject,
    setError,
    destination,
    contextBusy || harnessEditor,
  );
  // The project pane is memoized, so a reply arriving leaves it alone. Its
  // callbacks stay stable and run the latest closures.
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
        ...activity.elsewhere.map((item) => item.sessionId),
      ]),
    [sessions, openStarted, sessionId, activity.elsewhere],
  );
  const surfaceSessions = useMemo(
    () =>
      shownSessions.map((session) =>
        currentSession?.id === session.id ? currentSession : session,
      ),
    [shownSessions, currentSession],
  );
  const sessionActions = useSessionActions(page, paneSessions);
  const { reportError } = sessionActions;
  const conversationList = useConversationList(
    page,
    sessionActions,
    shownSessions,
  );
  return (
    <div className="workspace-chat-shell flex h-full min-h-0 min-w-0 bg-surface">
      {rail?.slot &&
        createPortal(
          <WorkspaceRailNavigation
            key={workspaceId ?? "unfiled"}
            compact={rail.slot.dataset.compact === "true"}
            onSwitcherVisible={setSwitcherVisible}
            project={currentWorkspace}
            projects={workspaces}
            destination={destination}
            sessions={shownSessions}
            hasOlderSessions={hasOlderSessions}
            onLoadOlderSessions={() => void loadOlderSessions()}
            sessionId={sessionId}
            chatOpen={chrome.surface === "chat"}
            background={activity.elsewhere}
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
              chrome.setProjectDialog(true);
            }}
            onRenameProject={(id) => {
              dismissRail();
              void renameProject(id);
            }}
            onAllProjects={() => {
              dismissRail();
              onAllProjects?.();
            }}
            conversationActions={sessionActions.menuFor}
          />,
          rail.slot,
        )}
      <WorkspaceDialogs
        projectDialog={chrome.projectDialog}
        setProjectDialog={chrome.setProjectDialog}
        projectCreated={projectCreated}
        moveTarget={mutations.moveTarget}
        workspaces={workspaces}
        moving={mutations.moving}
        moveError={mutations.moveError}
        moveSession={sessionActions.moveSession}
        setMoveTarget={mutations.setMoveTarget}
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
          titleActions={
            workspaceId && destination === "files" && !harnessEditor
              ? titleActions
              : null
          }
          switcherVisible={switcherVisible}
          onNewProject={() => chrome.setProjectDialog(true)}
          toolsDisabled={contextBusy || harnessEditor}
          attentionCount={
            activity.requests.length +
            activity.notices.reduce((count, item) => count + item.waiting, 0)
          }
          active={Boolean(active) || submitting}
          onStop={active ? () => void stopCurrent() : undefined}
          stopping={stopping}
          feedback={
            <>
              {deletedProject && (
                <DeletedProjectNotice project={deletedProject} />
              )}
              {chrome.navigationError ? (
                <Notice
                  role="alert"
                  tone="error"
                  onDismiss={() => chrome.setNavigationError(null)}
                >
                  {chrome.navigationError} Save the current draft, then choose
                  the destination again.
                </Notice>
              ) : actionError ? (
                <Notice role="alert" tone="error">
                  {actionError}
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
                </Notice>
              )}
            </>
          }
          assistantRequest={chrome.assistantRequest}
          projectRequest={chrome.projectRequest}
          resetRequest={chrome.resetRequest}
          artifacts={
            artifacts.isOpen && snapshot
              ? {
                  id: artifacts.id,
                  onCollapse: artifacts.collapse,
                  content: (
                    <Suspense
                      fallback={<Spinner label="Loading conversation files…" />}
                    >
                      <ConversationArtifacts
                        key={snapshot.session.id}
                        snapshot={snapshot}
                        active={Boolean(active)}
                        initial={artifacts.location}
                        onClose={artifacts.collapse}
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
                        sessions={surfaceSessions}
                        onResumeSession={resumeSession}
                        onStartConversation={startConversation}
                        onAllProjects={
                          onAllProjects ? showAllProjects : undefined
                        }
                        destination={destination}
                        onDestination={chrome.recordDestination}
                        navigationInSidebar
                        snapshot={snapshot}
                        onSnapshot={acceptSnapshot}
                        onConversation={openResearchConversation}
                        onProjectBrief={setProjectBrief}
                        onWorkspaceChanged={page.updateProjectWorkspace}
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
                        chrome.setHarnessEditor(false);
                        chrome.setInspector("settings");
                      }}
                    />
                  </Suspense>
                )}
              </>
            ) : null
          }
        >
          <ConversationPane
            page={page}
            sessions={paneSessions}
            sessionActions={sessionActions}
            secondModel={secondModel}
            attachments={attachments}
            artifacts={artifacts}
            projectBrief={projectBrief}
            projectDeleted={Boolean(deletedProject)}
            onShowAutomationFiles={setAutomationFilesFor}
            onOpenConversation={onOpenConversation}
            onTasks={onTasks}
          />
        </WorkspaceDesk>
      </ProjectChatsContext.Provider>
    </div>
  );
}

// Memoized so a background review event that redraws the app shell leaves the
// page alone. The shell passes state values and callbacks that keep their
// identity, so a skipped render never hides a change.
export default memo(WorkspacePage);
