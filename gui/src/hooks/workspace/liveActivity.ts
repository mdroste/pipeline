/**
 * The step a running response is taking, for the line under the last message.
 *
 * It belongs to the conversation's stream store: the event bridge writes it
 * and the transcript reads it, so the two share it without more plumbing, and
 * it lives exactly as long as that store. Like the stream, it sits outside
 * React state, so a change re-renders the status line alone. Only item
 * start and end events change it, never answer text.
 */
import { liveLabel } from "../../lib/workspaceActivity";
import type { WorkbenchEvent } from "../../lib/workbench/runtimeTypes";
import type { StreamStore } from "./streamStore";

export interface LiveActivity {
  /** The conversation on screen when the response took its first step. */
  sessionId: string | null;
  epoch: number;
  threadId: string;
  turnId: string;
  /** Steps still running, newest last. */
  running: ReadonlyArray<{ itemId: string; label: string }>;
}

export interface LiveActivityStore {
  get: () => LiveActivity | null;
  set: (next: LiveActivity | null) => void;
  subscribe: (listener: () => void) => () => void;
}

/** Parallel tool calls are few; a runaway stream cannot grow this. */
const MAX_RUNNING = 16;

const stores = new WeakMap<StreamStore, LiveActivityStore>();

export function liveActivityFor(stream: StreamStore): LiveActivityStore {
  let store = stores.get(stream);
  if (store) return store;
  let current: LiveActivity | null = null;
  const listeners = new Set<() => void>();
  store = {
    get: () => current,
    set: (next) => {
      if (next === current) return;
      current = next;
      for (const listener of listeners) listener();
    },
    subscribe: (listener) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
  };
  stores.set(stream, store);
  return store;
}

/** The plain words for what the response is doing now, if a step is running. */
export function liveStep(
  activity: LiveActivity | null,
  sessionId: string | null | undefined,
): string | null {
  if (!activity || activity.sessionId !== (sessionId ?? null)) return null;
  return activity.running[activity.running.length - 1]?.label ?? null;
}

/**
 * Follows one runtime event. `here` is set when the event belongs to the
 * response this page streams, the same rule that admits answer text. Ends are
 * accepted from any conversation, so a step that finished while the
 * researcher was elsewhere does not linger.
 */
export function observeLiveActivity(
  stream: StreamStore,
  event: WorkbenchEvent,
  here: { record: boolean; sessionId: string | null; root?: string | null },
) {
  const store = liveActivityFor(stream);
  const current = store.get();
  const same =
    current !== null &&
    current.threadId === event.threadId &&
    current.turnId === event.turnId;
  switch (event.kind) {
    case "connectionClosed":
      if (current?.epoch === event.epoch) store.set(null);
      return;
    case "turnStarted":
    case "turnCompleted":
      if (same || (event.kind === "turnStarted" && here.record))
        store.set(null);
      return;
    case "itemCompleted":
      if (same && current.running.some((step) => step.itemId === event.itemId))
        store.set({
          ...current,
          running: current.running.filter(
            (step) => step.itemId !== event.itemId,
          ),
        });
      return;
    case "itemStarted": {
      if (
        !here.record ||
        typeof event.threadId !== "string" ||
        typeof event.turnId !== "string" ||
        typeof event.itemId !== "string" ||
        typeof event.itemKind !== "string"
      )
        return;
      const label = liveLabel(
        event.itemKind,
        event.item,
        here.root ? [here.root] : [],
      );
      if (!label) return;
      const itemId = event.itemId;
      const running = (same ? current.running : [])
        .filter((step) => step.itemId !== itemId)
        .concat({ itemId, label })
        .slice(-MAX_RUNNING);
      store.set({
        sessionId: here.sessionId,
        epoch: event.epoch,
        threadId: event.threadId,
        turnId: event.turnId,
        running,
      });
    }
  }
}
