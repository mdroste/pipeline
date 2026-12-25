import type { DraftStore } from "../hooks/workspace/draftStore";

/** The draft of the conversation a rendered page has open. */
export const openDraft = (page: {
  selection: { sessionId: string | null };
  conversation: { draftStore: DraftStore };
}) => page.conversation.draftStore.get(page.selection.sessionId);
