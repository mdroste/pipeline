import { createElement, type ReactNode } from "react";
import { WorkspacePaneVisibility } from "../workspacePaneVisibility";
import { act, renderHook, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { appEvents } from "../../lib/appEvents";
import { projectClient } from "../../lib/projectClient";
import { workspaceClient } from "../../lib/workbench/workspaceClient";
import { readProjectHome } from "../../lib/projectQueries";
import { useProjectSurfaceData } from "./useProjectSurfaceData";

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async () => vi.fn()),
}));
vi.mock("../../lib/projectClient", () => ({
  projectClient: { home: vi.fn(), mutate: vi.fn() },
}));
vi.mock("../../lib/workbench/workspaceClient", () => ({
  workspaceClient: { getWorkspace: vi.fn() },
}));

it("refreshes a mounted review surface when opened from an automatic copy", async () => {
  const home = { settings: { body: {} }, papers: [], tasks: [] };
  vi.mocked(projectClient.home).mockResolvedValue(home as never);
  vi.mocked(workspaceClient.getWorkspace).mockResolvedValue({
    id: "project",
    root: null,
  } as never);
  const { result } = renderHook(() =>
    useProjectSurfaceData("project", vi.fn()),
  );
  await waitFor(() => expect(result.current.data).toEqual(home));
  const updated = { ...home, tasks: [{ id: "automatic-copy" }] };
  vi.mocked(projectClient.home).mockResolvedValue(updated as never);
  act(() =>
    appEvents.emit("workspace-destination", {
      workspaceId: "project",
      tab: "edits",
    }),
  );
  await waitFor(() => expect(result.current.data).toEqual(updated));
  expect(projectClient.mutate).not.toHaveBeenCalled();
});

it("defers the project home until its pane shows and refreshes it once on return", async () => {
  vi.clearAllMocks();
  let visible = false;
  const home = { settings: { body: {} }, papers: [], tasks: [] };
  vi.mocked(projectClient.home).mockResolvedValue(home as never);
  vi.mocked(workspaceClient.getWorkspace).mockResolvedValue({
    id: "project",
    root: null,
  } as never);
  const { rerender } = renderHook(
    () => useProjectSurfaceData("project", vi.fn()),
    {
      wrapper: ({ children }: { children: ReactNode }) =>
        createElement(
          WorkspacePaneVisibility.Provider,
          { value: visible },
          children,
        ),
    },
  );
  expect(projectClient.home).not.toHaveBeenCalled();
  visible = true;
  rerender();
  await waitFor(() => expect(projectClient.home).toHaveBeenCalledTimes(1));
  visible = false;
  rerender();
  act(() =>
    appEvents.emit("workspace-destination", {
      workspaceId: "project",
      tab: "edits",
    }),
  );
  visible = true;
  rerender();
  await waitFor(() => expect(projectClient.home).toHaveBeenCalledTimes(2));
});

it("shows the result of an action, not a read that began before it", async () => {
  vi.clearAllMocks();
  const home = (status: string) => ({
    settings: { body: {} },
    papers: [],
    tasks: [{ id: "task", status }],
  });
  vi.mocked(projectClient.home).mockResolvedValue(home("open") as never);
  vi.mocked(workspaceClient.getWorkspace).mockResolvedValue({
    id: "project",
    root: null,
  } as never);
  const { result } = renderHook(() =>
    useProjectSurfaceData("project", vi.fn()),
  );
  await waitFor(() => expect(result.current.data).toEqual(home("open")));
  // Another reader's slow read is still in flight when the action runs.
  let finishEarlier!: (value: unknown) => void;
  vi.mocked(projectClient.home).mockReturnValueOnce(
    new Promise((resolve) => {
      finishEarlier = resolve;
    }) as never,
  );
  const earlier = readProjectHome("project");
  vi.mocked(projectClient.home).mockResolvedValue(home("done") as never);
  await act(() => result.current.run(async () => undefined));
  expect(result.current.data).toEqual(home("done"));
  await act(async () => {
    finishEarlier(home("open"));
    await earlier;
  });
  expect(result.current.data).toEqual(home("done"));
});
