import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { installBrowserKeyFilter } from "./browserKeys";

let uninstall = () => {};
beforeEach(() => {
  uninstall = installBrowserKeyFilter(window, true);
});
afterEach(() => uninstall());

const press = (init: KeyboardEventInit) => {
  const event = new KeyboardEvent("keydown", {
    bubbles: true,
    cancelable: true,
    ...init,
  });
  document.body.dispatchEvent(event);
  return event.defaultPrevented;
};

it("stops reload, print, downloads, and source on Windows and Linux", () => {
  expect(press({ key: "F5" })).toBe(true);
  expect(press({ key: "F5", ctrlKey: true })).toBe(true);
  expect(press({ key: "r", ctrlKey: true })).toBe(true);
  expect(press({ key: "R", ctrlKey: true, shiftKey: true })).toBe(true);
  expect(press({ key: "p", ctrlKey: true })).toBe(true);
  expect(press({ key: "j", ctrlKey: true })).toBe(true);
  expect(press({ key: "u", ctrlKey: true })).toBe(true);
  // A Russian layout names the letter it types; the webview uses the position.
  expect(press({ key: "к", code: "KeyR", ctrlKey: true })).toBe(true);
});

it("leaves typing, other shortcuts, and AltGr characters alone", () => {
  expect(press({ key: "r" })).toBe(false);
  expect(press({ key: "f", ctrlKey: true })).toBe(false);
  expect(press({ key: "c", ctrlKey: true })).toBe(false);
  expect(press({ key: "r", ctrlKey: true, altKey: true })).toBe(false);
});

it("runs after the app's own handlers, including ones added later", () => {
  const seen: boolean[] = [];
  const own = vi.fn((event: KeyboardEvent) => {
    seen.push(event.defaultPrevented);
  });
  window.addEventListener("keydown", own);
  expect(press({ key: "p", ctrlKey: true })).toBe(true);
  expect(press({ key: "p", ctrlKey: true })).toBe(true);
  window.removeEventListener("keydown", own);
  expect(seen).toEqual([false, false]);
});

it("does nothing on macOS and in development builds", () => {
  uninstall();
  uninstall = installBrowserKeyFilter(window, false);
  expect(press({ key: "F5" })).toBe(false);
});
