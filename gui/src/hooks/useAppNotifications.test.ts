import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import type { QueuedRun } from "../lib/reviewTypes";
import { queuedRun as fixture } from "../test/queuedRunFixture";
const queuedRun = (status: QueuedRun["status"], key = "run-a") =>
  fixture(key, status);
import { useAppNotifications } from "./useAppNotifications";
const handlers = vi.hoisted(
  () => new Map<string, (event: { payload: unknown }) => void>(),
);
const deliverNotice = vi.hoisted(() => vi.fn().mockResolvedValue(undefined));
const off = vi.hoisted(() => vi.fn());
const invoke = vi.hoisted(() => vi.fn().mockResolvedValue(undefined));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(
    (name: string, callback: (event: { payload: unknown }) => void) => {
      handlers.set(name, callback);
      return Promise.resolve(off);
    },
  ),
}));
vi.mock("../lib/appNotifications", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../lib/appNotifications")>()),
  deliverNotice,
}));
beforeEach(() => {
  localStorage.clear();
  handlers.clear();
  vi.clearAllMocks();
});
const emit = (name: string, payload: unknown) =>
  act(() => handlers.get(name)!({ payload }));
it("listens at the shell, deduplicates repeated notices, and releases listeners", async () => {
  const view = renderHook(() => useAppNotifications([]));
  emit("tasks:notice", { id: "task", state: "finished" });
  emit("tasks:notice", { id: "task", state: "finished" });
  expect(deliverNotice).toHaveBeenCalledTimes(1);
  emit("workbench:event", { kind: "serverRequest", epoch: 1, requestId: 42 });
  expect(deliverNotice).toHaveBeenLastCalledWith(
    expect.objectContaining({ kind: "attention" }),
  );
  view.unmount();
  await waitFor(() => expect(off).toHaveBeenCalledTimes(4));
});
it("asks for missed automation notices once it can hear them", async () => {
  renderHook(() => useAppNotifications([]));
  await waitFor(() =>
    expect(invoke).toHaveBeenCalledWith("task_notices_ready"),
  );
  expect(invoke).toHaveBeenCalledTimes(1);
  for (const source of ["tasks", "missions", "discovery"])
    expect(handlers.has(`${source}:notice`)).toBe(true);
});
it("leaves missed notices for the window that stays open", async () => {
  const view = renderHook(() => useAppNotifications([]));
  view.unmount();
  await waitFor(() => expect(off).toHaveBeenCalled());
  expect(invoke).not.toHaveBeenCalled();
});
it("notifies once per Review that finishes, naming it, without replaying old state", () => {
  const view = renderHook(
    ({ runs }: { runs: QueuedRun[] }) => useAppNotifications(runs),
    {
      initialProps: {
        runs: [queuedRun("running"), queuedRun("done", "already-done")],
      },
    },
  );
  expect(deliverNotice).not.toHaveBeenCalled();
  view.rerender({
    runs: [queuedRun("failed"), queuedRun("done", "already-done")],
  });
  expect(deliverNotice).toHaveBeenCalledWith(
    expect.objectContaining({
      kind: "failure",
      title: "Review failed",
      body: expect.stringContaining("run-a.pdf"),
    }),
  );
  view.rerender({
    runs: [queuedRun("failed"), queuedRun("done", "already-done")],
  });
  expect(deliverNotice).toHaveBeenCalledTimes(1);
  view.rerender({
    runs: [queuedRun("running", "run-b"), queuedRun("queued", "run-c")],
  });
  view.rerender({
    runs: [queuedRun("done", "run-b"), queuedRun("cancelled", "run-c")],
  });
  expect(deliverNotice).toHaveBeenCalledTimes(2);
  expect(deliverNotice).toHaveBeenLastCalledWith(
    expect.objectContaining({
      kind: "completion",
      title: "Review complete",
      body: "run-b.pdf is ready to read.",
    }),
  );
});

