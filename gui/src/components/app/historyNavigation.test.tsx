import { fireEvent, render } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { router } from "../../lib/router";
import { historyStepForKey, useHistoryShortcuts } from "./historyNavigation";

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn().mockResolvedValue(() => {}),
}));

const key = (key: string, modifiers: Partial<KeyboardEvent> = {}) => ({
  key,
  metaKey: false,
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  ...modifiers,
});

it("reads ⌘[ and ⌘] on macOS and Alt+arrows elsewhere", () => {
  expect(historyStepForKey(key("[", { metaKey: true }), true)).toBe("back");
  expect(historyStepForKey(key("]", { metaKey: true }), true)).toBe("forward");
  expect(
    historyStepForKey(key("[", { metaKey: true, shiftKey: true }), true),
  ).toBeNull();
  expect(
    historyStepForKey(key("ArrowLeft", { altKey: true }), true),
  ).toBeNull();

  expect(historyStepForKey(key("ArrowLeft", { altKey: true }), false)).toBe(
    "back",
  );
  expect(historyStepForKey(key("ArrowRight", { altKey: true }), false)).toBe(
    "forward",
  );
  // AltGr arrives as Ctrl+Alt.
  expect(
    historyStepForKey(key("ArrowLeft", { altKey: true, ctrlKey: true }), false),
  ).toBeNull();
  expect(historyStepForKey(key("[", { metaKey: true }), false)).toBeNull();
});

function Shortcuts() {
  useHistoryShortcuts();
  return (
    <>
      <input aria-label="Draft" />
      <div contentEditable aria-label="Editor" />
    </>
  );
}

let back: ReturnType<typeof vi.spyOn>;
let forward: ReturnType<typeof vi.spyOn>;
beforeEach(() => {
  back = vi.spyOn(router, "back").mockImplementation(() => {});
  forward = vi.spyOn(router, "forward").mockImplementation(() => {});
});
afterEach(() => vi.restoreAllMocks());

it("steps from the keyboard and the mouse's side buttons", () => {
  render(<Shortcuts />);
  const press = fireEvent.keyDown(document.body, {
    key: "ArrowLeft",
    altKey: true,
  });
  expect(press).toBe(false);
  expect(back).toHaveBeenCalledOnce();
  fireEvent.keyDown(document.body, { key: "ArrowRight", altKey: true });
  expect(forward).toHaveBeenCalledOnce();

  fireEvent.mouseDown(document.body, { button: 3 });
  expect(back).toHaveBeenCalledOnce();
  expect(fireEvent.mouseUp(document.body, { button: 3 })).toBe(false);
  expect(back).toHaveBeenCalledTimes(2);
  fireEvent.mouseUp(document.body, { button: 4 });
  expect(forward).toHaveBeenCalledTimes(2);
  fireEvent.mouseUp(document.body, { button: 1 });
  expect(back).toHaveBeenCalledTimes(2);
});

it("leaves the keys to text fields, editors that use them, and open dialogs", () => {
  const view = render(<Shortcuts />);
  // Taken without stepping, so the menu does not step from a text field.
  expect(
    fireEvent.keyDown(view.getByLabelText("Draft"), {
      key: "ArrowLeft",
      altKey: true,
    }),
  ).toBe(false);
  fireEvent.keyDown(view.getByLabelText("Editor"), {
    key: "ArrowLeft",
    altKey: true,
  });
  expect(back).not.toHaveBeenCalled();

  // An editor that handled the key, such as CodeMirror, keeps it.
  const handled = (event: KeyboardEvent) => event.preventDefault();
  document.body.addEventListener("keydown", handled);
  fireEvent.keyDown(document.body, { key: "ArrowLeft", altKey: true });
  document.body.removeEventListener("keydown", handled);
  expect(back).not.toHaveBeenCalled();

  const dialog = document.createElement("div");
  dialog.setAttribute("aria-modal", "true");
  document.body.append(dialog);
  fireEvent.keyDown(document.body, { key: "ArrowLeft", altKey: true });
  fireEvent.mouseUp(document.body, { button: 3 });
  dialog.remove();
  expect(back).not.toHaveBeenCalled();
});
