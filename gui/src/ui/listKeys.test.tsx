import { fireEvent, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { moveFocusInList } from "./listKeys";
function list() {
  render(
    <div
      role="menu"
      onKeyDown={(e) => moveFocusInList(e, '[role="menuitem"]', true)}
    >
      <button role="menuitem">Alpha</button>
      <button role="menuitem" disabled>
        Beta unavailable
      </button>
      <button role="menuitem">Bravo</button>
      <button role="menuitem">Brook</button>
      <button role="menuitem">Charlie</button>
      <input aria-label="Find" />
    </div>,
  );
  const menu = screen.getByRole("menu");
  screen.getByRole("menuitem", { name: "Alpha" }).focus();
  return (key: string, init = {}) =>
    fireEvent.keyDown(document.activeElement ?? menu, { key, ...init });
}
it("buffers a word, cycles repeated letters and skips disabled items", () => {
  const key = list();
  key("b");
  expect(screen.getByRole("menuitem", { name: "Bravo" })).toHaveFocus();
  key("r");
  key("o");
  expect(screen.getByRole("menuitem", { name: "Brook" })).toHaveFocus();
  key("Home");
  key("b");
  key("b");
  expect(screen.getByRole("menuitem", { name: "Brook" })).toHaveFocus();
  key("b");
  expect(screen.getByRole("menuitem", { name: "Bravo" })).toHaveFocus();
});
it("starts a fresh prefix after a pause and ignores composition, shortcuts and text fields", () => {
  vi.useFakeTimers();
  try {
    const key = list();
    key("b");
    vi.advanceTimersByTime(700);
    key("c");
    expect(screen.getByRole("menuitem", { name: "Charlie" })).toHaveFocus();
    key("a", { isComposing: true });
    key("a", { keyCode: 229 });
    key("a", { ctrlKey: true });
    expect(screen.getByRole("menuitem", { name: "Charlie" })).toHaveFocus();
    const input = screen.getByRole("textbox");
    input.focus();
    key("ArrowDown");
    key("b");
    expect(input).toHaveFocus();
  } finally {
    vi.useRealTimers();
  }
});
