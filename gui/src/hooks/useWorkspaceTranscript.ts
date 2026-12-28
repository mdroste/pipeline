import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type Dispatch,
  type RefObject,
  type SetStateAction,
} from "react";
import useMessageWindow from "./useMessageWindow";
import type { ConversationSnapshot } from "../lib/workbench/sessionTypes";
import { conversationClient } from "../lib/workbench/conversationClient";
import { workbenchErrorMessage } from "../lib/workbenchError";
import {
  shownMessages,
  TRANSCRIPT_LIMIT,
  TRANSCRIPT_OPENING,
  TRANSCRIPT_WINDOW,
} from "../lib/workspaceTranscript";

/**
 * Which messages are mounted. The window is counted from the newest message,
 * so older pages read in above it leave it in place. Scrolling toward either
 * end extends it by one step; past the limit, the far end is trimmed.
 */
interface TranscriptWindow {
  /** Messages after the window; 0 while it shows the newest. */
  fromEnd: number;
  size: number;
}
const LATEST: TranscriptWindow = { fromEnd: 0, size: TRANSCRIPT_OPENING };

/** One step further back, trimming the newest messages past the limit. */
function extendEarlier(view: TranscriptWindow): TranscriptWindow {
  return growTo(view, view.size + TRANSCRIPT_WINDOW);
}

/** The same first message after `added` newer ones arrived. */
function keepPlace(view: TranscriptWindow, added: number): TranscriptWindow {
  return view.fromEnd
    ? { ...view, fromEnd: view.fromEnd + added }
    : growTo(view, view.size + added);
}

function growTo(view: TranscriptWindow, size: number): TranscriptWindow {
  return size <= TRANSCRIPT_LIMIT
    ? { ...view, size }
    : {
        fromEnd: view.fromEnd + size - TRANSCRIPT_LIMIT,
        size: TRANSCRIPT_LIMIT,
      };
}

/** One step toward the newest, trimming the oldest messages past the limit. */
function extendNewer(view: TranscriptWindow): TranscriptWindow {
  const step = Math.min(TRANSCRIPT_WINDOW, view.fromEnd);
  return {
    fromEnd: view.fromEnd - step,
    size: Math.min(TRANSCRIPT_LIMIT, view.size + step),
  };
}

export default function useWorkspaceTranscript(
  snapshot: ConversationSnapshot | null,
  setSnapshot: Dispatch<SetStateAction<ConversationSnapshot | null>>,
  setError: (error: string) => void,
  /** Whether the reader is following the latest message. */
  followLatest: RefObject<boolean>,
) {
  const [view, setView] = useState<TranscriptWindow>(LATEST);
  const [loadingEarlier, setLoadingEarlier] = useState(false);
  const loading = useRef(false);
  const current = useRef(snapshot);
  current.current = snapshot;
  const search = useMessageWindow(snapshot, setError);
  const rows = search.rows ?? snapshot?.items;
  const allRenderedItems = useMemo(
    () => shownMessages(rows ?? [], snapshot?.turns ?? []),
    [rows, snapshot?.turns],
  );
  const total = allRenderedItems.length;
  // Messages that arrive while the reader is elsewhere join below. Otherwise
  // each would push the oldest one out, along with what is being read.
  const newest = allRenderedItems[total - 1]?.id;
  const [seenNewest, setSeenNewest] = useState(newest);
  if (newest !== seenNewest) {
    setSeenNewest(newest);
    const seen = allRenderedItems.findIndex((item) => item.id === seenNewest);
    if (seen >= 0 && !search.history && !followLatest.current)
      setView((old) => keepPlace(old, total - 1 - seen));
  }
  const fromEnd = Math.min(view.fromEnd, Math.max(0, total - 1));
  const transcriptEnd = Math.max(0, total - fromEnd);
  const transcriptStart = Math.max(0, transcriptEnd - view.size);
  const renderedItems = useMemo(
    () => allRenderedItems.slice(transcriptStart, transcriptEnd),
    [allRenderedItems, transcriptStart, transcriptEnd],
  );
  const viewRef = useRef({ transcriptStart, full: false });
  viewRef.current = {
    transcriptStart,
    full: renderedItems.length >= view.size,
  };
  /** Shows the newest messages again, in one window. */
  const showLatest = () => {
    search.reset();
    setView(LATEST);
  };
  /** Extends the window toward the newest message. */
  const showNewer = () => {
    if (!search.history || fromEnd > 0) {
      setView(extendNewer);
      return;
    }
    if (!search.history.newer) return showLatest();
    void search.extend(false, (added) => {
      setView((old) => extendNewer({ ...old, fromEnd: added }));
    });
  };
  /** Shows the window that holds the message at `index`. */
  const showAround = (index: number) => {
    if (index >= transcriptStart && index < transcriptEnd) return;
    // The message sits mid-window, with a full window near either end.
    const end = Math.min(
      total,
      Math.max(
        index + 1 + Math.floor(TRANSCRIPT_WINDOW / 2),
        TRANSCRIPT_WINDOW,
      ),
    );
    setView({ fromEnd: total - end, size: TRANSCRIPT_WINDOW });
  };
  const loadEarlier = async (
    source: "transcript" | "outline" = "transcript",
  ) => {
    if (source === "transcript" && viewRef.current.transcriptStart > 0) {
      setView(extendEarlier);
      return;
    }
    if (search.history) {
      if (search.history.earlier)
        await search.extend(true, (added, removed) => {
          setView((old) => {
            const grown =
              added && viewRef.current.full ? extendEarlier(old) : old;
            return {
              ...grown,
              fromEnd: Math.max(0, grown.fromEnd - removed),
            };
          });
        });
      return;
    }
    const before = snapshot?.olderCursor;
    if (!snapshot || !before || loading.current) return;
    const session = snapshot.session.id;
    // Fill a short window before extending, so a tool-heavy page cannot
    // shift an unseen boundary message past what is shown.
    const extend = source === "transcript" && viewRef.current.full;
    loading.current = true;
    setLoadingEarlier(true);
    try {
      const page = await conversationClient.transcriptPage(session, before);
      // Refresh/navigation invalidates the page request even within the same session.
      if (
        current.current?.session.id !== session ||
        current.current.olderCursor !== before
      )
        return;
      setSnapshot((old) => {
        if (!old || old.session.id !== session || old.olderCursor !== before)
          return old;
        const ids = new Set(old.items.map((item) => item.id));
        return {
          ...old,
          items: [
            ...page.items.filter((item) => !ids.has(item.id)),
            ...old.items,
          ],
          olderCursor: page.nextCursor,
        };
      });
      if (extend) setView(extendEarlier);
    } catch (cause) {
      if (current.current?.session.id === session)
        setError(workbenchErrorMessage(cause));
    } finally {
      loading.current = false;
      setLoadingEarlier(false);
    }
  };
  // Tool activity alone shows nothing, so keep reading back to a message.
  const olderCursor = search.history ? null : snapshot?.olderCursor;
  const nothingToShow = allRenderedItems.length === 0;
  useEffect(() => {
    if (nothingToShow && olderCursor) void loadEarlier();
  }, [nothingToShow, olderCursor]);
  return {
    allRenderedItems,
    renderedItems,
    transcriptStart,
    transcriptEnd,
    showLatest,
    showNewer,
    showAround,
    loadEarlier,
    loadingEarlier: loadingEarlier || search.busy,
    locateMessage: search.locate,
    hasEarlier: search.history?.earlier ?? Boolean(olderCursor),
    // A final step switches from the search cache to the current live tail.
    browsingHistory: Boolean(search.history),
  };
}
