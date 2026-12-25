import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  createStreamBuffer,
  createStreamStore,
  streamFlushDelay,
} from "./streamStore";

it("flushes on the length-based cadence while rendering stays cheap", () => {
  expect(streamFlushDelay(0)).toBe(50);
  expect(streamFlushDelay(6_400)).toBe(100);
  expect(streamFlushDelay(100_000)).toBe(300);
  expect(streamFlushDelay(1_000, 10)).toBe(50);
  expect(streamFlushDelay(100_000, 150)).toBe(300);
});

it("leaves the main thread at least half idle when rendering gets slow", () => {
  expect(streamFlushDelay(1_000, 40)).toBe(80);
  expect(streamFlushDelay(200_000, 200)).toBe(400);
  expect(streamFlushDelay(200_000, 900)).toBe(1000);
});

it("forgets the last render time when a new answer starts", () => {
  const store = createStreamStore();
  store.setRenderMs(120);
  expect(store.renderMs()).toBe(0);
  store.set("Partial");
  store.setRenderMs(120);
  expect(store.renderMs()).toBe(120);
  store.set("");
  expect(store.renderMs()).toBe(0);
});

describe("the buffer in front of the store", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });
  const always = () => true;
  const start = () => {
    const store = createStreamStore();
    return { store, buffer: createStreamBuffer(store) };
  };

  it("shows what is queued when its one timer runs", () => {
    const { store, buffer } = start();
    buffer.push("a", "Part", always);
    buffer.push("a", "ial", always);
    expect(store.get()).toBe("");
    expect(vi.getTimerCount()).toBe(1);
    vi.advanceTimersByTime(50);
    expect(store.get()).toBe("Partial");
  });

  it("starts a new paragraph for another item", () => {
    const { store, buffer } = start();
    buffer.setItem("a");
    buffer.push("b", "Answer", always);
    buffer.push(null, ".", always);
    vi.runAllTimers();
    expect(store.get()).toBe("\n\nAnswer.");
  });

  it("shows queued text at once on a flush", () => {
    const { store, buffer } = start();
    buffer.push("a", "Partial", always);
    buffer.flush();
    expect(store.get()).toBe("Partial");
    expect(vi.getTimerCount()).toBe(0);
  });

  it("empties the store when cleared and leaves it when disposed", () => {
    const { store, buffer } = start();
    store.set("Shown");
    buffer.push("a", " queued", always);
    buffer.dispose();
    vi.runAllTimers();
    expect(store.get()).toBe("Shown");
    buffer.push("b", " queued", always);
    buffer.clear();
    vi.runAllTimers();
    expect(store.get()).toBe("");
  });

  it("drops text whose conversation is no longer on screen", () => {
    const { store, buffer } = start();
    buffer.push("a", "Partial", () => false);
    vi.runAllTimers();
    expect(store.get()).toBe("");
  });
});
