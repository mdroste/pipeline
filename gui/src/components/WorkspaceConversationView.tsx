// The open conversation: the transcript as one log of what happened, then
// the strip of notices and the message box. Approvals the response waits on
// sit at the end of the transcript; messages written while it runs wait in
// a queue above the message box.
import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ComponentProps,
  type ReactNode,
} from "react";
import { appEvents } from "../lib/appEvents";
import type { FileLocation } from "../lib/fileLinks";
import { startTiming } from "../lib/performanceTrace";
import { conversationClient } from "../lib/workbench/conversationClient";
import type { ConversationSnapshot } from "../lib/workbench/sessionTypes";
import { fromResearcher, payloadText } from "../lib/workspaceTranscript";
import type { StreamStore } from "../hooks/workspace/streamStore";
import useDraftWriter from "../hooks/workspace/useDraftWriter";
import type { QueueOptions } from "../hooks/workspace/useQueuedMessages";
import Button from "../ui/Button";
import Notice from "../ui/Notice";
import { FileNavigationContext } from "./file-workspace/FileNavigation";
import ConversationComposer, {
  type ComposerParts,
  type ConversationDraft,
} from "./workspace/ConversationComposer";
import ConversationNotices from "./workspace/ConversationNotices";
import type {
  ConversationNames,
  ConversationProgress,
} from "./workspace/conversationProgress";
import ConversationTranscript, {
  type ConversationInspector,
  type ConversationStart,
  type PendingApprovals,
  type TranscriptReading,
} from "./workspace/ConversationTranscript";
import { PICTURE_PASTED } from "./workspace/pastedPicture";
import type { SecondModelView } from "./workspace/SecondModelControls";
import "./WorkspaceTranscript.css";
import "./WorkspaceComposer.css";
import "./workspace/ConversationFlow.css";
import "../ui/page.css";

interface Props {
  /** The conversation the page has open, which can still be loading. */
  sessionId: string | null;
  snapshot: ConversationSnapshot | null;
  names: ConversationNames;
  /** The conversation's second model. Absent where one cannot be used. */
  second?: SecondModelView;
  transcript: TranscriptReading;
  streamStore: StreamStore;
  pendingUser: string | null;
  progress: ConversationProgress;
  approvals: PendingApprovals;
  inspector?: ConversationInspector;
  /** What an empty conversation offers. */
  start?: ConversationStart;
  taskCards?: ReactNode;
  notices: ComponentProps<typeof ConversationNotices>;
  draft: ConversationDraft;
  composer: ComposerParts;
  /** Files or sources are being added. */
  contextBusy: boolean;
  /** Messages written while a response runs wait in this queue. */
  queue?: QueueOptions;
  onOpenFile?: (location: FileLocation) => void;
  onSend: () => void;
  /** Sends a prompt again, after a failure. */
  onRetry?: (text: string) => void;
  onStop: () => void;
}

const NO_START: ConversationStart = {};

