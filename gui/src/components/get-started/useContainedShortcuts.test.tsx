import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import useContainedShortcuts from "./useContainedShortcuts";

const liveShortcut = vi.fn();

beforeEach(() => {
  liveShortcut.mockClear();
  window.addEventListener("keydown", liveShortcut);
});

afterEach(() => {
  window.removeEventListener("keydown", liveShortcut);
  cleanup();
});

function Tour() {
  useContainedShortcuts();
  return (
    <div>
      <p>Highlighted report text</p>
      <textarea aria-label="Note" />
    </div>
  );
}

it("lets copy and select all act on highlighted text without reaching the live app", () => {
  render(<Tour />);
  const text = screen.getByText("Highlighted report text");
  for (const init of [
    { key: "c", code: "KeyC", ctrlKey: true },
    { key: "c", code: "KeyC", metaKey: true },
    { key: "a", code: "KeyA", ctrlKey: true },
    // Ctrl+С on a Russian layout still copies.
    { key: "с", code: "KeyC", ctrlKey: true },
  ])
    expect(fireEvent.keyDown(text, init)).toBe(true);
  expect(liveShortcut).not.toHaveBeenCalled();
});

it("leaves cut, copy, paste, undo and redo to a field on any layout", () => {
  render(<Tour />);
  const note = screen.getByRole("textbox", { name: "Note" });
  for (const init of [
    { key: "v", code: "KeyV", ctrlKey: true },
    { key: "v", code: "KeyV", metaKey: true },
    { key: "x", code: "KeyX", ctrlKey: true },
    { key: "z", code: "KeyZ", ctrlKey: true },
    { key: "Z", code: "KeyZ", ctrlKey: true, shiftKey: true },
    // Ctrl+М on a Russian layout is the paste key.
    { key: "м", code: "KeyV", ctrlKey: true },
  ])
    expect(fireEvent.keyDown(note, init)).toBe(true);
  expect(liveShortcut).toHaveBeenCalledTimes(6);
});

it("keeps every other shortcut from the live app and the webview", () => {
  const { unmount } = render(<Tour />);
  const text = screen.getByText("Highlighted report text");
  const note = screen.getByRole("textbox", { name: "Note" });
  for (const init of [
    { key: "k", code: "KeyK", ctrlKey: true },
    { key: "s", code: "KeyS", metaKey: true },
    { key: "f", code: "KeyF", ctrlKey: true },
    { key: "z", code: "KeyZ", ctrlKey: true },
  ])
    expect(fireEvent.keyDown(text, init)).toBe(false);
  expect(
    fireEvent.keyDown(note, { key: "p", code: "KeyP", ctrlKey: true }),
  ).toBe(false);
  expect(liveShortcut).not.toHaveBeenCalled();
  unmount();
  expect(fireEvent.keyDown(document, { key: "k", ctrlKey: true })).toBe(true);
  expect(liveShortcut).toHaveBeenCalledOnce();
});
