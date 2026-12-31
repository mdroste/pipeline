import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import DeletedProjects from "./DeletedProjects";

const listWorkspaces = vi.hoisted(() => vi.fn());
vi.mock("../lib/workbench/workspaceClient", () => ({
  workspaceClient: { listWorkspaces },
}));
vi.mock("./projectActions", () => ({ restoreProject: vi.fn() }));

beforeEach(() => listWorkspaces.mockReset());
afterEach(cleanup);

it("names a failed load of the projects in Trash and retries it", async () => {
  listWorkspaces
    .mockRejectedValueOnce(new Error("Store unavailable"))
    .mockResolvedValue({
      workspaces: [
        { id: "old", name: "Old paper", root: null, archivedAt: "2026-12-01" },
      ],
    });
  const user = userEvent.setup();
  render(<DeletedProjects />);
  expect(listWorkspaces).not.toHaveBeenCalled();
  await user.click(screen.getByText("Trash"));
  const alert = await screen.findByRole("alert");
  expect(alert).toHaveTextContent("Couldn’t load the projects in Trash.");
  expect(alert).toHaveTextContent("Store unavailable");
  await user.click(screen.getByRole("button", { name: "Retry" }));
  expect(
    await screen.findByRole("button", { name: "Restore Old paper" }),
  ).toBeEnabled();
  expect(screen.queryByRole("alert")).toBeNull();
});
