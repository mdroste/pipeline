import { invoke } from "@tauri-apps/api/core";
import type { TranscriptCursor } from "./sessionTypes";

/** Where a search stopped, handed back to read older messages. */
export interface MessageSearchCursor {
  updatedAt: string;
  sessionId: string;
  item: TranscriptCursor | null;
}

export interface MessageSearchHit {
  sessionId: string;
  sessionTitle: string;
  workspaceId: string | null;
  projectName: string | null;
  /** The transcript item, which the conversation scrolls to. */
  itemId: string;
  speaker: "you" | "assistant";
  /** The connection that answered; absent on the researcher's messages. */
  runtime: string | null;
  createdAt: string;
  excerpt: string;
}

export interface MessageSearchPage {
  hits: MessageSearchHit[];
  /** Present while older messages remain unread. */
  nextCursor: MessageSearchCursor | null;
  /** Conversations this page began reading. */
  conversations: number;
  messages: number;
}

export const messageSearchClient = {
  /**
   * Messages that contain the phrase, newest conversation first. One call
   * reads a bounded part of the history; `cursor` continues from where the
   * last one stopped. A null project searches every project and conversations
   * with none.
   */
  search(
    query: string,
    workspaceId: string | null,
    cursor: MessageSearchCursor | null,
    limit = 20,
    signal?: AbortSignal,
  ) {
    const requestId = signal ? crypto.randomUUID() : undefined;
    const cancel = () => {
      void invoke("workbench_cancel_message_search", { requestId }).catch(
        () => {},
      );
    };
    signal?.addEventListener("abort", cancel, { once: true });
    return invoke<MessageSearchPage>("workbench_message_search", {
      requestId,
      request: { query, workspaceId, cursor, limit },
    }).finally(() => signal?.removeEventListener("abort", cancel));
  },
};
