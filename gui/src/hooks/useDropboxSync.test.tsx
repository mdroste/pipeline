import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, renderHook } from "@testing-library/react";
import {
  refreshDropboxSync,
  runDropboxSync,
  useDropboxSync,
  useDropboxSyncBackground,
} from "./useDropboxSync";

const mocks = vi.hoisted(() => ({
  status: vi.fn(),
  sync: vi.fn(),
  publish: vi.fn(),
  stop: vi.fn(),
  flush: vi.fn(),
  emit: vi.fn(),
  listen: vi.fn(),
}));
vi.mock("../lib/dropboxSyncClient", () => ({ dropboxSyncClient: mocks }));
vi.mock("../lib/flushDrafts", () => ({ flushDrafts: mocks.flush }));
vi.mock("../lib/appEvents", () => ({ appEvents: { emit: mocks.emit } }));
vi.mock("../lib/workbench/events", () => ({
  listenConversationEvents: mocks.listen,
}));
const visible = (value: "visible" | "hidden") =>
  Object.defineProperty(document, "visibilityState", {
    configurable: true,
    value,
  });
const enabled = {
  config: {
    folder: "/Dropbox/Pipeline Sync",
    deviceId: "here",
    deviceName: "Here",
    enabled: true,
    lastSyncAt: null,
  },
  conflicts: [],
  conflictCount: 0,
  devices: [],
  pending: [],
  unpublished: 0,
  received: 0,
  published: 0,
};

const sent = {
  published: 0,
  remaining: 0,
  unpublished: 0,
  computers: [],
  lastSyncAt: "2026-12-23T10:00:00Z",
};

