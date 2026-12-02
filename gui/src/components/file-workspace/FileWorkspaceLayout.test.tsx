import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import FileWorkspaceLayout from "./FileWorkspaceLayout";

beforeEach(() => localStorage.clear());
const layout = (compact = false, onClose = vi.fn()) => (
  <FileWorkspaceLayout
    id="test"
    open
    compact={compact}
    onClose={onClose}
    browser={<input aria-label="Find file" />}
  >
    <p>Editor</p>
  </FileWorkspaceLayout>
);

it("resizes the explorer with the keyboard and remembers its width", () => {
  const first = render(layout());
  const separator = screen.getByRole("separator", { name: "Resize file list" });
  expect(separator).toHaveAttribute("aria-valuenow", "220");
  fireEvent.keyDown(separator, { key: "ArrowRight" });
  expect(separator).toHaveAttribute("aria-valuenow", "228");
  expect(localStorage.getItem("pipeline.files.explorerWidth.test")).toBe("228");
  first.unmount();
  render(layout());
  expect(
    screen.getByRole("separator", { name: "Resize file list" }),
  ).toHaveAttribute("aria-valuenow", "228");
});

it("dismisses the narrow explorer with Escape without unmounting the editor", () => {
  const onClose = vi.fn();
  render(layout(true, onClose));
  fireEvent.keyDown(screen.getByRole("textbox", { name: "Find file" }), {
    key: "Escape",
  });
  expect(onClose).toHaveBeenCalledOnce();
  expect(screen.getByText("Editor")).toBeVisible();
  expect(screen.queryByRole("separator")).not.toBeInTheDocument();
});
