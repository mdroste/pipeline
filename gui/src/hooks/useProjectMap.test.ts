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
