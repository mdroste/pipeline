import { useSyncExternalStore } from "react";

/**
 * The message being written. Like the streamed answer, it lives outside React
 * state, so a key typed draws only the message box again and not the page.
 *
 * The text belongs to one conversation. Asked for another's, the store answers
 * with an empty draft, so nothing can save one conversation's text in another
 * while the page is still switching between them.
 */
export interface DraftStore {
  get: (sessionId: string | null | undefined) => string;
  set: (sessionId: string, text: string) => void;
  /** Drops the text of a conversation that is no longer the open one. */
  opened: (sessionId: string | null) => void;
  subscribe: (listener: () => void) => () => void;
}

export function createDraftStore(): DraftStore {
  let owner: string | null = null;
  let text = "";
  const listeners = new Set<() => void>();
  const write = (nextOwner: string | null, nextText: string) => {
    if (nextOwner === owner && nextText === text) return;
    owner = nextOwner;
    text = nextText;
    for (const listener of [...listeners]) listener();
  };
  return {
    get: (sessionId) => (sessionId && sessionId === owner ? text : ""),
    set: write,
    opened: (sessionId) => {
      if (owner !== sessionId) write(null, "");
    },
    subscribe: (listener) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
  };
}

/** The open conversation's draft, drawing its reader again at every change. */
export const useDraft = (
  store: DraftStore,
  sessionId: string | null | undefined,
) => useSyncExternalStore(store.subscribe, () => store.get(sessionId));
