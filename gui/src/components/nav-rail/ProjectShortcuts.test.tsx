import { fireEvent, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import ProjectShortcuts from "./ProjectShortcuts";
import type { WorkspaceRailReport } from "./navRailSlot";

it("opens project tools directly and treats both Changes routes as selected", () => {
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
