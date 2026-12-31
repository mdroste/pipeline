import { WideInspectorContext } from "./ConversationReadingArea";
import { lazy, Suspense, useContext } from "react";
import type { ComponentProps } from "react";
import type { ConversationSnapshot } from "../../lib/workbench/sessionTypes";
import type { ConversationProvider } from "../../lib/workspaceProviders";
import RetainedWorkspaceView from "../RetainedWorkspaceView";
import Spinner from "../../ui/Spinner";
import WorkspaceContextInspector from "../WorkspaceContextInspector";
import WorkspaceConversationOutline, {
  type ConversationEntry,
} from "../WorkspaceConversationOutline";

const QueueHistory = lazy(() => import("./QueueHistory"));
const WorkspaceResearchPanel = lazy(() => import("../WorkspaceResearchPanel"));

interface Props {
  inspector: "settings" | "activity" | "outline" | "context" | null;
  sessionId: string | null;
  snapshot: ConversationSnapshot | null;
  running: boolean;
  contextBusy: boolean;
  runtime: ConversationProvider;
  modelName: (id: string) => string;
  /** Goes up each time the host changes this conversation's queue. */
  queueRevision: number;
  /** Adds text to the message box. Absent while nothing can be written. */
  onCopyToDraft?: (text: string) => void;
  outlineEntries: ConversationEntry[];
  selectedMessage: string | null;
  onJump: (id: string) => void;
  closeInspector: (restoreFocus?: boolean) => void;
  acceptSnapshot: ComponentProps<typeof WorkspaceResearchPanel>["onSnapshot"];
  saveCurrentDraft: NonNullable<
    ComponentProps<typeof WorkspaceResearchPanel>["beforeChange"]
  >;
  setError: (message: string | null) => void;
  onOpenSettings: () => void;
  onContextBusy: (value: boolean) => void;
  onEditHarness: () => void;
  onMove?: () => void;
  onRefresh: () => Promise<void>;
}

export default function WorkspaceInspectors({
  inspector,
  sessionId,
  snapshot,
  running,
  contextBusy,
  runtime,
  modelName,
  queueRevision,
  onCopyToDraft,
  outlineEntries,
  selectedMessage,
  onJump,
  closeInspector,
  acceptSnapshot,
  saveCurrentDraft,
  setError,
  onOpenSettings,
  onContextBusy,
  onEditHarness,
  onMove,
  onRefresh,
}: Props) {
  const wide = useContext(WideInspectorContext);
  return (
    <>
      <RetainedWorkspaceView
        key={`settings-${sessionId}`}
        active={inspector === "settings"}
      >
        {snapshot && (
          <Suspense
            fallback={
              <section className="workspace-panel-loading">
                <Spinner label="Opening assistant settings…" />
              </section>
            }
          >
            <WorkspaceResearchPanel
              key={snapshot.session.id}
              active={inspector === "settings"}
              title="Assistant settings"
              snapshot={snapshot}
              onSnapshot={acceptSnapshot}
              beforeChange={saveCurrentDraft}
              initialTab="setup"
              allowedTabs={["setup", "recipes"]}
              onBusy={onContextBusy}
              settingsDisabled={running || contextBusy}
              onError={setError}
              onEditHarness={onEditHarness}
              onMove={onMove}
            />
          </Suspense>
        )}
      </RetainedWorkspaceView>
      <RetainedWorkspaceView
        key={`activity-${sessionId}`}
        active={inspector === "activity"}
      >
        <section
          className="min-h-0 min-w-0 flex-1 overflow-auto p-4 text-ui-label"
          aria-label="Queue history"
        >
          {sessionId && (
            <Suspense fallback={<Spinner label="Opening the queue history…" />}>
              <QueueHistory
                key={sessionId}
                sessionId={sessionId}
                workspaceId={snapshot?.session.workspaceId}
                revision={queueRevision}
                running={running}
                modelName={modelName}
                onCopyToDraft={onCopyToDraft}
                onRefresh={onRefresh}
              />
            </Suspense>
          )}
        </section>
      </RetainedWorkspaceView>
      {inspector === "outline" ? (
        <WorkspaceConversationOutline
          key={sessionId}
          entries={outlineEntries}
          selectedId={selectedMessage}
          onJump={(id) => {
            if (!wide) closeInspector(false);
            onJump(id);
          }}
          onClose={() => closeInspector()}
        />
      ) : inspector === "context" ? (
        <WorkspaceContextInspector
          sessionId={sessionId}
          runtime={runtime}
          onOpenSettings={onOpenSettings}
        />
      ) : null}
    </>
  );
}
