// The assistant's side of the page: the conversation's tabs and menu, the
// conversation itself, its inspectors, and the controls around the message box.
import { lazy, Suspense, useState } from "react";
import type { WorkspacePageController } from "../../hooks/useWorkspacePageController";
import type { ConversationArtifactsPane } from "../../hooks/workspace/useConversationArtifacts";
import type { ConversationAttachments } from "../../hooks/workspace/useConversationAttachments";
import type useSecondModel from "../../hooks/workspace/useSecondModel";
import {
  addParagraph,
  focusDraftEnd,
} from "../../hooks/workspace/useDraftWriter";
import type { SessionActions } from "../../hooks/workspace/useSessionActions";
import { localModelLabel } from "../../lib/localModels";
import { isMac } from "../../lib/platform";
import { assistantLabel } from "../../lib/secondModel";
import type { WorkbenchSession } from "../../lib/workbench/sessionTypes";
import { MenuItem, MenuSeparator } from "../../ui/Menu";
import WorkspaceBackgroundTurnNotice from "../WorkspaceBackgroundTurnNotice";
import WorkspaceComposerMenu from "../WorkspaceComposerMenu";
import WorkspaceContextTray from "../WorkspaceContextTray";
import { ConversationMenuItems } from "../WorkspaceConversationActions";
import WorkspaceConversationView from "../WorkspaceConversationView";
import RequestCard, { requestTitle } from "../WorkspaceRequestCard";
import ConversationHeader from "./ConversationHeader";
import ConversationTabs from "./ConversationTabs";
import VoiceChat from "./VoiceChat";
import WorkspaceComposerToolbar from "./WorkspaceComposerToolbar";
import WorkspaceInspectors from "./WorkspaceInspectors";

const WorkspaceTaskCards = lazy(() => import("../WorkspaceTaskCards"));
const ConversationFromSources = lazy(() => import("./ConversationFromSources"));

/** Placeholder title until the first exchange is auto-titled or the user renames. */
const DEFAULT_TITLE = "New conversation";

const INSPECTOR_TITLES = {
  settings: "Assistant settings",
  context: "What the assistant sees",
  outline: "Outline",
  activity: "Queue history",
};

