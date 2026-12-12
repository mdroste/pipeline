import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import useProjectMap, { resetProjectMaps } from "./useProjectMap";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const calls = (command: string) =>
  vi.mocked(invoke).mock.calls.filter(([name]) => name === command).length;

beforeEach(() => {
  resetProjectMaps();
  vi.mocked(invoke).mockReset();
  vi.mocked(invoke).mockImplementation(async (command) =>
    command === "workbench_project_map"
      ? { state: "ready", readAt: String(calls("workbench_project_map")) }
      : { checks: [], meaning: "", checkedAt: "" },
  );
});

const options = {
  workspaceId: "ws",
  root: "/research",
  enabled: true,
  stamp: 1,
};

it("reads the map once for views that open one after another", async () => {
  const first = renderHook(() => useProjectMap(options));
  await waitFor(() => expect(first.result.current.map?.state).toBe("ready"));
  expect(first.result.current.checks).toBeNull();
  const second = renderHook(() =>
    useProjectMap({ ...options, withChecks: true }),
  );
  await waitFor(() => expect(second.result.current.checks).not.toBeNull());
  expect(calls("workbench_project_map")).toBe(1);
  expect(calls("workbench_project_checks")).toBe(1);
});

it("reads again when asked and when the project changed", async () => {
  const { result, rerender } = renderHook(
    (props: typeof options) => useProjectMap(props),
    { initialProps: options },
  );
  await waitFor(() => expect(result.current.map).not.toBeNull());
  act(() => result.current.reload());
  await waitFor(() => expect(calls("workbench_project_map")).toBe(2));
  rerender({ ...options, stamp: 2 });
  await waitFor(() => expect(calls("workbench_project_map")).toBe(3));
  await waitFor(() => expect(result.current.loading).toBe(false));
  expect(result.current.map?.readAt).toBe("3");
});

it("reads once for two views that saw the same change", async () => {
  const render = () =>
    renderHook((props: typeof options) => useProjectMap(props), {
      initialProps: options,
    });
  const first = render();
  const second = render();
  await waitFor(() => expect(second.result.current.map).not.toBeNull());
  expect(calls("workbench_project_map")).toBe(1);
  first.rerender({ ...options, stamp: 2 });
  second.rerender({ ...options, stamp: 2 });
  await waitFor(() => expect(first.result.current.map?.readAt).toBe("2"));
  await waitFor(() => expect(second.result.current.map?.readAt).toBe("2"));
  expect(calls("workbench_project_map")).toBe(2);
});

it("reads nothing without a folder or while the view is hidden", async () => {
  const none = renderHook(() => useProjectMap({ ...options, root: null }));
  const hidden = renderHook(() =>
    useProjectMap({ ...options, enabled: false }),
  );
  await new Promise((resolve) => setTimeout(resolve, 20));
  expect(invoke).not.toHaveBeenCalled();
  expect(none.result.current.map).toBeNull();
  expect(hidden.result.current.loading).toBe(false);
});

it("shows the last reading at once when a view opens again", async () => {
  const first = renderHook(() => useProjectMap(options));
  expect(first.result.current.pending).toBe(true);
  await waitFor(() => expect(first.result.current.pending).toBe(false));
  first.unmount();
  // The next reading never arrives; the view still has the last one.
  vi.mocked(invoke).mockImplementation(() => new Promise(() => {}));
  const again = renderHook(() => useProjectMap({ ...options, stamp: 2 }));
  expect(again.result.current.map?.state).toBe("ready");
  expect(again.result.current.pending).toBe(false);
  // A different folder starts from nothing.
  const other = renderHook(() =>
    useProjectMap({ ...options, workspaceId: "other" }),
  );
  expect(other.result.current.map).toBeNull();
  expect(other.result.current.pending).toBe(true);
});

it("shows the reading kept on this computer when the app starts again", async () => {
  const first = renderHook(() =>
    useProjectMap({ ...options, withChecks: true }),
  );
  await waitFor(() => expect(first.result.current.checks).not.toBeNull());
  first.unmount();
  // A new start of the app: nothing is held in memory, and the folder's
  // reading has not arrived yet.
  vi.resetModules();
  const { default: restarted } = await import("./useProjectMap");
  vi.mocked(invoke).mockImplementation(() => new Promise(() => {}));
  const again = renderHook(() => restarted({ ...options, withChecks: true }));
  expect(again.result.current.map?.state).toBe("ready");
  expect(again.result.current.checks?.checks).toEqual([]);
  expect(again.result.current.pending).toBe(false);
  expect(again.result.current.loading).toBe(true);
  // The kept reading is of one folder: the project's other folder starts empty.
  const moved = renderHook(() => restarted({ ...options, root: "/moved" }));
  expect(moved.result.current.map).toBeNull();
  expect(moved.result.current.pending).toBe(true);
});

