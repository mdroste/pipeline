import { useEffect, useMemo, useRef, useState } from "react";
import { payloadText, roleFor } from "../../lib/workspaceTranscript";
import useMessageEntry from "../useMessageEntry";
import type { WorkspaceEntryTarget } from "../useWorkspaceRouteEntry";
import useWorkspaceTranscript from "../useWorkspaceTranscript";
import type { WorkspaceConversationState } from "./useWorkspaceConversationRuntime";

/**
 * Where the researcher is reading in the open conversation: which messages
 * are on screen, the one a search or the outline marked, and whether the
 * latest stays in view.
 */
export default function useTranscriptReading(
  {
    sessionId,
    snapshot,
    setSnapshot,
    setError,
    setNotice,
  }: Pick<
    WorkspaceConversationState,
    "sessionId" | "snapshot" | "setSnapshot" | "setError" | "setNotice"
  >,
  /** The route entry. One that names a message opens the conversation there. */
  target: WorkspaceEntryTarget | undefined,
) {
  const [selectedMessage, setSelectedMessage] = useState<string | null>(null);
  const [jumpTarget, setJumpTarget] = useState<string | null>(null);
  const transcriptRef = useRef<HTMLDivElement>(null);
  const followLatestRef = useRef(true);
  const {
    allRenderedItems,
    locateMessage,
    hasEarlier,
    browsingHistory,
    renderedItems,
    transcriptStart,
    transcriptEnd,
    showLatest,
    showNewer,
    showAround,
    loadEarlier,
    loadingEarlier,
  } = useWorkspaceTranscript(snapshot, setSnapshot, setError, followLatestRef);
  /** Follows the newest message again, with none marked. */
  const showNewest = () => {
    showLatest();
    setSelectedMessage(null);
    setJumpTarget(null);
    followLatestRef.current = true;
  };
  // ConversationTranscript keeps the latest message pinned while following.
  const latest = () => {
    showNewest();
    const container = transcriptRef.current;
    if (container) container.scrollTop = container.scrollHeight;
  };
  const outlineEntries = useMemo(
    () =>
      allRenderedItems
        .map((item) => ({
          id: item.id,
          text: payloadText(item),
          role: roleFor(item),
        }))
        .filter((item) => item.text),
    [allRenderedItems],
  );
  const jumpToMessage = (id: string) => {
    const index = allRenderedItems.findIndex((item) => item.id === id);
    if (index < 0) return;
    followLatestRef.current = false;
    showAround(index);
    setSelectedMessage(id);
    setJumpTarget(id);
  };
  useMessageEntry({
    target,
    sessionId:
      sessionId && snapshot?.session.id === sessionId ? sessionId : undefined,
    items: allRenderedItems,
    olderCursor: snapshot?.olderCursor,
    loadingEarlier,
    locateMessage,
    jumpToMessage,
    unmark: (id) =>
      setSelectedMessage((selected) => (selected === id ? null : selected)),
    onMissing: () =>
      setNotice("That message is no longer in this conversation."),
  });
  useEffect(() => {
    if (!jumpTarget) return;
    const reveal = () => {
      const target = document.getElementById(`workspace-message-${jumpTarget}`);
      if (!target) return false;
      target.scrollIntoView({ block: "start" });
      target.focus({ preventScroll: true });
      setJumpTarget(null);
      return true;
    };
    if (reveal() || !transcriptRef.current) return;
    // The first message can mount after the transcript chunk arrives,
    // without a change to the page or its items.
    const observer = new MutationObserver(() => {
      if (reveal()) observer.disconnect();
    });
    observer.observe(transcriptRef.current, { childList: true, subtree: true });
    return () => observer.disconnect();
  }, [jumpTarget, renderedItems]);
  return {
    renderedItems,
    loadedItems: allRenderedItems,
    hasEarlier,
    totalItems: allRenderedItems.length + Number(browsingHistory),
    transcriptStart,
    transcriptEnd,
    loadingEarlier,
    selectedMessage,
    transcriptRef,
    followLatestRef,
    latest,
    loadEarlier,
    showNewer,
    showNewest,
    outlineEntries,
    jumpToMessage,
  };
}
