import { act, cleanup, render } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import ResearchActivity from "./ResearchActivity";

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  runs: vi.fn(),
  queue: [] as (() => void)[],
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.invoke }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (event: string, listener: () => void) => {
    if (event === "runs:queue") mocks.queue.push(listener);
    return () => undefined;
  }),
}));
vi.mock("../lib/reviewHistoryClient", () => ({
  reviewHistoryClient: { list: mocks.runs },
}));
vi.mock("../lib/automationClient", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../lib/automationClient")>()),
  automationClient: { list: vi.fn(async () => []) },
}));

beforeEach(() => {
  vi.useFakeTimers();
  mocks.queue.length = 0;
  mocks.invoke.mockResolvedValue({
    turns: [],
    jobs: [],
    pendingRequests: [],
    researchAttention: 0,
  });
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.clearAllMocks();
});

const queueEvents = async (count: number) => {
  await act(async () => {
    for (let i = 0; i < count; i += 1) mocks.queue.forEach((fire) => fire());
    await vi.advanceTimersByTimeAsync(1000);
  });
};

it("reads the review list once for a burst of queue events", async () => {
  let finishFirst!: (runs: unknown[]) => void;
  mocks.runs
    .mockImplementationOnce(
      () => new Promise((resolve) => (finishFirst = resolve)),
    )
    .mockResolvedValue([]);
  render(
    <ResearchActivity
      onSession={vi.fn()}
      onProject={vi.fn()}
      onTasks={vi.fn()}
      onReview={vi.fn()}
    />,
  );
  await act(async () => {});
  expect(mocks.queue).toHaveLength(1);
  expect(mocks.runs).toHaveBeenCalledTimes(1);

  // Events during the first read wait for it, then share one read.
  await queueEvents(6);
  expect(mocks.runs).toHaveBeenCalledTimes(1);
  await act(async () => finishFirst([]));
  expect(mocks.runs).toHaveBeenCalledTimes(2);

  await queueEvents(4);
  expect(mocks.runs).toHaveBeenCalledTimes(3);
});
