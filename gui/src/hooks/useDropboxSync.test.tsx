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
  flush: vi.fn(),
  emit: vi.fn(),
}));
vi.mock("../lib/dropboxSyncClient", () => ({ dropboxSyncClient: mocks }));
vi.mock("../lib/flushDrafts", () => ({ flushDrafts: mocks.flush }));
vi.mock("../lib/appEvents", () => ({ appEvents: { emit: mocks.emit } }));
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

describe("Dropbox synchronization coordinator", () => {
  beforeEach(async () => {
    vi.resetAllMocks();
    localStorage.clear();
    mocks.status.mockResolvedValue(enabled);
    mocks.sync.mockResolvedValue(enabled);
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

  it("skips background work while typing or paused and retries on focus when idle", async () => {
    vi.useFakeTimers();
    Object.defineProperty(document, "visibilityState", {
      configurable: true,
      value: "visible",
    });
    renderHook(useDropboxSyncBackground);
    const input = document.createElement("input");
    document.body.append(input);
    input.focus();
    await act(() => vi.advanceTimersByTimeAsync(30_000));
    expect(mocks.sync).not.toHaveBeenCalled();
    input.remove();
    await act(async () => {
      window.dispatchEvent(new Event("focus"));
    });
    expect(mocks.sync).toHaveBeenCalledOnce();
    mocks.status.mockResolvedValue({
      ...enabled,
      config: { ...enabled.config, enabled: false },
    });
    await act(() => refreshDropboxSync());
    await act(() => vi.advanceTimersByTimeAsync(30_000));
    expect(mocks.sync).toHaveBeenCalledOnce();
  });

  it("waits for an open dialog but not for one kept hidden in the page", async () => {
    vi.useFakeTimers();
    Object.defineProperty(document, "visibilityState", {
      configurable: true,
      value: "visible",
    });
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
