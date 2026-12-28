import { useEffect, useRef } from "react";
import type { WorkspaceEntryTarget } from "./useWorkspaceRouteEntry";

/** How long the message a search result opened stays marked. */
export const MESSAGE_MARK_MS = 3000;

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
  locateMessage: (
    id: string,
    current: () => boolean,
    missing: () => void,
  ) => Promise<void>;
  jumpToMessage: (id: string) => void;
  /** Removes the mark from this message, unless another has taken it. */
  unmark: (id: string) => void;
  /** The conversation was read to its start and the message is not in it. */
  onMissing: () => void;
}

/**
 * Opens a conversation at the message a search result named. The transcript
 * opens on the newest messages. Seek once if the target is outside them,
 * then scroll to the message and mark it for a moment.
 */
export default function useMessageEntry(entry: MessageEntry) {
  const latest = useRef(entry);
  latest.current = entry;
  const entered = useRef<WorkspaceEntryTarget | undefined>(undefined);
  const wanted = useRef<{
    sessionId: string;
    messageId: string;
    opened: boolean;
    requested: boolean;
  } | null>(null);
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
              requested: false,
            }
          : null;
    }
    const want = wanted.current;
    if (!want) return;
    if (sessionId !== want.sessionId) {
      // The researcher has since opened another conversation.
      if (want.opened && sessionId) wanted.current = null;
      return;
    }
    want.opened = true;
    const { jumpToMessage, locateMessage, unmark, onMissing } = latest.current;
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
    if (want.requested) return;
    want.requested = true;
    void locateMessage(
      want.messageId,
      () => wanted.current === want,
      () => {
        wanted.current = null;
        onMissing();
      },
    );
  }, [target, sessionId, items, olderCursor, loadingEarlier]);
}
