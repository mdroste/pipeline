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
  const [more, setMore] = useState(false);
  const read = useCallback(
    async (cursor: IndexCursor | null, version: number) => {
      reading.current = true;
      setLoading(true);
      try {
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
        const result = await pending;
        if (generation.current !== version) return;
        setConversations((previous) =>
          cursor ? [...previous, ...result.items] : result.items,
        );
        next.current = result.nextCursor;
        setMore(Boolean(next.current));
        setError(null);
        setLoadedKey(requestKey);
      } catch (cause) {
        if (generation.current === version) {
          setConversations([]);
          setError(workbenchErrorMessage(cause));
          setLoadedKey(requestKey);
        }
      } finally {
        if (generation.current === version) {
          reading.current = false;
          setLoading(false);
        }
      }
    },
    [archived, unfiled, settledQuery, palette, workspaceId, limit, requestKey],
  );
  useEffect(() => {
    if (!enabled || query !== settledQuery) return;
    next.current = null;
    setMore(false);
    void read(null, ++generation.current);
    return () => {
      generation.current++;
    };
  }, [enabled, read, request, query, settledQuery]);
  const loadMore = () => {
    if (next.current && !reading.current)
      void read(next.current, generation.current);
  };
  const refresh = useCallback(() => {
    inflight.clear();
    setRequest((value) => value + 1);
  }, []);
  useEffect(() => {
    if (!enabled) return;
    const offChanged = appEvents.on("conversations-changed", refresh);
    const offHost = listenConversationEvents(({ payload }) => {
      if (CHANGES_THE_LIST.has(payload.kind)) refresh();
    }).catch(() => null);
    return () => {
      offChanged();
      void offHost.then((stop) => stop?.());
    };
  }, [enabled, refresh]);
  const pending =
    enabled && (loading || query !== settledQuery || loadedKey !== requestKey);
  const current = query === settledQuery && loadedKey === requestKey;
  return {
    conversations: current ? conversations : [],
    loading: pending,
    error: current ? error : null,
    refresh,
    more: current && more,
    loadMore,
  };
}
