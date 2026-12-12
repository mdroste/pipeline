import { startTiming } from "../lib/performanceTrace";
import { useEffect, useMemo, useRef, useState } from "react";
import { messageSearchEntries } from "../lib/messageSearch";
import {
  messageSearchClient,
  type MessageSearchCursor,
  type MessageSearchHit,
  type MessageSearchPage,
} from "../lib/workbench/messageSearchClient";

// Cancellation is cooperative. One search runs at a time, and a search
// whose phrase has since changed is dropped before it reaches native code.
let lastSearch: Promise<unknown> = Promise.resolve();
function searchInTurn(
  current: () => boolean,
  search: () => Promise<MessageSearchPage>,
) {
  const run = lastSearch.then(() => (current() ? search() : null));
  lastSearch = run.catch(() => null);
  return run;
}

interface Results {
  key: string;
  hits: MessageSearchHit[];
  cursor: MessageSearchCursor | null;
  conversations: number;
  loading: boolean;
  failed: boolean;
}
const NO_HITS: MessageSearchHit[] = [];
const empty = (key: string, loading = false): Results => ({
  key,
  hits: NO_HITS,
  cursor: null,
  conversations: 0,
  loading,
  failed: false,
});

/**
 * Searches conversation messages for the phrase, in one project or in all of
 * them. Each read covers the newest conversations not yet searched;
 * `loadMore` reads further back.
 */
export default function useMessageSearch(
  query: string,
  kind: string,
  workspaceId: string | null,
) {
  const phrase = query.trim();
  const enabled = kind === "All types" || kind === "Messages";
  const valid =
    [...phrase].length >= 2 && new TextEncoder().encode(phrase).length <= 500;
  const [attempt, setAttempt] = useState(0);
  const key = JSON.stringify([phrase, workspaceId, attempt]);
  const [result, setResult] = useState<Results>(() => empty(key));
  const controller = useRef<AbortController | null>(null);
  const live = useRef<() => boolean>(() => false);
  useEffect(() => {
    let current = true;
    live.current = () => current;
    setResult(empty(key, enabled && valid));
    if (!enabled || !valid)
      return () => {
        current = false;
      };
    const stop = new AbortController();
    controller.current = stop;
    const finishTiming = startTiming("search");
    const timer = setTimeout(() => {
      searchInTurn(
        () => current,
        () =>
          messageSearchClient.search(
            phrase,
            workspaceId,
            null,
            20,
            stop.signal,
          ),
      )
        .then((page) => {
          if (current && page) finishTiming?.();
          if (current && page)
            setResult({
              key,
              hits: page.hits,
              cursor: page.nextCursor,
              conversations: page.conversations,
              loading: false,
              failed: false,
            });
        })
        .catch(() => {
          if (current) setResult({ ...empty(key), failed: true });
        });
    }, 300);
    return () => {
      current = false;
      stop.abort();
      clearTimeout(timer);
    };
  }, [key, enabled, valid, phrase, workspaceId]);
  const visible = result.key === key ? result : empty(key, enabled && valid);
  const entries = useMemo(
    () => messageSearchEntries(visible.hits, phrase),
    [visible.hits, phrase],
  );
  const loadMore = () => {
    const cursor = visible.cursor;
    if (!cursor || visible.loading) return;
    const current = live.current;
    const update = (change: (old: Results) => Results) =>
      setResult((old) => (old.key === key && current() ? change(old) : old));
    update((old) => ({ ...old, loading: true }));
    searchInTurn(current, () =>
      messageSearchClient.search(
        phrase,
        workspaceId,
        cursor,
        20,
        controller.current?.signal,
      ),
    )
      .then((page) => {
        if (page)
          update((old) => ({
            ...old,
            hits: [...old.hits, ...page.hits],
            cursor: page.nextCursor,
            conversations: old.conversations + page.conversations,
            loading: false,
          }));
      })
      .catch(() => update((old) => ({ ...old, loading: false, failed: true })));
  };
  return {
    entries,
    conversations: visible.conversations,
    loading: visible.loading,
    failed: visible.failed,
    more: Boolean(visible.cursor),
    enabled,
    valid,
    loadMore,
    retry: () => setAttempt((n) => n + 1),
  };
}
