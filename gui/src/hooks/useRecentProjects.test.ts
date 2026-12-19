import { act, renderHook, waitFor } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import type { AppPage } from "../components/NavRail";
import { workspaceClient } from "../lib/workbench/workspaceClient";
import useRecentProjects from "./useRecentProjects";

const project = {
  id: "trade",
  name: "Trade estimates",
  updatedAt: "2026-12-10",
  archivedAt: null,
  createdAt: "2026-12-01",
  revision: 1,
  settingsRevision: 0,
  missingRootAt: null,
  root: null,
  rootIdentity: null,
};

afterEach(() => {
  vi.restoreAllMocks();
});

it("finishes the first load when the page changes before it resolves", async () => {
  let resolve!: (value: {
    sequence: number;
    workspaces: (typeof project)[];
  }) => void;
  const list = vi.spyOn(workspaceClient, "listWorkspaces").mockReturnValue(
    new Promise((done) => {
      resolve = done;
    }),
  );
  const { result, rerender } = renderHook(
    ({ page }: { page: AppPage }) => useRecentProjects(page),
    { initialProps: { page: "home" } },
  );
  await waitFor(() => expect(list).toHaveBeenCalledOnce());
  rerender({ page: "dashboard" });
  await act(async () => {
    resolve({ sequence: 1, workspaces: [project] });
  });

  await waitFor(() => expect(result.current.projectsLoading).toBe(false));
  expect(result.current.recentProjects.map((p) => p.name)).toEqual([
    "Trade estimates",
  ]);
  expect(result.current.projectsError).toBe(false);
  expect(list).toHaveBeenCalledOnce();
});

it("loads again on a later page after a failed first load", async () => {
  const list = vi
    .spyOn(workspaceClient, "listWorkspaces")
    .mockRejectedValueOnce(new Error("offline"))
    .mockResolvedValue({ sequence: 1, workspaces: [project] });
  const { result, rerender } = renderHook(
    ({ page }: { page: AppPage }) => useRecentProjects(page),
    { initialProps: { page: "dashboard" } },
  );
  await waitFor(() => expect(result.current.projectsError).toBe(true));
  rerender({ page: "settings" });

  await waitFor(() =>
    expect(result.current.recentProjects.map((p) => p.name)).toEqual([
      "Trade estimates",
    ]),
  );
  expect(result.current.projectsError).toBe(false);
  expect(result.current.projectsLoading).toBe(false);
  expect(list).toHaveBeenCalledTimes(2);
});

it("does not reload on other pages once the list has loaded", async () => {
  const list = vi
    .spyOn(workspaceClient, "listWorkspaces")
    .mockResolvedValue({ sequence: 1, workspaces: [project] });
  const { result, rerender } = renderHook(
    ({ page }: { page: AppPage }) => useRecentProjects(page),
    { initialProps: { page: "dashboard" } },
  );
  await waitFor(() => expect(result.current.projectsLoading).toBe(false));
  rerender({ page: "settings" });
  rerender({ page: "tasks" });
  expect(list).toHaveBeenCalledOnce();
});
