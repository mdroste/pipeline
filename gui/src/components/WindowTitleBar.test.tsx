import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";
import WindowTitleBar from "./WindowTitleBar";

it("holds only the sidebar toggle, with no Back or Forward buttons", async () => {
  const user = userEvent.setup();
  const toggle = vi.fn();
  render(
    <WindowTitleBar isMac={false} collapsed={false} onToggleSidebar={toggle} />,
  );
  const strip = screen.getByTestId("window-title-bar");
  expect(within(strip).getAllByRole("button")).toHaveLength(1);
  expect(
    within(strip).queryByRole("button", { name: "Back" }),
  ).not.toBeInTheDocument();
  expect(
    within(strip).queryByRole("button", { name: "Forward" }),
  ).not.toBeInTheDocument();
  await user.click(
    within(strip).getByRole("button", { name: "Collapse sidebar" }),
  );
  expect(toggle).toHaveBeenCalledOnce();
});

it("shows where the window is, and the app's name on Windows", () => {
  const { rerender } = render(
    <WindowTitleBar
      isMac={false}
      collapsed={false}
      onToggleSidebar={vi.fn()}
      location={["Thesis draft", "Files"]}
    />,
  );
  const location = screen.getByTestId("window-location");
  expect(location).toHaveTextContent("Location: Thesis draft, Files");
  expect(location).not.toHaveTextContent("Pipeline");
  rerender(
    <WindowTitleBar
      isMac={false}
      isWindows
      collapsed={false}
      onToggleSidebar={vi.fn()}
      location={["Settings"]}
    />,
  );
  expect(screen.getByTestId("window-location")).toHaveTextContent(
    /^Pipeline.*Settings$/,
  );
  // The location is text, never a button.
  expect(
    within(screen.getByTestId("window-title-bar")).getAllByRole("button"),
  ).toHaveLength(1);
});

it("names the sidebar shortcut in the toggle's tooltip", async () => {
  const user = userEvent.setup();
  render(<WindowTitleBar isMac={false} collapsed onToggleSidebar={vi.fn()} />);
  await user.hover(screen.getByRole("button", { name: "Expand sidebar" }));
  expect(await screen.findByRole("tooltip")).toHaveTextContent(
    "Expand sidebar (Ctrl+Alt+S)",
  );
});
