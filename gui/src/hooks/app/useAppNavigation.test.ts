import { act, renderHook } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { loadDeskLayout } from "../../lib/deskLayout";
import { router } from "../../lib/router";
import type { ArtifactSelectionTarget } from "../../lib/artifactTypes";
import { useAppNavigation, useAppRouteCommits } from "./useAppNavigation";

const confirmDialog = vi.hoisted(() => vi.fn());
const createSession = vi.hoisted(() => vi.fn());
vi.mock("../../components/DialogService", () => ({ confirmDialog }));
vi.mock("../../lib/workbench/conversationClient", () => ({
  conversationClient: { createSession },
}));
const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

const pageTwelve: ArtifactSelectionTarget = { page: 12 };

function renderNavigation() {
  // What a history destination would receive on each render.
  const seen: { route: string; source: ArtifactSelectionTarget | null }[] = [];
  const hook = renderHook(() => {
    const navigation = useAppNavigation();
    useAppRouteCommits(navigation, vi.fn().mockResolvedValue(null), vi.fn());
    seen.push({
      route: `${navigation.page}:${navigation.historyRunId ?? ""}`,
      source: navigation.historySourceSelection,
    });
    return navigation;
  });
  return { ...hook, seen };
}

beforeEach(() => {
  localStorage.clear();
  confirmDialog.mockReset();
  createSession.mockReset();
  createSession.mockResolvedValue({ record: { id: "created" } });
});

it("opens a saved run on its cited source from the first render", async () => {
  const { result, seen } = renderNavigation();
  await act(() => router.navigate({ page: "projects" }));

  await act(() => result.current.openHistoryRun("run-a", pageTwelve));
  expect(router.route).toEqual({ page: "history", runId: "run-a" });
  expect(result.current.historySourceSelection).toEqual(pageTwelve);
  // The report never renders without the source first.
  const runRenders = seen.filter((entry) => entry.route === "history:run-a");
  expect(runRenders.length).toBeGreaterThan(0);
  expect(runRenders.every((entry) => entry.source === pageTwelve)).toBe(true);

  // Another run, opened without a source, does not inherit this one.
  await act(() => router.navigate({ page: "history", runId: "run-b" }));
  expect(result.current.historySourceSelection).toBeNull();

  // Leaving History ends the visit; reopening the run plainly has no source.
  await act(() => router.navigate({ page: "projects" }));
  await act(() => router.navigate({ page: "history", runId: "run-a" }));
  expect(result.current.historySourceSelection).toBeNull();
});

it("carries project origin into a saved review", async () => {
  const { result } = renderNavigation();
  await act(() =>
    router.navigate({
      page: "workspace",
      projectId: "trade",
      surface: "project",
      destination: "reviews",
    }),
  );
  await act(() => result.current.openHistoryRun("run-a", null));
  expect(router.route).toEqual({
    page: "history",
    runId: "run-a",
    projectId: "trade",
  });
});

it("restores the earlier source when leaving the current page is declined", async () => {
  const { result } = renderNavigation();
  await act(() => router.navigate({ page: "tasks" }));
  act(() => result.current.setTasksDirty(true));
  confirmDialog.mockResolvedValue(false);

  await act(() => result.current.openHistoryRun("run-a", pageTwelve));
  expect(router.route).toEqual({ page: "tasks" });

  // A later plain open of the same run must not pick up the declined source.
  confirmDialog.mockResolvedValue(true);
  await act(() => router.navigate({ page: "history", runId: "run-a" }));
  expect(result.current.historySourceSelection).toBeNull();
});

it("forgets a workflow’s recovery copy when its edits are discarded on leaving", async () => {
  localStorage.setItem("pipeline.workflowDraft.grant", "{}");
  // New review uses another workflow, whose own copy stays.
  localStorage.setItem("pipeline.workflowDraft.paper", "{}");
  invoke.mockResolvedValue("paper");
  const { result } = renderNavigation();
  await act(() => router.navigate({ page: "pipeline" }));
  act(() => result.current.setWorkflowDirty(true, "grant"));

  confirmDialog.mockResolvedValueOnce(false);
  await act(() => router.navigate({ page: "main" }));
  expect(router.route.page).toBe("pipeline");
  expect(localStorage.getItem("pipeline.workflowDraft.grant")).toBe("{}");

  confirmDialog.mockResolvedValueOnce(true);
  await act(() => router.navigate({ page: "main" }));
  expect(router.route.page).toBe("main");
  expect(localStorage.getItem("pipeline.workflowDraft.grant")).toBeNull();
  expect(localStorage.getItem("pipeline.workflowDraft.paper")).toBe("{}");
});

it("creates no conversation when leaving unsaved work is declined", async () => {
  const { result } = renderNavigation();
  await act(() => router.navigate({ page: "tasks" }));
  act(() => result.current.setTasksDirty(true));
  confirmDialog.mockResolvedValue(false);

  await act(() => result.current.startConversation());
  expect(createSession).not.toHaveBeenCalled();
  expect(router.route).toEqual({ page: "tasks" });
});

