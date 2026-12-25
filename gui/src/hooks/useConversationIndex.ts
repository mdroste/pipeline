import { listenConversationEvents } from "../lib/workbench/events";
import { useCallback, useEffect, useRef, useState } from "react";
import { appEvents } from "../lib/appEvents";
import { workbenchErrorMessage } from "../lib/workbenchError";
import {
  conversationClient,
  type ConversationIndexRow,
  type IndexCursor,
} from "../lib/workbench/conversationClient";

export type IndexedConversation = ConversationIndexRow;
const inflight = new Map<string, ReturnType<typeof conversationClient.index>>();
// The same empty list on every render, for the memos that read it.
const NONE: IndexedConversation[] = [];
const CHANGES_THE_LIST = new Set(["sessionTitleUpdated", "turnCompleted"]);

interface ConversationIndexOptions {
  enabled?: boolean;
  archived?: boolean;
  query?: string;
  unfiled?: boolean;
  palette?: boolean;
  workspaceId?: string | null;
  limit?: number;
}

export default function useConversationIndex({
  enabled = true,
  archived = false,
  query = "",
  unfiled = false,
  palette = false,
  workspaceId,
  limit,
}: ConversationIndexOptions = {}) {
  const [conversations, setConversations] = useState<IndexedConversation[]>([]);
  const [loading, setLoading] = useState(enabled);
  const [error, setError] = useState<string | null>(null);
  const [settledQuery, setSettledQuery] = useState(query);
  useEffect(() => {
    if (!query) {
      setSettledQuery("");
      return;
    }
    const timer = setTimeout(() => setSettledQuery(query), 100);
    return () => clearTimeout(timer);
  }, [query]);
  const requestKey = JSON.stringify([
    archived,
    unfiled,
    settledQuery,
    palette,
    workspaceId,
    limit,
  ]);
  const [loadedKey, setLoadedKey] = useState<string | null>(null);
  const [request, setRequest] = useState(0);
  const next = useRef<IndexCursor | null>(null);
  const generation = useRef(0);
  const reading = useRef(false);
  // A refresh reads again as many pages as "Load more" had added for this
  // list, so a finished turn elsewhere never drops the older rows shown.
  const pages = useRef({ key: "", count: 0 });
  const [more, setMore] = useState(false);
  const [moreError, setMoreError] = useState<string | null>(null);
  const page = useCallback(
    (cursor: IndexCursor | null) => {
      const key = JSON.stringify([
        archived,
        unfiled,
        settledQuery,
        palette,
        workspaceId,
        limit,
        cursor,
      ]);
      let pending = inflight.get(key);
      if (!pending) {
        const load = conversationClient.index(
          archived,
          unfiled,
          settledQuery,
          palette,
          cursor,
          workspaceId,
          ...(limit === undefined ? [] : [limit]),
        );
        pending = load.finally(() => {
          if (inflight.get(key) === pending) inflight.delete(key);
        });
        inflight.set(key, pending);
      }
      return pending;
    },
    [archived, unfiled, settledQuery, palette, workspaceId, limit],
  );
  const read = useCallback(
    async (count: number, version: number) => {
      reading.current = true;
      setLoading(true);
      try {
        const items: IndexedConversation[] = [];
        let cursor: IndexCursor | null = null;
        let loaded = 0;
        do {
          const result = await page(cursor);
          if (generation.current !== version) return;
          items.push(...result.items);
          cursor = result.nextCursor;
          loaded++;
        } while (cursor && loaded < count);
        setConversations(items);
        next.current = cursor;
        pages.current = { key: requestKey, count: loaded };
        setMore(Boolean(cursor));
        setError(null);
        setMoreError(null);
        setLoadedKey(requestKey);
      } catch (cause) {
        if (generation.current === version) {
          setConversations([]);
          setError(workbenchErrorMessage(cause));
          setMoreError(null);
          setLoadedKey(requestKey);
        }
      } finally {
        if (generation.current === version) {
          reading.current = false;
          setLoading(false);
        }
      }
    },
    [page, requestKey],
  );
  useEffect(() => {
    if (!enabled || query !== settledQuery) return;
    next.current = null;
    setMore(false);
    const count =
      pages.current.key === requestKey ? Math.max(pages.current.count, 1) : 1;
    void read(count, ++generation.current);
    return () => {
      generation.current++;
    };
  }, [enabled, read, request, query, settledQuery, requestKey]);
  // A failed page keeps the rows already shown and its cursor, so the same
  // control can try again.
  const loadMore = () => {
    const cursor = next.current;
    if (!cursor || reading.current) return;
    const version = generation.current;
    reading.current = true;
    setLoading(true);
    setMoreError(null);
    page(cursor)
      .then((result) => {
        if (generation.current !== version) return;
        setConversations((previous) => [...previous, ...result.items]);
        next.current = result.nextCursor;
        pages.current = {
          key: requestKey,
          count: pages.current.count + 1,
        };
        setMore(Boolean(next.current));
      })
      .catch((cause) => {
        if (generation.current === version)
          setMoreError(workbenchErrorMessage(cause));
      })
      .finally(() => {
        if (generation.current === version) {
          reading.current = false;
          setLoading(false);
        }
      });
  };
  const refresh = useCallback(() => {
    inflight.clear();
    setRequest((value) => value + 1);
  }, []);
  useEffect(() => {
    if (!enabled) return;
    const offChanged = appEvents.on("conversations-changed", refresh);
    const offProjects = appEvents.on("projects-changed", ({ updated }) => {
      if (updated) refresh();
    });
    const offHost = listenConversationEvents(({ payload }) => {
      if (CHANGES_THE_LIST.has(payload.kind)) refresh();
    }).catch(() => null);
    return () => {
      offChanged();
      offProjects();
      void offHost.then((stop) => stop?.());
    };
  }, [enabled, refresh]);
  const pending =
    enabled && (loading || query !== settledQuery || loadedKey !== requestKey);
  const current = query === settledQuery && loadedKey === requestKey;
  return {
    conversations: current ? conversations : NONE,
    loading: pending,
    error: current ? error : null,
    refresh,
    more: current && more,
    loadMore,
    /** Why the last "Load more" failed; the rows already shown remain. */
    moreError: current ? moreError : null,
  };
}