describe("Dropbox synchronization coordinator", () => {
  beforeEach(async () => {
    vi.resetAllMocks();
    localStorage.clear();
    mocks.status.mockResolvedValue(enabled);
    mocks.sync.mockResolvedValue(enabled);
    mocks.publish.mockResolvedValue(sent);
    mocks.listen.mockResolvedValue(() => {});
    visible("visible");
    await refreshDropboxSync();
  });
  afterEach(() => {
    cleanup();
    vi.useRealTimers();
  });

  it("retains drafts before syncing and notifies conversation readers of incoming data", async () => {
    mocks.sync.mockResolvedValue({ ...enabled, received: 2 });
    await runDropboxSync();
    expect(mocks.flush.mock.invocationCallOrder[0]).toBeLessThan(
      mocks.sync.mock.invocationCallOrder[0],
    );
    expect(mocks.emit).toHaveBeenCalledWith("conversations-changed", {});
  });

  it("reloads the sidebar and the open project when changes arrive", async () => {
    localStorage.setItem("pipeline.workspace.workspaceId", "project");
    await runDropboxSync();
    expect(mocks.emit).not.toHaveBeenCalled();
    mocks.sync.mockResolvedValue({ ...enabled, received: 1 });
    await runDropboxSync();
    expect(mocks.emit).toHaveBeenCalledWith("projects-changed", {});
    for (const event of ["project-folders-changed", "project-notes-changed"])
      expect(mocks.emit).toHaveBeenCalledWith(event, {
        workspaceId: "project",
      });
  });

  it("writes a large sync in batches and shows what is left", async () => {
    const { result } = renderHook(useDropboxSync);
    let finish!: (value: typeof sent) => void;
    const computers = [{ deviceId: "laptop", deviceName: "Laptop" }];
    mocks.sync.mockResolvedValue({ ...enabled, unpublished: 400, computers });
    mocks.publish
      .mockResolvedValueOnce({ ...sent, published: 250, remaining: 150 })
      .mockReturnValueOnce(
        new Promise((resolve) => {
          finish = resolve;
        }),
      );
    let done: ReturnType<typeof runDropboxSync>;
    await act(async () => {
      done = runDropboxSync();
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
    expect(result.current.busy).toBe(true);
    expect(result.current.status?.unpublished).toBe(150);
    expect(result.current.status?.computers).toEqual(computers);
    await act(async () => {
      finish({ ...sent, published: 150 });
      await done;
    });
    expect(result.current.busy).toBe(false);
    expect(result.current.status).toMatchObject({
      published: 400,
      unpublished: 0,
      config: { lastSyncAt: "2026-12-23T10:00:00Z" },
    });
  });

  it("does not sync when an editor cannot retain its draft", async () => {
    mocks.flush.mockImplementation(() => {
      throw new Error("Draft could not be retained");
    });
    await expect(runDropboxSync()).rejects.toThrow(
      "Draft could not be retained",
    );
    expect(mocks.sync).not.toHaveBeenCalled();
  });

  it("defers active native work quietly but reports incomplete dependency errors", async () => {
    const { result } = renderHook(useDropboxSync);
    mocks.sync.mockRejectedValue({
      code: "storage_conflict",
      message:
        "Stop or finish the Workspace turn before changing private storage",
    });
    await act(() => runDropboxSync(null, true));
    expect(result.current.error).toBe("");
    mocks.sync.mockRejectedValue({
      code: "storage_conflict",
      message:
        "Stop or finish the running responses before changing private storage",
    });
    await act(() => runDropboxSync(null, true));
    expect(result.current.error).toBe("");
    mocks.sync.mockRejectedValue({
      code: "storage_conflict",
      message: "Sync dependencies are incomplete",
    });
    await act(() => runDropboxSync(null, true));
    expect(result.current.error).toContain("incomplete");
  });

  it("syncs soon after Pipeline opens, with the message box focused", async () => {
    vi.useFakeTimers();
    const box = document.createElement("textarea");
    document.body.append(box);
    box.focus();
    renderHook(useDropboxSyncBackground);
    expect(mocks.sync).not.toHaveBeenCalled();
    await act(() => vi.advanceTimersByTimeAsync(2_000));
    expect(mocks.sync).toHaveBeenCalledOnce();
    await act(() => vi.advanceTimersByTimeAsync(30_000));
    expect(mocks.sync).toHaveBeenCalledTimes(2);
    box.remove();
  });

  it("waits for a pause in typing and stops while paused", async () => {
    vi.useFakeTimers();
    renderHook(useDropboxSyncBackground);
    const input = document.createElement("input");
    document.body.append(input);
    for (let second = 0; second < 40; second++) {
      input.dispatchEvent(new Event("input", { bubbles: true }));
      await act(() => vi.advanceTimersByTimeAsync(1_000));
    }
    expect(mocks.sync).not.toHaveBeenCalled();
    await act(() => vi.advanceTimersByTimeAsync(4_100));
    expect(mocks.sync).toHaveBeenCalledOnce();
    input.remove();
    mocks.status.mockResolvedValue({
      ...enabled,
      config: { ...enabled.config, enabled: false },
    });
    await act(() => refreshDropboxSync());
    await act(() => vi.advanceTimersByTimeAsync(60_000));
    expect(mocks.sync).toHaveBeenCalledOnce();
  });

  it("sends a response that ends while the window is hidden, retrying one it had to put off", async () => {
    vi.useFakeTimers();
    renderHook(useDropboxSyncBackground);
    await act(() => vi.advanceTimersByTimeAsync(2_000));
    visible("hidden");
    await act(() => vi.advanceTimersByTimeAsync(90_000));
    expect(mocks.sync).toHaveBeenCalledOnce();
    const report = mocks.listen.mock.calls[0][0];
    report({ payload: { kind: "agentMessageDelta" } });
    await act(() => vi.advanceTimersByTimeAsync(2_000));
    expect(mocks.sync).toHaveBeenCalledOnce();
    mocks.sync.mockRejectedValueOnce({
      code: "storage_conflict",
      message:
        "Stop or finish the running responses before changing private storage",
    });
    report({ payload: { kind: "turnCompleted" } });
    await act(() => vi.advanceTimersByTimeAsync(1_000));
    expect(mocks.sync).toHaveBeenCalledTimes(2);
    await act(() => vi.advanceTimersByTimeAsync(30_000));
    expect(mocks.sync).toHaveBeenCalledTimes(3);
    await act(() => vi.advanceTimersByTimeAsync(60_000));
    expect(mocks.sync).toHaveBeenCalledTimes(3);
  });

  it("syncs when the window is hidden and finishes a large sync while it stays hidden", async () => {
    vi.useFakeTimers();
    renderHook(useDropboxSyncBackground);
    await act(() => vi.advanceTimersByTimeAsync(2_000));
    window.dispatchEvent(new Event("input"));
    visible("hidden");
    mocks.sync.mockResolvedValueOnce({ ...enabled, progress: ["More"] });
    await act(async () => {
      document.dispatchEvent(new Event("visibilitychange"));
    });
    expect(mocks.sync).toHaveBeenCalledTimes(2);
    await act(() => vi.advanceTimersByTimeAsync(90_000));
    expect(mocks.sync).toHaveBeenCalledTimes(3);
  });

  it("starts once a busy store answers", async () => {
    vi.resetModules();
    const fresh = await import("./useDropboxSync");
    vi.useFakeTimers();
    mocks.status.mockRejectedValueOnce(new Error("busy"));
    renderHook(fresh.useDropboxSyncBackground);
    await act(() => vi.advanceTimersByTimeAsync(20_000));
    expect(mocks.sync).not.toHaveBeenCalled();
    await act(() => vi.advanceTimersByTimeAsync(12_000));
    expect(mocks.sync).toHaveBeenCalledOnce();
  });

  it("waits for an open dialog but not for one kept hidden in the page", async () => {
    vi.useFakeTimers();
    renderHook(useDropboxSyncBackground);
    const panel = document.createElement("div");
    panel.setAttribute("role", "dialog");
    document.body.append(panel);
    await act(() => vi.advanceTimersByTimeAsync(30_000));
    expect(mocks.sync).not.toHaveBeenCalled();
    panel.hidden = true;
    await act(() => vi.advanceTimersByTimeAsync(30_000));
    expect(mocks.sync).toHaveBeenCalledOnce();
    panel.remove();
  });

  it("does not launch overlapping synchronization passes", async () => {
    let complete!: (value: typeof enabled) => void;
    mocks.sync.mockReturnValue(
      new Promise((resolve) => {
        complete = resolve;
      }),
    );
    const first = runDropboxSync();
    await runDropboxSync(null, true);
    expect(mocks.sync).toHaveBeenCalledOnce();
    complete(enabled);
    await first;
  });

  it("runs a conflict choice made during a background pass once that pass ends", async () => {
    let complete!: (value: typeof enabled) => void;
    mocks.sync.mockReturnValueOnce(
      new Promise((resolve) => {
        complete = resolve;
      }),
    );
    const background = runDropboxSync(null, true);
    const resolution = {
      kind: "notes",
      entityId: "n1",
      expectedHeads: ["a"],
      versionId: null,
    };
    const chosen = runDropboxSync(resolution);
    await Promise.resolve();
    expect(mocks.sync).toHaveBeenCalledOnce();
    complete(enabled);
    await background;
    await chosen;
    expect(mocks.sync).toHaveBeenCalledTimes(2);
    expect(mocks.sync.mock.calls[1][1]).toBe(resolution);
  });
});
