/** The native process pins one research folder until restart. Settings and
 * Dashboard share its connection list and a memory-only cache of results.
 * Only setup and link replacement send an address across the bridge. */
import {
  dashboardClient,
  rowsOf,
  type Change,
  type Connection,
  type Work,
} from "../../lib/dashboardClient";
export type { Selection } from "../../lib/dashboardClient";
import { useEffect, useSyncExternalStore } from "react";
import { googleEvents } from "./googleEvents";
import type { CalendarRead, Meeting } from "./calendar";
type Issue = { title: string; url: string; number: number };
/** An open Todoist task or Trello card. */
export type Task = {
  id: string;
  title: string;
  due: string | null;
  url: string;
  list: string;
};
export type Feed = Connection & {
  updated?: number;
  checked?: number;
  error?: string;
  refreshing?: boolean;
  /** The service had more than Pipeline reads. */
  more?: boolean;
  events: Meeting[];
  issues: Issue[];
  tasks: Task[];
  works: Work[];
};
const TASK_LINK =
  /^https:\/\/(app\.todoist\.com\/app\/task|trello\.com\/c)\/[\w-]+$/;
function tasks(text: string): Task[] {
  return rowsOf(text)
    .filter(
      (t) =>
        typeof t?.id === "string" &&
        typeof t.title === "string" &&
        typeof t.url === "string" &&
        TASK_LINK.test(t.url) &&
        (t.due === null || typeof t.due === "string"),
    )
    .map((t) => ({
      id: t.id,
      title: t.title.slice(0, 300),
      due: t.due,
      url: t.url,
      list: typeof t.list === "string" ? t.list.slice(0, 120) : "",
    }));
}
function works(text: string): Work[] {
  return rowsOf(text).filter(
    (w) =>
      typeof w?.id === "string" &&
      typeof w.title === "string" &&
      (w.url === null || /^https:\/\//.test(w.url)),
  );
}
function parse(text: string, busy: boolean): Promise<CalendarRead> {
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
      reject(Error("Couldn't read this calendar."));
    };
    const timer = setTimeout(fail, 8000);
    worker.onmessage = ({ data }) => {
      if (!Array.isArray(data?.events) || !Array.isArray(data.truncated))
        return fail();
      stop();
      resolve(data);
    };
    worker.onerror = fail;
    worker.postMessage({ text, busy });
  });
}
export function issues(text: string): Issue[] {
  return rowsOf(text)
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
      // A calendar link answers with the calendar file itself. The worker
      // detects truncation, while every other service reports it in JSON.
      if (
        !feed.account &&
        (provider === "Google Calendar" || provider === "Trello")
      ) {
        const { events, truncated } = await parse(raw, busy);
        result = { events, more: truncated.length > 0 };
      } else {
        const rows =
          provider === "GitHub"
            ? { issues: issues(raw) }
            : provider === "Todoist" || provider === "Trello cards"
              ? { tasks: tasks(raw) }
              : provider === "OpenAlex"
                ? { works: works(raw) }
                : { events: googleEvents(raw, busy) };
        result = { ...rows, more: JSON.parse(raw).more === true };
      }
      result.updated = Date.now();
      result.error = undefined;
    } catch (e) {
      result = {
        error: typeof e === "string" ? e : "Couldn't read this source.",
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
      return { ...c, events: [], issues: [], tasks: [], works: [] };
    });
    for (const id of pending.keys())
      if (!feeds.some((f) => f.id === id)) pending.delete(id);
    publish({ feeds, ready: true, saving: false });
    for (const f of feeds) if (reload.has(f.id)) refresh(f);
    return true;
  } catch (e) {
    publish({
      saving: false,
      error: typeof e === "string" ? e : "Couldn't update connections.",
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
