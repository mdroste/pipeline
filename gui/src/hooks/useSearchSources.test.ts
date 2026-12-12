import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import useSearchSources from "./useSearchSources";
const mocks = vi.hoisted(() => ({
  projects: vi.fn(),
  reviews: vi.fn(),
  tasks: vi.fn(),
  task: vi.fn(),
}));
vi.mock("../lib/workbench/workspaceClient", () => ({
  workspaceClient: { listWorkspaces: mocks.projects },
}));
vi.mock("../lib/reviewHistoryClient", () => ({
  reviewHistoryClient: { list: mocks.reviews },
}));
vi.mock("../lib/taskClient", () => ({
  taskClient: { list: mocks.tasks, get: mocks.task },
}));
beforeEach(() => {
  vi.clearAllMocks();
  mocks.projects.mockResolvedValue({ workspaces: [] });
  mocks.reviews.mockResolvedValue([]);
  mocks.tasks.mockResolvedValue([{ id: "t", name: "Citation check" }]);
  mocks.task.mockResolvedValue({ scope: { workspaceId: "p" } });
});
it("includes finished step automations, discloses pagination, and loads the next page", async () => {
  const rows = Array.from({ length: 53 }, (_, i) => ({
    id: String(i),
    name: `Automation ${i}`,
  }));
  mocks.tasks.mockImplementation((_view, _session, offset) =>
    Promise.resolve(rows.slice(offset, offset + 51)),
  );
  const { result } = renderHook(useSearchSources);
  await waitFor(() => expect(result.current.states.Automations).toBe("ready"));
  expect(mocks.tasks).toHaveBeenCalledWith("session", null, 0, true);
  expect(result.current.tasks).toHaveLength(50);
  expect(result.current.moreTasks).toBe(true);
  expect(result.current.tasks[0].projectId).toBe("p");
  act(() => result.current.loadMoreTasks());
  await waitFor(() => expect(result.current.tasks).toHaveLength(53));
  expect(new Set(result.current.tasks.map((task) => task.id)).size).toBe(53);
  expect(result.current.moreTasks).toBe(false);
  await waitFor(() => expect(result.current.tasks[52].projectId).toBe("p"));
  expect(result.current.tasks[0].projectId).toBe("p");
});
it("reads only the next automations when more are shown", async () => {
  const rows = Array.from({ length: 53 }, (_, i) => ({
    id: String(i),
    name: `Automation ${i}`,
  }));
  mocks.tasks.mockImplementation((_view, _session, offset) =>
    Promise.resolve(rows.slice(offset, offset + 51)),
  );
  const { result } = renderHook(useSearchSources);
  await waitFor(() => expect(result.current.states.Automations).toBe("ready"));
  await waitFor(() => expect(result.current.states.Reviews).toBe("ready"));
  const projects = result.current.projects;
  mocks.tasks.mockClear();
  mocks.task.mockClear();
  act(() => result.current.loadMoreTasks());
  await waitFor(() => expect(result.current.states.Automations).toBe("ready"));
  expect(result.current.tasks).toHaveLength(53);
  expect(mocks.tasks).toHaveBeenCalledTimes(1);
  expect(mocks.tasks).toHaveBeenCalledWith("session", null, 50, true);
  expect(mocks.task).toHaveBeenCalledTimes(3);
  expect(mocks.projects).toHaveBeenCalledTimes(1);
  expect(mocks.reviews).toHaveBeenCalledTimes(1);
  expect(result.current.projects).toBe(projects);
});
it("keeps names when project associations fail and retries the missing scope", async () => {
  mocks.task.mockRejectedValueOnce(new Error("unavailable"));
  const { result } = renderHook(useSearchSources);
  await waitFor(() => expect(result.current.states.Automations).toBe("ready"));
  expect(result.current.tasks[0].name).toBe("Citation check");
  expect(result.current.taskNotices[0]).toMatch(
    /project association unavailable/,
  );
  act(() => result.current.retry());
  await waitFor(() => expect(result.current.tasks[0].projectId).toBe("p"));
  expect(result.current.taskNotices).toEqual([]);
});

it("uses validated project associations without fetching complete runs", async () => {
  mocks.tasks.mockResolvedValue(
    Array.from({ length: 50 }, (_, i) => ({
      id: String(i),
      name: "Review",
      projectScope: { workspaceId: i ? "p" : null },
    })),
  );
  const { result } = renderHook(useSearchSources);
  await waitFor(() => expect(result.current.states.Automations).toBe("ready"));
  expect(mocks.task).not.toHaveBeenCalled();
  expect(result.current.tasks[0].projectId).toBeNull();
  expect(result.current.tasks[49].projectId).toBe("p");
});