it("delivers discovery selection and completion while its page is unmounted", () => {
  renderHook(() => useAppNotifications([]));
  emit("discovery:notice", {
    id: "portfolio",
    state: "awaitingSelection",
    revision: 4,
  });
  emit("discovery:notice", {
    id: "portfolio",
    state: "awaitingSelection",
    revision: 4,
  });
  expect(deliverNotice).toHaveBeenCalledTimes(1);
  expect(deliverNotice).toHaveBeenLastCalledWith(
    expect.objectContaining({ kind: "attention", discoveryId: "portfolio" }),
  );
  emit("discovery:notice", {
    id: "portfolio",
    state: "completed",
    revision: 8,
  });
  expect(deliverNotice).toHaveBeenLastCalledWith(
    expect.objectContaining({ kind: "completion", discoveryId: "portfolio" }),
  );
});
it("recognizes a replayed event even after the debounce period and announces a later failure", () => {
  renderHook(() => useAppNotifications([]));
  const clock = vi.spyOn(Date, "now");
  try {
    const turn = {
      kind: "turnCompleted",
      epoch: 1,
      turnId: "turn-7",
      sessionId: "chat",
      status: "completed",
    };
    emit("workbench:event", turn);
    clock.mockReturnValue(Date.now() + 12000);
    emit("workbench:event", turn);
    expect(deliverNotice).toHaveBeenCalledTimes(1);
    emit("workbench:event", { ...turn, status: "failed" });
    expect(deliverNotice).toHaveBeenCalledTimes(2);
    expect(deliverNotice).toHaveBeenLastCalledWith(
      expect.objectContaining({
        kind: "failure",
        action: expect.objectContaining({
          route: expect.objectContaining({ sessionId: "chat" }),
        }),
      }),
    );
  } finally {
    clock.mockRestore();
  }
});

it.each(["getItem", "setItem"] as const)(
  "announces an expiring sign-in once when %s fails",
  (method) => {
    vi.useFakeTimers();
    const report = {
      ready: true,
      deps: [
        {
          name: "Claude CLI",
          found: true,
          version: "",
          path: "",
          required: true,
          hint: "",
          cli_auth_status: "signed_in" as const,
          sign_in_ends: new Date(Date.now() + 3 * 86400000).toISOString(),
        },
      ],
    };
    const storage = vi.spyOn(localStorage, method).mockImplementation(() => {
      throw new DOMException("unavailable", "QuotaExceededError");
    });
    try {
      const hook = renderHook(() => useAppNotifications([], report));
      act(() => {
        vi.advanceTimersByTime(3600000);
      });
      expect(deliverNotice).toHaveBeenCalledTimes(1);
      hook.unmount();
    } finally {
      storage.mockRestore();
      vi.useRealTimers();
    }
  },
);

it("announces a Claude sign-in about to end once, across restarts", () => {
  const ends = new Date(Date.now() + 3 * 24 * 60 * 60 * 1000).toISOString();
  const report = (sign_in_ends?: string) => ({
    ready: true,
    deps: [
      {
        name: "Claude CLI",
        found: true,
        version: "2.1.354",
        path: "",
        required: true,
        hint: "",
        cli_auth_status: "signed_in" as const,
        sign_in_ends,
      },
    ],
  });
  const quiet = renderHook(() => useAppNotifications([], report()));
  expect(deliverNotice).not.toHaveBeenCalled();
  quiet.unmount();
  const first = renderHook(() => useAppNotifications([], report(ends)));
  expect(deliverNotice).toHaveBeenCalledTimes(1);
  expect(deliverNotice).toHaveBeenLastCalledWith(
    expect.objectContaining({
      kind: "attention",
      title: expect.stringContaining("Your Claude sign-in ends on"),
    }),
  );
  first.unmount();
  renderHook(() => useAppNotifications([], report(ends)));
  expect(deliverNotice).toHaveBeenCalledTimes(1);
});
