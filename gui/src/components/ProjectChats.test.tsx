import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { expect, it, vi } from "vitest";
import ProjectChats from "./ProjectChats";

vi.mock("../lib/workbench/conversationClient", () => ({
  conversationClient: {},
}));

it("offers a conversation's commands on right-click and in its row's menu", async () => {
  const onOpen = vi.fn(async () => undefined);
  const onOpenProject = vi.fn(async () => undefined);
  render(
    <ProjectChats
      conversations={[
        {
          session: {
            id: "s1",
            workspaceId: "p1",
            title: "Referee replies",
            archivedAt: null,
            updatedAt: "2026-12-01T10:00:00Z",
          },
          projectName: "Minimum wage",
        },
      ]}
      projects={[]}
      loading={false}
      error={null}
      search=""
      filter="all"
      onFilter={vi.fn()}
      onOpen={onOpen}
      onOpenProject={onOpenProject}
    />,
  );
  const row = screen.getByRole("button", { name: "Referee replies" });
  expect(fireEvent.contextMenu(row)).toBe(false);
  expect(
    within(screen.getByRole("menu"))
      .getAllByRole("menuitem")
      .map((item) => item.querySelector("span > span")?.textContent),
  ).toEqual(["Open", "Open project", "Change project…"]);
  fireEvent.click(screen.getByRole("menuitem", { name: "Open project" }));
  await waitFor(() => expect(onOpenProject).toHaveBeenCalledWith("p1"));
  fireEvent.contextMenu(row);
  fireEvent.click(screen.getByRole("menuitem", { name: "Open" }));
  await waitFor(() => expect(onOpen).toHaveBeenCalledWith("s1"));
  const more = screen.getByRole("button", {
    name: "Actions for Referee replies",
  });
  await waitFor(() => expect(more).toBeEnabled());
  fireEvent.click(more);
  expect(
    within(screen.getByRole("menu"))
      .getAllByRole("menuitem")
      .map((item) => item.querySelector("span > span")?.textContent),
  ).toEqual(["Open", "Open project", "Change project…"]);
  fireEvent.click(screen.getByRole("menuitem", { name: "Change project…" }));
  expect(
    screen.getByRole("dialog", { name: "Move “Referee replies”" }),
  ).toBeVisible();
});
