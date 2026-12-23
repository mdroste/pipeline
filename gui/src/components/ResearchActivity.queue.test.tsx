import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  within,
} from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import ResearchActivity from "./ResearchActivity";
import type { QueuedRun } from "../lib/reviewTypes";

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

it("lists running and waiting reviews from the queue, each once", async () => {
  const queued = (key: string, patch: Partial<QueuedRun>) =>
    ({
      key,
      kind: "review",
      label: `${key}.pdf`,
      status: "queued",
      waiting: null,
      error: null,
      runId: null,
      queuedAt: 1_000,
      startedAt: null,
      finishedAt: null,
      ...patch,
    }) as QueuedRun;
  const saved = (run_id: string, status: string) => ({
    run_id,
    title: run_id,
    status,
    created: "2026-12-01T00:00:00Z",
  });
  mocks.runs.mockResolvedValue([
    saved("saved-running", "running"),
    saved("saved-done", "done"),
  ]);
  const onQueuedReview = vi.fn();
  render(
    <ResearchActivity
      queue={[
        queued("live", { status: "running", runId: "saved-running" }),
        queued("next", {}),
        queued("done", { status: "done", runId: "saved-done" }),
        queued("broken", { status: "failed", error: "Couldn't read the PDF." }),
        queued("removed", { status: "cancelled" }),
      ]}
      onQueuedReview={onQueuedReview}
      onSession={vi.fn()}
      onProject={vi.fn()}
      onTasks={vi.fn()}
      onReview={vi.fn()}
    />,
  );
  await act(async () => {});
  const titles = (group: string) =>
    within(screen.getByRole("region", { name: group }))
      .getAllByRole("heading", { level: 3 })
      .map((heading) => heading.textContent);
  expect(titles("Running")).toEqual(["live.pdf"]);
  expect(titles("Waiting or paused")).toEqual(["next.pdf"]);
  expect(titles("Needs attention")).toEqual(["broken.pdf"]);
  expect(titles("Recently finished")).toEqual(["saved-done"]);
  expect(screen.getByText("Couldn't read the PDF.")).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Open next.pdf" }));
  expect(onQueuedReview).toHaveBeenCalledWith("next");
});
