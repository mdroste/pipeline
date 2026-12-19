import { fireEvent, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import ProjectShortcuts from "./ProjectShortcuts";
import type { WorkspaceRailReport } from "./navRailSlot";
import { workspaceSections } from "../../lib/workspaceNavigation";

it("opens project sections directly and treats both Changes routes as selected", () => {
  const workspace = {
    projectId: "ws",
    projectName: "Study",
    destination: "version-control",
    openView: vi.fn(),
  } as unknown as WorkspaceRailReport;
  const view = render(<ProjectShortcuts workspace={workspace} />);
  expect(screen.getByRole("button", { name: "Changes" })).toHaveAttribute(
    "aria-current",
    "page",
  );
  fireEvent.click(screen.getByRole("button", { name: "Files" }));
  expect(workspace.openView).toHaveBeenCalledWith("files");
  view.rerender(
    <ProjectShortcuts workspace={{ ...workspace, disabled: true }} />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Notes" }));
  expect(workspace.openView).toHaveBeenCalledTimes(1);
});

it("lists the sidebar's sections in its order, names and icons", () => {
  const workspace = {
    projectId: "ws",
    projectName: "Study",
    destination: "overview",
    openView: vi.fn(),
  } as unknown as WorkspaceRailReport;
  render(<ProjectShortcuts workspace={workspace} />);
  const group = screen.getByRole("group", { name: "Project sections" });
  expect(
    Array.from(group.querySelectorAll("button")).map(
      (button) => button.getAttribute("aria-label") ?? button.textContent,
    ),
  ).toEqual(workspaceSections.map((section) => section.label));
  expect(screen.getByRole("button", { name: "Overview" })).toHaveAttribute(
    "aria-current",
    "page",
  );
  fireEvent.click(screen.getByRole("button", { name: "Reviews" }));
  expect(workspace.openView).toHaveBeenCalledWith("reviews");
});