export default function WorkspaceConversationView({
  sessionId,
  snapshot,
  names,
  second,
  transcript,
  streamStore,
  pendingUser,
  progress,
  approvals,
  inspector,
  start = NO_START,
  taskCards,
  notices,
  draft,
  composer,
  contextBusy,
  queue,
  onOpenFile,
  onSend: sendMessage,
  onRetry,
  onStop: stopMessage,
}: Props) {
  const { active, submitting, stopping = false } = progress;
  const sendTiming = useRef<ReturnType<typeof startTiming>>(undefined);
  const stopTiming = useRef<ReturnType<typeof startTiming>>(undefined);
  const onSend = () => {
    sendTiming.current = startTiming("send-pending");
    sendMessage();
  };
  const onStop = () => {
    stopTiming.current = startTiming("stop-pending");
    stopMessage();
  };
  // Measure local acknowledgement separately from any model wait.
  useLayoutEffect(() => {
    const send = (pendingUser || submitting || active) && sendTiming.current;
    const stop = (stopping || !active) && stopTiming.current;
    if (!send && !stop) return;
    const frame = requestAnimationFrame(() => {
      if (send && send === sendTiming.current) {
        send();
        sendTiming.current = undefined;
      }
      if (stop && stop === stopTiming.current) {
        stop();
        stopTiming.current = undefined;
      }
    });
    return () => cancelAnimationFrame(frame);
  }, [pendingUser, submitting, active, stopping]);
  useEffect(
    () => () => {
      sendTiming.current = stopTiming.current = undefined;
    },
    [snapshot?.session.id],
  );
  const closed = Boolean(start.onNewConversation);
  const write = useDraftWriter(
    draft.store,
    sessionId,
    draft.fieldRef,
    draft.onChange,
  );
  const { loadedItems, totalItems, transcriptEnd, transcriptRef } = transcript;
  // The prompt Edit and Retry work from: the researcher's newest message.
  const lastPrompt =
    transcriptEnd >= totalItems
      ? [...loadedItems].reverse().find((item) => fromResearcher(item))
      : undefined;
  const [picturePasted, setPicturePasted] = useState(false);
  const fileNavigation = useMemo(() => {
    const sessionId = snapshot?.session.id;
    if (!sessionId) return null;
    const checkpointId = snapshot.session.overrides?.projectCheckpointId;
    return {
      path: "conversation.md",
      root: checkpointId
        ? undefined
        : ((snapshot.folder ?? snapshot.workspace)?.root ?? undefined),
      open: onOpenFile ?? (() => {}),
      openAbsolute: onOpenFile ?? (() => {}),
      image: async (path: string) => {
        const file = await conversationClient.readConversationFile(
          sessionId,
          path,
        );
        if (!file.base64 || !file.mime.startsWith("image/"))
          throw new Error("Image unavailable");
        return `data:${file.mime};base64,${file.base64}`;
      },
    };
  }, [
    snapshot?.session.id,
    snapshot?.workspace?.root,
    snapshot?.folder?.root,
    snapshot?.session.overrides?.projectCheckpointId,
    onOpenFile,
  ]);
  return (
    <FileNavigationContext.Provider value={fileNavigation}>
      {snapshot?.session.overrides?.automaticWorkingCopy === true &&
        snapshot.workspace && (
          <Notice
            className="mx-4 mt-2"
            action={
              <Button
                size="sm"
                onClick={() =>
                  appEvents.emit("workspace-destination", {
                    workspaceId: snapshot.workspace!.id,
                    tab: "edits",
                  })
                }
              >
                Assistant edits
              </Button>
            }
          >
            Changes stay in a separate copy until you accept them.
          </Notice>
        )}
      <ConversationTranscript
        snapshot={snapshot}
        names={names}
        second={second}
        transcript={transcript}
        lastPrompt={lastPrompt}
        streamStore={streamStore}
        pendingUser={pendingUser}
        progress={progress}
        idle={draft.sendable && !active && !submitting}
        approvals={approvals}
        inspector={inspector}
        start={start}
        taskCards={taskCards}
        write={draft.editable && !closed ? write : undefined}
        canEditDraft={draft.editable}
        onReply={() => {
          second?.setRecipient("second");
          draft.fieldRef.current?.focus();
        }}
        onRetry={onRetry}
        onStop={onStop}
      />
      <ConversationNotices
        {...notices}
        notice={picturePasted ? PICTURE_PASTED : notices.notice}
      />
      <ConversationComposer
        sessionId={sessionId}
        snapshot={snapshot}
        draft={draft}
        parts={composer}
        progress={progress}
        assistantName={names.assistant}
        modelName={names.model}
        second={second}
        queue={queue}
        busy={contextBusy}
        closed={closed}
        recall={lastPrompt ? payloadText(lastPrompt) : ""}
        stopOnEscape={!inspector?.open}
        transcriptRef={transcriptRef}
        onPicture={setPicturePasted}
        onSend={onSend}
        onStop={onStop}
      />
    </FileNavigationContext.Provider>
  );
}
