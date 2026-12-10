import { useEffect, useRef } from "react";
import type { WorkspaceEntryTarget } from "./useWorkspaceRouteEntry";

/** How long the message a search result opened stays marked. */
export const MESSAGE_MARK_MS = 3000;
/** Reads of one older page before a failing load is left to its own error. */
const PAGE_ATTEMPTS = 3;

interface MessageEntry {
  /** The route entry. One that names a message opens the conversation there. */
  target: WorkspaceEntryTarget | undefined;
  /** The conversation on screen, once its transcript has loaded. */
  sessionId: string | undefined;
  /** Its loaded messages. */
  items: readonly { id: string }[];
  /** Where its older messages begin; empty once every message is loaded. */
  olderCursor: unknown;
  loadingEarlier: boolean;
  loadEarlier: (source: "outline") => Promise<void>;
  jumpToMessage: (id: string) => void;
  /** Removes the mark from this message, unless another has taken it. */
  unmark: (id: string) => void;
  /** The conversation was read to its start and the message is not in it. */
  onMissing: () => void;
}

/**
 * Opens a conversation at the message a search result named. The transcript
 * loads its newest messages first, so older pages are read until the message
 * is among them. It is then scrolled to and marked for a moment.
 */
export default function useMessageEntry(entry: MessageEntry) {
  const latest = useRef(entry);
  latest.current = entry;
  const entered = useRef<WorkspaceEntryTarget | undefined>(undefined);
  const wanted = useRef<{
    sessionId: string;
    messageId: string;
    opened: boolean;
  } | null>(null);
  const page = useRef({ cursor: "", attempts: 0 });
  const mark = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(
    () => () => {
      if (mark.current) clearTimeout(mark.current);
    },
    [],
  );
  const { target, sessionId, items, olderCursor, loadingEarlier } = entry;
  useEffect(() => {
    if (entered.current !== target) {
      entered.current = target;
      wanted.current =
        target?.sessionId && target.messageId
          ? {
              sessionId: target.sessionId,
              messageId: target.messageId,
              opened: false,
            }
          : null;
      page.current = { cursor: "", attempts: 0 };
    }
    const want = wanted.current;
    if (!want) return;
    if (sessionId !== want.sessionId) {
      // The researcher has since opened another conversation.
      if (want.opened && sessionId) wanted.current = null;
      return;
    }
    want.opened = true;
    const { jumpToMessage, loadEarlier, unmark, onMissing } = latest.current;
    if (items.some((item) => item.id === want.messageId)) {
      wanted.current = null;
      jumpToMessage(want.messageId);
      if (mark.current) clearTimeout(mark.current);
      mark.current = setTimeout(() => unmark(want.messageId), MESSAGE_MARK_MS);
      return;
    }
    if (loadingEarlier) return;
    if (!olderCursor) {
      wanted.current = null;
      onMissing();
      return;
    }
    const cursor = JSON.stringify(olderCursor);
    const attempts =
      page.current.cursor === cursor ? page.current.attempts + 1 : 1;
    page.current = { cursor, attempts };
    if (attempts > PAGE_ATTEMPTS) {
      wanted.current = null;
      return;
    }
    void loadEarlier("outline");
  }, [target, sessionId, items, olderCursor, loadingEarlier]);
}
