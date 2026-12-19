import { expect, it } from "vitest";
import { createStreamStore, streamFlushDelay } from "./streamStore";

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
