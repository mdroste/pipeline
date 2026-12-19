import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import ProjectLocation, { switcherProjects } from "./ProjectLocation";
import { router } from "../lib/router";
const list = vi.hoisted(() => vi.fn());
vi.mock("../lib/workbench/workspaceClient", () => ({
  workspaceClient: { listWorkspaces: list },
}));
beforeEach(() => {
  router.init({ page: "workspace", projectId: "a" });
  router.setGuard(null);
  list.mockReset().mockResolvedValue({
    workspaces: [
      { id: "a", name: "Trade" },
      { id: "b", name: "Wages" },
    ],
  });
});
it("switches from the persistent desk context through the navigation guard", async () => {
  const guard = vi.fn().mockResolvedValue(false);
  router.setGuard(guard);
  const user = userEvent.setup();
  render(<ProjectLocation projectId="a" name="Trade" disabled={false} />);
  await user.click(
    screen.getByRole("button", { name: "Switch project: Trade" }),
  );
  expect(
    await screen.findByRole("menuitemradio", { name: "Trade" }),
  ).toHaveAttribute("aria-checked", "true");
  await user.click(screen.getByRole("menuitemradio", { name: "Wages" }));
  expect(guard).toHaveBeenCalledWith({
    page: "workspace",
    projectId: "b",
    surface: "project",
    destination: "overview",
  });
  expect(router.route).toEqual({ page: "workspace", projectId: "a" });
  expect(
    screen.getByRole("button", { name: "Switch project: Trade" }),
  ).toHaveFocus();
  router.setGuard(null);
});
it("keeps navigation available when loading the project list fails", async () => {
  list.mockRejectedValueOnce(new Error("offline"));
  const user = userEvent.setup();
  render(<ProjectLocation projectId="a" name="Trade" disabled={false} />);
  await user.click(
    screen.getByRole("button", { name: "Switch project: Trade" }),
  );
  await user.click(await screen.findByRole("menuitem", { name: "Retry" }));
  expect(
    await screen.findByRole("menuitemradio", { name: "Wages" }),
  ).toBeVisible();
  await user.keyboard("{Escape}");
  await waitFor(() =>
    expect(screen.queryByRole("menu")).not.toBeInTheDocument(),
  );
  expect(
    screen.getByRole("button", { name: "Switch project: Trade" }),
  ).toHaveFocus();
});

it("lists pinned projects first, then the most recent, with search past eight", async () => {
  const workspaces = Array.from({ length: 11 }, (_, index) => ({
    id: `p${index}`,
    name: `Project ${index}`,
    archivedAt: null,
    updatedAt: `2026-12-${String(index + 1).padStart(2, "0")}T00:00:00Z`,
  }));
  list.mockResolvedValue({ workspaces });
  localStorage.setItem("pipeline.projects.pinned", JSON.stringify(["p1"]));
  const user = userEvent.setup();
  render(<ProjectLocation projectId="p0" name="Project 0" disabled={false} />);
  await user.click(
    screen.getByRole("button", { name: "Switch project: Project 0" }),
  );
  const search = await screen.findByRole("searchbox", {
    name: "Search projects",
  });
  const names = () =>
    screen.getAllByRole("menuitemradio").map((item) => item.textContent);
  // Pinned first; then the eight most recent; the open project stays listed.
  expect(names()).toEqual([
    "Project 1",
    "Project 10",
    "Project 9",
    "Project 8",
    "Project 7",
    "Project 6",
    "Project 5",
    "Project 4",
    "Project 3",
    "Project 0",
  ]);
  expect(screen.getByText("Pinned")).toBeVisible();
  expect(
    screen.queryByRole("menuitem", { name: "Project overview" }),
  ).toBeNull();
  await user.type(search, "2");
  expect(names()).toEqual(["Project 2"]);
  await user.clear(search);
  await user.type(search, "zz");
  expect(screen.getByText("No matches.")).toBeVisible();
  expect(screen.getByRole("menuitem", { name: "New project…" })).toBeVisible();
  expect(screen.getByRole("menuitem", { name: "All projects" })).toBeVisible();
  expect(
    screen.getByRole("menuitem", { name: "Project settings" }),
  ).toBeVisible();
  localStorage.removeItem("pipeline.projects.pinned");
});

it("orders the switcher without a search field for a few projects", () => {
  const projects = [
    { id: "a", name: "A", archivedAt: null, updatedAt: "2026-01-01" },
    { id: "b", name: "B", archivedAt: null, updatedAt: "2026-03-01" },
    { id: "c", name: "C", archivedAt: "2026-04-01", updatedAt: "2026-04-01" },
  ] as unknown as Parameters<typeof switcherProjects>[0];
  expect(switcherProjects(projects, ["a"], "b", "")).toEqual({
    pinned: [projects[0]],
    recent: [projects[1]],
  });
});
