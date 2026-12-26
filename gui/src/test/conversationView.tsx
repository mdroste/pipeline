import { createRef, type ComponentProps, type ReactNode } from "react";
import { vi } from "vitest";
import WorkspaceConversationView from "../components/WorkspaceConversationView";
import type { ConversationProgress } from "../components/workspace/conversationProgress";
import type { ConversationDraft } from "../components/workspace/ConversationComposer";
import type {
  ConversationStart,
  TranscriptReading,
} from "../components/workspace/ConversationTranscript";
import { createDraftStore } from "../hooks/workspace/draftStore";
import { createStreamStore } from "../hooks/workspace/streamStore";

type View = ComponentProps<typeof WorkspaceConversationView>;

/** The parts of a conversation a test can set, one by one. */
export type ConversationViewOptions = Partial<
  Pick<
    View,
    | "snapshot"
    | "second"
    | "streamStore"
    | "pendingUser"
    | "contextBusy"
    | "queue"
    | "onOpenFile"
    | "onSend"
    | "onRetry"
    | "onStop"
  > &
    View["notices"] &
    ConversationProgress &
    ConversationStart &
    Omit<TranscriptReading, "loadEarlier" | "showNewer" | "latest"> & {
      requests: ReactNode;
      requestCount: number;
      waitingFor: string;
      assistantName: string;
      /** The model answering now. */
      liveModel: string;
      modelName: (id: string) => string;
      dropState: View["composer"]["dropState"];
      composerMenu: ReactNode;
      inspectorOpen: boolean;
      /** Earlier messages are saved but not read yet. */
      hasEarlier: boolean;
      onEarlier: () => void;
      onNewer: () => void;
      messageRef: ConversationDraft["fieldRef"];
      draft: string;
      onDraft: ConversationDraft["onChange"];
      disabled: boolean;
      canEditDraft: boolean;
    }
>;

/** The open conversation on its own, without the page that drives it. */
export function conversationView(options: ConversationViewOptions = {}) {
  const {
    renderedItems = [],
    totalItems = renderedItems.length,
    disabled = false,
    hasEarlier,
  } = options;
  const snapshot =
    hasEarlier && options.snapshot
      ? {
          ...options.snapshot,
          olderCursor: { createdAt: "2026-01-01", id: "older" },
        }
      : (options.snapshot ?? null);
  const sessionId = snapshot?.session.id ?? "open";
  const store = createDraftStore();
  store.set(sessionId, options.draft ?? "");
  return (
    <WorkspaceConversationView
      sessionId={sessionId}
      snapshot={snapshot}
      names={{
        assistant: options.assistantName ?? "ChatGPT",
        live: options.liveModel,
        model: options.modelName ?? ((id) => id),
      }}
      second={options.second}
      transcript={{
        renderedItems,
        loadedItems: options.loadedItems ?? renderedItems,
        totalItems,
        transcriptStart: options.transcriptStart ?? 0,
        transcriptEnd: options.transcriptEnd ?? totalItems,
        loadingEarlier: options.loadingEarlier ?? false,
        selectedMessage: options.selectedMessage ?? null,
        transcriptRef: options.transcriptRef ?? createRef(),
        followLatestRef: options.followLatestRef ?? { current: true },
        latest: vi.fn(),
        loadEarlier: options.onEarlier ?? vi.fn(),
        showNewer: options.onNewer ?? vi.fn(),
      }}
      streamStore={options.streamStore ?? createStreamStore()}
      pendingUser={options.pendingUser ?? null}
      progress={{
        active: options.active ?? false,
        submitting: options.submitting ?? false,
        starting: options.starting,
        stopping: options.stopping,
      }}
      approvals={{
        count: options.requestCount ?? 0,
        waitingFor: options.waitingFor,
        cards: options.requests ?? null,
      }}
      inspector={{
        open: options.inspectorOpen ?? false,
        title: "Inspector",
        content: null,
      }}
      start={{
        sources: options.sources,
        access: options.access,
        onNewConversation: options.onNewConversation,
      }}
      notices={{
        background: options.background,
        notice: options.notice ?? null,
        warnings: options.warnings ?? [],
        error: options.error ?? null,
        onDismissError: options.onDismissError,
      }}
      draft={{
        store,
        onChange: options.onDraft ?? vi.fn(),
        editable: options.canEditDraft ?? !disabled,
        sendable: !disabled,
        fieldRef: options.messageRef ?? createRef(),
      }}
      composer={{
        menu: options.composerMenu ?? null,
        contextTray: null,
        dropState: options.dropState,
      }}
      contextBusy={options.contextBusy ?? false}
      queue={options.queue}
      onOpenFile={options.onOpenFile}
      onSend={options.onSend ?? vi.fn()}
      onRetry={options.onRetry}
      onStop={options.onStop ?? vi.fn()}
    />
  );
}