it("does not hold the map back for the checks", async () => {
  vi.mocked(invoke).mockImplementation((command) =>
    command === "workbench_project_map"
      ? Promise.resolve({ state: "ready" })
      : new Promise(() => {}),
  );
  const { result } = renderHook(() =>
    useProjectMap({ ...options, withChecks: true }),
  );
  await waitFor(() => expect(result.current.map?.state).toBe("ready"));
  expect(result.current.pending).toBe(false);
  expect(result.current.loading).toBe(true);
  expect(result.current.checks).toBeNull();
});

it("is not pending for a project it will not read", () => {
  const none = renderHook(() => useProjectMap({ ...options, root: null }));
  const hidden = renderHook(() =>
    useProjectMap({ ...options, enabled: false }),
  );
  expect(none.result.current.pending).toBe(false);
  expect(hidden.result.current.pending).toBe(false);
});

it("keeps the last map and reports the error when a reading fails", async () => {
  const { result } = renderHook(() => useProjectMap(options));
  await waitFor(() => expect(result.current.map).not.toBeNull());
  vi.mocked(invoke).mockRejectedValueOnce({ message: "Folder is offline" });
  act(() => result.current.reload());
  await waitFor(() => expect(result.current.error).toBe("Folder is offline"));
  expect(result.current.map?.state).toBe("ready");
  // A failed reading is not held: the next request reads again.
  act(() => result.current.reload());
  await waitFor(() => expect(result.current.error).toBeNull());
});

it("does not publish a late reading over a new root", async () => {
  let finish!: (reading: unknown) => void;
  vi.mocked(invoke).mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        finish = resolve;
      }),
  );
  const view = renderHook(
    (root: string) => useProjectMap({ ...options, root }),
    { initialProps: "/first" },
  );
  await waitFor(() => expect(finish).toBeDefined());
  view.rerender("/next");
  await waitFor(() => expect(view.result.current.map?.readAt).toEqual("2"));
  await act(async () => finish({ state: "ready", readAt: "old" }));
  const { storedReading } = await import("../lib/project-map/lastReading");
  expect(storedReading("ws", "/next").map?.readAt).toEqual("2");
  expect(storedReading("ws", "/first").map).toBeNull();
});

it("evicts old settled readings when storage is blocked across 50 projects", async () => {
  vi.useFakeTimers();
  const get = vi.spyOn(localStorage, "getItem").mockImplementation(() => {
    throw new Error("blocked");
  });
  const set = vi.spyOn(localStorage, "setItem").mockImplementation(() => {
    throw new Error("blocked");
  });
  try {
    for (let pass = 0; pass < 2; pass++) {
      for (let i = 0; i < 50; i++) {
        const view = renderHook(() =>
          useProjectMap({
            ...options,
            workspaceId: "ws-" + i,
            root: "/root-" + i,
            withChecks: true,
          }),
        );
        expect(view.result.current.map).toBeNull();
        await act(() => vi.advanceTimersByTimeAsync(0));
        expect(view.result.current.map?.state).toBe("ready");
        expect(view.result.current.loading).toBe(false);
        view.unmount();
      }
    }
    expect(get).toHaveBeenCalled();
    expect(set).toHaveBeenCalled();
    expect(calls("workbench_project_map")).toBe(100);
    expect(calls("workbench_project_checks")).toBe(100);
  } finally {
    get.mockRestore();
    set.mockRestore();
    vi.useRealTimers();
  }
});

it("ignores an older completion when two refreshes finish in reverse order", async () => {
  let finish!: (value: unknown) => void;
  vi.mocked(invoke).mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        finish = resolve;
      }),
  );
  const view = renderHook(() => useProjectMap(options));
  await waitFor(() => expect(finish).toBeDefined());
  act(() => view.result.current.reload());
  await waitFor(() => expect(view.result.current.map?.readAt).toEqual("2"));
  await act(async () => finish({ state: "ready", readAt: "old" }));
  const again = renderHook(() => useProjectMap(options));
  expect(again.result.current.map?.readAt).toEqual("2");
  const { storedReading } = await import("../lib/project-map/lastReading");
  expect(storedReading("ws", options.root).map?.readAt).toEqual("2");
});
