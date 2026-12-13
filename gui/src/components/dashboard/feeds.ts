/** The native process pins one research folder until restart. Settings and
 * Dashboard share its connection list and a memory-only cache of results.
 * Only setup and link replacement send an address across the bridge. */
import {
  dashboardClient,
  type Change,
  type Connection,
} from "../../lib/dashboardClient";
export type { Selection } from "../../lib/dashboardClient";
import { useEffect, useSyncExternalStore } from "react";
import { googleEvents } from "./googleEvents";
import type { Meeting } from "./calendar";
type Issue = { title: string; url: string; number: number };
export type Feed = Connection & {
  updated?: number;
  checked?: number;
  error?: string;
  refreshing?: boolean;
  events: Meeting[];
  issues: Issue[];
};
function parse(text: string, busy: boolean): Promise<Meeting[]> {
  return new Promise((resolve, reject) => {
    const worker = new Worker(
      new URL("./calendar.worker.ts", import.meta.url),
      { type: "module" },
    );
    const stop = () => {
      worker.terminate();
      clearTimeout(timer);
    };
    const fail = () => {
      stop();
      reject(Error("Could not read this calendar."));
    };
    const timer = setTimeout(fail, 8000);
    worker.onmessage = ({ data }) => {
      stop();
      if (Array.isArray(data)) resolve(data);
      else fail();
    };
    worker.onerror = fail;
    worker.postMessage({ text, busy });
  });
}
export function issues(text: string): Issue[] {
  const list: unknown = JSON.parse(text);
  if (!Array.isArray(list)) throw Error();
  return list
    .filter(
      (i) =>
        !i.pull_request &&
        typeof i.title === "string" &&
        typeof i.html_url === "string" &&
        /^https:\/\/github\.com\/[\w.-]+\/[\w.-]+\/issues\/\d+$/.test(
          i.html_url,
        ) &&
        Number.isInteger(i.number),
    )
    .map((i) => ({
      title: i.title.slice(0, 300),
      number: i.number,
      url: i.html_url,
    }));
}
type State = {
  feeds: Feed[];
  ready: boolean;
  saving: boolean;
  error?: string;
};
let state: State = { feeds: [], ready: false, saving: false };
const listeners = new Set<() => void>();
function subscribe(update: () => void) {
  listeners.add(update);
  return () => {
    listeners.delete(update);
  };
}
function publish(part: Partial<State>) {
  state = { ...state, ...part };
  for (const listener of listeners) listener();
}
function patch(id: string, update: Partial<Feed>) {
  publish({
    feeds: state.feeds.map((f) => (f.id === id ? { ...f, ...update } : f)),
  });
}

// Bound simultaneous downloads and disposable calendar workers. Superseded
// refreshes must not restore a disconnected source or reveal a hidden title.
const pending = new Map<string, symbol>();
const queue: Array<() => Promise<void>> = [];
let running = 0;
function next() {
  while (running < 3 && queue.length) {
    running++;
    void queue.shift()!().finally(() => {
      running--;
      next();
    });
  }
}
function refresh(feed: Feed) {
  const { id, provider, busy } = feed;
  if (pending.has(id)) return;
  const ticket = Symbol();
  pending.set(id, ticket);
  patch(id, { refreshing: true });
  queue.push(async () => {
    if (pending.get(id) !== ticket) return;
    let result: Partial<Feed>;
    try {
      const raw = await dashboardClient.feed(id);
      if (pending.get(id) !== ticket) return;
      const rows =
        provider === "GitHub"
          ? { issues: issues(raw) }
          : {
              events: feed.account
                ? googleEvents(raw, busy)
                : await parse(raw, busy),
            };
      result = { ...rows, updated: Date.now(), error: undefined };
    } catch (e) {
      result = {
        error: typeof e === "string" ? e : "Could not read this source.",
      };
    }
    if (pending.get(id) !== ticket) return;
    pending.delete(id);
    patch(id, { ...result, refreshing: false, checked: Date.now() });
  });
  next();
}
function sync() {
  for (const feed of state.feeds) refresh(feed);
}
async function change(change: Change) {
  if (state.saving) return false;
  publish({ saving: true, error: undefined });
  try {
    const list = await dashboardClient.connections(change);
    const old = new Map(state.feeds.map((f) => [f.id, f]));
    const reload = new Set<string>();
    const feeds = list.map((c) => {
      const prev = old.get(c.id);
      if (
        prev &&
        c.busy === prev.busy &&
        !(
          change.action === "save" &&
          change.id === c.id &&
          (change.address || change.selection)
        )
      )
        return { ...prev, ...c };
      pending.delete(c.id);
      if (change.action === "save") reload.add(c.id);
      return { ...c, events: [], issues: [] };
    });
    for (const id of pending.keys())
      if (!feeds.some((f) => f.id === id)) pending.delete(id);
    publish({ feeds, ready: true, saving: false });
    for (const f of feeds) if (reload.has(f.id)) refresh(f);
    return true;
  } catch (e) {
    publish({
      saving: false,
      error:
        typeof e === "string" ? e : "Could not update connections. Try again.",
    });
    return false;
  }
}
export function useFeeds(automatic = true) {
  const snapshot = useSyncExternalStore(subscribe, () => state);
  useEffect(() => {
    if (!state.ready) void change({ action: "list" });
  }, []);
  useEffect(() => {
    if (!automatic || !snapshot.ready) return;
    const due = () => {
      for (const f of state.feeds)
        if (!f.checked || Date.now() - f.checked >= f.minutes * 60000)
          refresh(f);
    };
    due();
    const timer = setInterval(due, 30000);
    return () => clearInterval(timer);
  }, [automatic, snapshot.ready]);
  return {
    ...snapshot,
    clearError: () => {
      if (state.ready && state.error) publish({ error: undefined });
    },
    sync,
    refresh,
    change,
    assign: (id: string, series: string, projectId: string) =>
      change({ action: "assign", id, series, projectId }),
  };
}
export type Connections = ReturnType<typeof useFeeds>;