it("asks once and opens the new conversation when leaving is accepted", async () => {
  const { result } = renderNavigation();
  await act(() => router.navigate({ page: "tasks" }));
  act(() => result.current.setTasksDirty(true));
  confirmDialog.mockResolvedValue(true);

  await act(() => result.current.startConversation());
  expect(confirmDialog).toHaveBeenCalledOnce();
  expect(router.route).toEqual({
    page: "workspace",
    sessionId: "created",
    surface: "chat",
  });
});

it("coalesces repeated new chat activations while creation is pending", async () => {
  const { result } = renderNavigation();
  await act(() => router.navigate({ page: "project-index" }));
  let complete: () => void = () => {};
  createSession.mockImplementation(
    () =>
      new Promise((resolve) => {
        complete = () => resolve({ record: { id: "one" } });
      }),
  );
  const first = result.current.startConversation();
  const second = result.current.startConversation();
  expect(first).toBe(second);
  await vi.waitFor(() => expect(createSession).toHaveBeenCalledOnce());
  await act(async () => {
    complete();
    await first;
  });
  expect(router.route).toMatchObject({ sessionId: "one" });
});

it("keeps the saved tab for a conversation and opens Overview on a project click", async () => {
  const { result } = renderNavigation();
  localStorage.setItem(
    "pipeline.desk.project",
    JSON.stringify({ tab: "reviews", object: null }),
  );
  await act(() =>
    router.navigate({
      page: "workspace",
      projectId: "project",
      sessionId: "conversation",
      surface: "chat",
    }),
  );
  expect(loadDeskLayout("project").tab).toBe("reviews");

  await act(() => result.current.openWorkspaceProject("project"));
  expect(router.route).toMatchObject({
    surface: "project",
    destination: "overview",
  });
  expect(loadDeskLayout("project").tab).toBe("overview");
});

it("leaves Automations without asking while its draft is saved, and never claims to discard it", async () => {
  const { result } = renderNavigation();
  await act(() => router.navigate({ page: "tasks" }));
  await act(() => router.navigate({ page: "home" }));
  expect(confirmDialog).not.toHaveBeenCalled();

  await act(() => router.navigate({ page: "tasks" }));
  act(() => result.current.setTasksDirty(true));
  confirmDialog.mockResolvedValue(true);
  await act(() => router.navigate({ page: "home" }));
  expect(confirmDialog).toHaveBeenCalledExactlyOnceWith(
    "Your changes to this automation haven’t been saved.",
    expect.objectContaining({ confirmLabel: "Leave without saving" }),
  );
  expect(router.route).toEqual({ page: "home" });
});

it("checks readiness on leaving Settings only after the window was left during the visit", async () => {
  const checkDependencies = vi.fn().mockResolvedValue(null);
  renderHook(() => {
    const navigation = useAppNavigation();
    useAppRouteCommits(navigation, checkDependencies, vi.fn());
    return navigation;
  });
  await act(() => router.navigate({ page: "projects" }));
  // Browsing Settings, or changing a setting (which checks on its own).
  await act(() => router.navigate({ page: "settings" }));
  await act(() => router.navigate({ page: "projects" }));
  expect(checkDependencies).not.toHaveBeenCalled();
  // Another app had focus, so a tool may have been set up there.
  await act(() => router.navigate({ page: "settings" }));
  act(() => void window.dispatchEvent(new Event("blur")));
  await act(() => router.navigate({ page: "projects" }));
  expect(checkDependencies).toHaveBeenCalledOnce();
  // Leaving the window elsewhere does not count toward the next visit.
  act(() => void window.dispatchEvent(new Event("blur")));
  await act(() => router.navigate({ page: "settings" }));
  await act(() => router.navigate({ page: "projects" }));
  expect(checkDependencies).toHaveBeenCalledOnce();
});

it("asks before leaving a Dashboard layout that isn’t saved", async () => {
  const { result } = renderNavigation();
  await act(() => router.navigate({ page: "dashboard" }));
  act(() => result.current.setDashboardDirty(true));
  confirmDialog.mockResolvedValueOnce(false);
  await act(() => router.navigate({ page: "home" }));
  expect(router.route.page).toBe("dashboard");
  expect(confirmDialog).toHaveBeenCalledWith(
    expect.stringContaining("Dashboard layout"),
    expect.objectContaining({ title: "Discard unsaved changes?" }),
  );
  confirmDialog.mockResolvedValueOnce(true);
  await act(() => router.navigate({ page: "home" }));
  expect(router.route.page).toBe("home");
});

it("opens Home when the browser refuses to read its storage", () => {
  const refuse = vi.spyOn(localStorage, "getItem").mockImplementation(() => {
    throw new DOMException("Storage unavailable", "SecurityError");
  });
  try {
    const { result } = renderHook(() => useAppNavigation());
    expect(result.current.page).toBe("home");
    expect(result.current.workspaceEntry.surface).toBe("project");
  } finally {
    refuse.mockRestore();
  }
});
