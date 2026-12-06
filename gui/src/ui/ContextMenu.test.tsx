import { fireEvent, render, screen } from "@testing-library/react";
import { expect, it } from "vitest";
import { ContextMenu, MenuItem, useContextMenu } from ".";

function Rows() {
  const menu = useContextMenu<string>();
  return (
    <>
      <div data-testid="plain" onContextMenu={menu.onContextMenu("plain")}>
        <button type="button" tabIndex={-1} aria-label="Hidden more" />
        <button type="button">Plain title</button>
      </div>
      <ul role="tree" aria-label="Files">
        <li
          role="treeitem"
          aria-selected={false}
          tabIndex={-1}
          onContextMenu={menu.onContextMenu("roving")}
        >
          Roving row
          <button type="button" tabIndex={-1} aria-label="Row more" />
        </li>
      </ul>
      <ContextMenu menu={menu} label={`Actions for ${menu.target}`}>
        <MenuItem onSelect={() => undefined}>Open</MenuItem>
      </ContextMenu>
    </>
  );
}

it("opens at the pointer and hands focus back to something the row can take", () => {
  render(<Rows />);
  expect(
    fireEvent.contextMenu(screen.getByTestId("plain"), {
      clientX: 40,
      clientY: 50,
    }),
  ).toBe(false);
  expect(screen.getByRole("menu", { name: "Actions for plain" })).toBeVisible();
  fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
  // The row itself takes no focus, so its first tab stop does.
  expect(screen.getByRole("button", { name: "Plain title" })).toHaveFocus();

  fireEvent.contextMenu(screen.getByRole("treeitem"));
  fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
  // A tree row with a roving tabindex takes focus even at -1.
  expect(screen.getByRole("treeitem")).toHaveFocus();
});

it("leaves text fields inside a row to the platform's menu", () => {
  function Row() {
    const menu = useContextMenu<string>();
    return (
      <div onContextMenu={menu.onContextMenu("row")}>
        <input aria-label="Name" />
        <ContextMenu menu={menu} label="Row actions">
          <MenuItem onSelect={() => undefined}>Open</MenuItem>
        </ContextMenu>
      </div>
    );
  }
  render(<Row />);
  expect(fireEvent.contextMenu(screen.getByRole("textbox"))).toBe(true);
  expect(screen.queryByRole("menu")).not.toBeInTheDocument();
});
