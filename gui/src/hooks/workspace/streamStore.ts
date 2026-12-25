import type { SetStateAction } from "react";

/**
 * The answer being streamed. It lives outside React state so a flush re-renders
 * only the message showing it, not the page that owns the conversation.
 */
export interface StreamStore {
  get: () => string;
  set: (next: SetStateAction<string>) => void;
  subscribe: (listener: () => void) => () => void;
  /** How long the last render of the answer took, in ms; 0 for a new answer. */
  renderMs: () => number;
  setRenderMs: (ms: number) => void;
}

const STREAM_FLUSH_MS = 50;
const MAX_STREAM_FLUSH_MS = 300;
const MAX_SLOW_FLUSH_MS = 1000;

/**
 * A long answer flushes less often: each flush lays the message out again, and
 * parses its open block, or all of it when it defines links or footnotes. A
 * render slower than half the interval stretches it, so the main thread stays
 * at least half idle while a long answer streams.
 */
export const streamFlushDelay = (length: number, renderMs = 0) =>
  Math.max(
    Math.min(MAX_STREAM_FLUSH_MS, Math.max(STREAM_FLUSH_MS, length / 64)),
    Math.min(MAX_SLOW_FLUSH_MS, 2 * renderMs),
  );

export function createStreamStore(): StreamStore {
  let text = "";
  let renderMs = 0;
  const listeners = new Set<() => void>();
  return {
    get: () => text,
    set: (next) => {
      const value = typeof next === "function" ? next(text) : next;
      if (value === text) return;
      text = value;
      if (!value) renderMs = 0;
      for (const listener of listeners) listener();
    },
    subscribe: (listener) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    renderMs: () => renderMs,
    setRenderMs: (ms) => {
      if (text) renderMs = ms;
    },
  };
}
