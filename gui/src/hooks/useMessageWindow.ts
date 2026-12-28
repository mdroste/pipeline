import { useMemo, useRef, useState } from "react";
import { conversationClient } from "../lib/workbench/conversationClient";
import type {
  ConversationSnapshot,
  TranscriptItem,
} from "../lib/workbench/sessionTypes";
import { workbenchErrorMessage } from "../lib/workbenchError";
import { shownMessages } from "../lib/workspaceTranscript";

// The store caps each page at 200 items and 8 MiB of serialized payload.
// Keep the reader's page and two neighbors separate from the live snapshot.
const PAGE_LIMIT = 3;
interface History {
  session: string;
  pages: TranscriptItem[][];
  earlier: boolean;
  newer: boolean;
}
const cursor = ({ id, createdAt }: TranscriptItem) => ({ id, createdAt });

export default function useMessageWindow(
  snapshot: ConversationSnapshot | null,
  setError: (error: string) => void,
) {
  const session = snapshot?.session.id;
  const [history, setHistory] = useState<History | null>(null);
  const [busy, setBusy] = useState(false);
  const generation = useRef(0);
  const pending = useRef(false);
  const live = useRef(snapshot);
  live.current = snapshot;
  function reset() {
    generation.current++;
    pending.current = false;
    setBusy(false);
    setHistory(null);
  }
  if (history && history.session !== session) reset();
  const rows = useMemo(() => history?.pages.flat(), [history]);

  async function read(
    position: Parameters<typeof conversationClient.messageWindow>[1],
    accept: (items: TranscriptItem[], more: boolean) => void,
  ) {
    if (!session || pending.current) return;
    const revision = ++generation.current;
    pending.current = true;
    setBusy(true);
    const valid = () =>
      revision === generation.current && live.current?.session.id === session;
    try {
      const page = await conversationClient.messageWindow(session, position);
      if (valid()) accept(page.items, Boolean(page.nextCursor));
    } catch (cause) {
      if (valid()) setError(workbenchErrorMessage(cause));
    } finally {
      if (generation.current === revision) {
        pending.current = false;
        setBusy(false);
      }
    }
  }
  function locate(target: string, current: () => boolean, missing: () => void) {
    return read({ target }, (items, more) => {
      if (!session || !current()) return;
      if (
        !shownMessages(items, live.current?.turns ?? []).some(
          (i) => i.id === target,
        )
      ) {
        missing();
        return;
      }
      setHistory({ session, pages: [items], earlier: true, newer: more });
    });
  }
  function extend(
    earlier: boolean,
    adjust: (added: number, removed: number) => void,
  ) {
    if (!history || !rows?.length) return;
    const position = earlier
      ? { before: cursor(rows[0]) }
      : { after: cursor(rows[rows.length - 1]) };
    return read(position, (items, more) => {
      const pages = history.pages.slice();
      if (items.length) {
        if (earlier) pages.unshift(items);
        else pages.push(items);
      }
      const dropped =
        pages.length > PAGE_LIMIT
          ? earlier
            ? pages.pop()
            : pages.shift()
          : undefined;
      const visible = (page: TranscriptItem[]) =>
        shownMessages(page, live.current?.turns ?? []).length;
      setHistory({
        ...history,
        pages,
        earlier: earlier ? more : history.earlier || !!dropped,
        newer: earlier ? history.newer || !!dropped : more,
      });
      adjust(visible(items), visible(dropped ?? []));
    });
  }
  return { history, rows, busy, reset, locate, extend };
}