export default function ConversationPane({
  page,
  sessions,
  sessionActions,
  secondModel,
  attachments,
  artifacts,
  projectBrief,
  projectDeleted,
  onShowAutomationFiles,
  onOpenConversation,
  onTasks,
}: {
  page: WorkspacePageController;
  /** The project's conversations, with the open one as it was last saved. */
  sessions: readonly WorkbenchSession[];
  sessionActions: SessionActions;
  secondModel: ReturnType<typeof useSecondModel>;
  attachments: ConversationAttachments;
  artifacts: ConversationArtifactsPane;
  projectBrief: string | null;
  /** The project was deleted, so its conversations can only be read. */
  projectDeleted: boolean;
  onShowAutomationFiles: (sessionId: string) => void;
  /** Opens any conversation, including one in another project. */
  onOpenConversation?: (sessionId: string) => void;
  onTasks?: (sessionId: string, taskId?: string) => void;
}) {
  const {
    selection: { workspaceId, sessionId },
    chrome,
    navigation: { createSession, selectSession },
    conversation,
    persistence,
    transcript,
    sends,
    activity,
    actions,
    mutations,
    startingQueued,
    messageRef,
    context: { contextBusy, setContextBusy, contextBusyRef },
  } = page;
  const { inspector, harnessEditor, setInspector } = chrome;
  const {
    snapshot,
    models,
    model,
    runtime,
    effort,
    submitting,
    pendingUser,
    acceptSnapshot,
    hydrate,
    setError,
  } = conversation;
  const { reportError } = sessionActions;
  const responding = Boolean(conversation.active);
  const running = responding || submitting;
  const loaded = Boolean(sessionId) && snapshot?.session.id === sessionId;
  const assistant = assistantLabel(runtime);
  const modelLabel = (id: string) =>
    models.find((choice) => choice.model === id)?.displayName ??
    localModelLabel(id);
  const setBusy = (value: boolean) => {
    contextBusyRef.current = value;
    setContextBusy(value);
  };
  const [firstRequest] = activity.requests;
  /** The conversation whose sources a new one is being started with. */
  const [branching, setBranching] = useState<string | null>(null);
  const editable = loaded && !submitting && !contextBusy && !projectDeleted;
  const conversationItems = (session: WorkbenchSession) => (
    <ConversationMenuItems
      session={session}
      onShowAutomationFiles={() => onShowAutomationFiles(session.id)}
      {...sessionActions.menuFor(session)}
    />
  );
  const header = (
    <ConversationHeader
      title={snapshot?.session.title ?? DEFAULT_TITLE}
      inProject={Boolean(workspaceId)}
      disabled={contextBusy || harnessEditor}
      hasConversation={Boolean(snapshot)}
      onNewConversation={
        workspaceId ? () => void createSession().catch(reportError) : undefined
      }
      files={{
        id: artifacts.id,
        open: artifacts.isOpen,
        available: artifacts.available,
        onToggle: () =>
          artifacts.isOpen ? artifacts.collapse() : artifacts.open(null),
      }}
      menuRef={chrome.conversationMenuRef}
      onPanel={(panel) =>
        chrome.openInspector(
          panel,
          chrome.conversationMenuRef.current ?? undefined,
        )
      }
      conversationItems={
        snapshot && (
          <>
            {snapshot.session.workspaceId && (
              <>
                <MenuItem
                  disabled={running}
                  onSelect={() => setBranching(snapshot.session.id)}
                >
                  New conversation with these sources…
                </MenuItem>
                <MenuSeparator />
              </>
            )}
            {conversationItems(snapshot.session)}
          </>
        )
      }
      tabs={
        sessionActions.tabs.length > 0 ? (
          <ConversationTabs
            tabs={sessionActions.tabs}
            active={sessionId}
            working={running}
            running={activity.runningSessions}
            disabled={contextBusy || harnessEditor}
            onSelect={(id) => {
              if (id !== sessionId) void selectSession(id).catch(reportError);
            }}
            onClose={sessionActions.closeTab}
            onMove={sessionActions.moveTab}
            conversationItems={(id) => {
              const session = sessions.find((candidate) => candidate.id === id);
              return session && conversationItems(session);
            }}
          />
        ) : (
          <span className="workspace-conversation-tabs-empty">
            {snapshot?.session.title ?? DEFAULT_TITLE}
          </span>
        )
      }
    />
  );
  const inspectors = (
    <WorkspaceInspectors
      inspector={inspector}
      sessionId={sessionId}
      snapshot={snapshot}
      running={running}
      contextBusy={contextBusy}
      runtime={runtime}
      modelName={modelLabel}
      queueRevision={conversation.queueRevision}
      onCopyToDraft={
        editable
          ? (text) => {
              persistence.editDraft(
                addParagraph(conversation.draftStore.get(sessionId), text),
              );
              focusDraftEnd(messageRef);
            }
          : undefined
      }
      outlineEntries={transcript.outlineEntries}
      selectedMessage={transcript.selectedMessage}
      onJump={transcript.jumpToMessage}
      closeInspector={chrome.closeInspector}
      acceptSnapshot={acceptSnapshot}
      saveCurrentDraft={persistence.saveCurrentDraft}
      setError={setError}
      onOpenSettings={() => setInspector("settings")}
      onContextBusy={setBusy}
      onEditHarness={() => {
        setInspector(null);
        chrome.setHarnessEditor(true);
        chrome.setProjectRequest((value) => value + 1);
      }}
      onMove={
        snapshot ? () => sessionActions.askToMove(snapshot.session) : undefined
      }
      onRefresh={() => hydrate()}
    />
  );
  const composerMenu = (onQueueDraft?: () => void) => (
    <WorkspaceComposerMenu
      key={sessionId ?? "empty"}
      snapshot={snapshot}
      disabled={running || contextBusy}
      onSnapshot={acceptSnapshot}
      onBusy={attachments.setBusy}
      onMoveToProject={(id, view) => {
        if (!snapshot) return Promise.resolve(false);
        attachments.waitIn(snapshot.session.id, view);
        return sessionActions.moveSession(snapshot.session, id);
      }}
      onProjectCreated={page.updateProjectWorkspace}
      moveError={mutations.moveError}
      resumeView={attachments.waiting?.view}
      pendingFiles={attachments.waiting?.paths}
      onPendingFilesConsumed={attachments.clearWaiting}
      onQueueDraft={onQueueDraft}
      onTasks={sessionId && onTasks ? () => onTasks(sessionId) : undefined}
    />
  );
  return (
    <section
      ref={attachments.paneRef}
      className="workspace-assistant relative flex min-h-0 min-w-0 flex-1 flex-col"
      onKeyDown={(event) => {
        // A dialog opened from here is outside the section, and takes its own
        // Escape.
        if (
          event.key === "Escape" &&
          inspector &&
          !contextBusyRef.current &&
          event.currentTarget.contains(event.target as Node)
        ) {
          event.stopPropagation();
          chrome.closeInspector();
        }
      }}
    >
      {header}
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
        sessionId={sessionId}
        snapshot={snapshot}
        names={{
          assistant,
          live: model ? modelLabel(model) : undefined,
          model: modelLabel,
        }}
        second={secondModel.view}
        transcript={transcript}
        streamStore={conversation.streamStore}
        pendingUser={pendingUser}
        progress={{
          active: responding || startingQueued,
          submitting,
          starting: startingQueued,
          stopping: actions.stopping,
        }}
        approvals={{
          count: activity.requests.length,
          waitingFor: firstRequest
            ? requestTitle(firstRequest, activity.requestItem(firstRequest))
            : null,
          cards: activity.requests.map((request) => (
            <RequestCard
              key={`${request.epoch}:${String(request.requestId)}`}
              event={request}
              item={activity.requestItem(request)}
              onResolve={activity.resolve}
            />
          )),
        }}
        inspector={{
          open: Boolean(inspector),
          title: INSPECTOR_TITLES[inspector ?? "activity"],
          content: inspectors,
          onClose: chrome.closeInspector,
        }}
        start={{
          sourceRoles: attachments.sourceRoles,
          onNewConversation: sessionId
            ? undefined
            : () => void createSession().catch(reportError),
        }}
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
        notices={{
          background: activity.notices.map((item) => (
            <WorkspaceBackgroundTurnNotice
              key={item.sessionId}
              title={item.title}
              waiting={item.waiting}
              onOpen={() =>
                onOpenConversation
                  ? onOpenConversation(item.sessionId)
                  : void selectSession(item.sessionId).catch(reportError)
              }
              onOpenAutomations={
                item.automated && onTasks
                  ? () => onTasks(item.sessionId)
                  : undefined
              }
            />
          )),
          notice: conversation.notice,
          warnings: conversation.warnings,
          error: conversation.error,
          onDismissError: () => setError(null),
        }}
        draft={{
          store: conversation.draftStore,
          onChange: persistence.editDraft,
          beginQueue: persistence.beginQueue,
          editable,
          sendable:
            loaded &&
            !running &&
            !startingQueued &&
            !contextBusy &&
            !projectDeleted,
          fieldRef: messageRef,
        }}
        composer={{
          menu: composerMenu,
          contextTray: snapshot?.workspace && (
            <WorkspaceContextTray
              key={snapshot.session.id}
              workspaceId={snapshot.workspace.id}
              sessionId={snapshot.session.id}
              disabled={contextBusy || running}
              onError={setError}
              onRoles={attachments.reportRoles}
            />
          ),
          controls: (
            <WorkspaceComposerToolbar
              models={models}
              model={model}
              effort={effort}
              snapshot={snapshot}
              onSnapshot={acceptSnapshot}
              disabled={!snapshot || contextBusy || running}
              runtime={runtime}
              setRuntime={conversation.setRuntime}
              setModel={conversation.setModel}
              setEffort={conversation.setEffort}
              saveSelection={persistence.saveSelection}
              second={secondModel.setting}
              onSecondChange={secondModel.change}
            />
          ),
          voiceChat: isMac &&
            snapshot &&
            loaded &&
            !harnessEditor &&
            !inspector &&
            !actions.stopping && (
              <VoiceChat
                key={JSON.stringify([sessionId, runtime, model, effort])}
                snapshot={snapshot}
                assistant={assistant}
                busy={Boolean(running || pendingUser)}
                onSend={(spokenText, clientSubmissionId) =>
                  sends.send({ spokenText, clientSubmissionId })
                }
              />
            ),
          dropState: attachments.dropState,
        }}
        contextBusy={contextBusy}
        queue={
          snapshot
            ? {
                joinable: responding,
                model,
                effort,
                revision: conversation.queueRevision,
                onRefresh: () => hydrate(),
                onError: setError,
              }
            : undefined
        }
        onOpenFile={artifacts.open}
        onSend={secondModel.sendMessage}
        onRetry={(text) => void sends.send({ text })}
        onStop={() => void actions.stopCurrent()}
      />
      {workspaceId && branching && branching === sessionId && (
        <Suspense fallback={null}>
          <ConversationFromSources
            sessionId={sessionId}
            workspaceId={workspaceId}
            onStarted={(id) =>
              void page.projectSessions
                .loadSessions(workspaceId, undefined, true)
                .then(() => selectSession(id))
                .catch(reportError)
            }
            onClose={() => setBranching(null)}
          />
        </Suspense>
      )}
    </section>
  );
}
