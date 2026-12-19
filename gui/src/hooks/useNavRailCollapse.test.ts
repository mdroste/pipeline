import { act, renderHook } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { saveNavRailMode, setSessionFold } from "../lib/navRailPreferences";
import useNavRailCollapse from "./useNavRailCollapse";

const { invoke, menuListeners } = vi.hoisted(() => ({
  invoke: vi.fn(() => Promise.resolve()),
  menuListeners: new Set<() => void>(),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: (event: string, listener: () => void) => {
    expect(event).toBe("menu:toggle-sidebar");
    menuListeners.add(listener);
    return Promise.resolve(() => menuListeners.delete(listener));
  },
}));
vi.mock("../lib/platform", () => ({ isMac: true }));

const chooseMenuItem = () =>
  act(() => menuListeners.forEach((listener) => listener()));

let narrow = false;
const listeners = new Set<() => void>();
const resize = (next: boolean) => {
  narrow = next;
  act(() => listeners.forEach((listener) => listener()));
};

beforeEach(() => {
  localStorage.clear();
  setSessionFold(null);
  narrow = false;
  listeners.clear();
  invoke.mockClear();
  vi.stubGlobal("matchMedia", () => ({
    get matches() {
      return narrow;
    },
    addEventListener: (_: string, listener: () => void) =>
      listeners.add(listener),
    removeEventListener: (_: string, listener: () => void) =>
      listeners.delete(listener),
  }));
});

it("follows the window width until the researcher chooses", () => {
  const { result } = renderHook(() => useNavRailCollapse());
  expect(result.current.collapsed).toBe(false);
  resize(true);
  expect(result.current.collapsed).toBe(true);
  resize(false);
  expect(result.current.collapsed).toBe(false);
});

it("folds Automatic for now, until the window crosses the breakpoint", () => {
  const { result } = renderHook(() => useNavRailCollapse());
  act(() => result.current.toggle());
  expect(result.current.collapsed).toBe(true);
  expect(localStorage.getItem("pipeline.ui.navRailMode")).toBeNull();
  resize(true);
  expect(result.current.collapsed).toBe(true);
  act(() => result.current.toggle());
  expect(result.current.collapsed).toBe(false);
  // Widening the window hands the sidebar back to Automatic.
  resize(false);
  expect(result.current.collapsed).toBe(false);
  resize(true);
  expect(result.current.collapsed).toBe(true);
  expect(localStorage.getItem("pipeline.ui.navRailMode")).toBeNull();
});

it("keeps explicit choices across remounts and window changes", () => {
  localStorage.setItem("pipeline.ui.navRailMode", "expanded");
  const { result, unmount } = renderHook(() => useNavRailCollapse());
  act(() => result.current.toggle());
  expect(localStorage.getItem("pipeline.ui.navRailMode")).toBe("collapsed");
  resize(true);
  act(() => result.current.toggle());
  expect(localStorage.getItem("pipeline.ui.navRailMode")).toBe("expanded");
  resize(false);
  unmount();
  const reopened = renderHook(() => useNavRailCollapse());
  resize(true);
  expect(reopened.result.current.collapsed).toBe(false);
});

it("returns to automatic when Automatic is chosen", () => {
  localStorage.setItem("pipeline.ui.navRailMode", "collapsed");
  const { result } = renderHook(() => useNavRailCollapse());
  resize(true);
  expect(result.current.collapsed).toBe(true);
  resize(false);
  expect(result.current.collapsed).toBe(true);
  act(() => saveNavRailMode("auto"));
  expect(result.current.collapsed).toBe(false);
  resize(true);
  expect(result.current.collapsed).toBe(true);
});

it("choosing Automatic again drops a fold made with the toggle", () => {
  const { result } = renderHook(() => useNavRailCollapse());
  act(() => result.current.toggle());
  expect(result.current.collapsed).toBe(true);
  act(() => saveNavRailMode("auto"));
  expect(result.current.collapsed).toBe(false);
});

it("treats a sidebar hidden by an older version as folded", () => {
  localStorage.setItem("pipeline.ui.navRailCollapsed", "true");
  const { result } = renderHook(() => useNavRailCollapse());
  expect(result.current.collapsed).toBe(true);
});

it.each(["auto", "expanded", "collapsed"])(
  "uses the same %s policy on every render",
  (mode) => {
    localStorage.setItem("pipeline.ui.navRailMode", mode);
    const { result, rerender } = renderHook(() => useNavRailCollapse());
    const expected = mode === "collapsed";
    expect(result.current.collapsed).toBe(expected);
    rerender();
    expect(result.current.collapsed).toBe(expected);
    expect(invoke).toHaveBeenLastCalledWith("set_sidebar_menu_collapsed", {
      collapsed: expected,
    });
  },
);

it("flips from the View menu like the button and keeps its title true", () => {
  const { result } = renderHook(() => useNavRailCollapse());
  const menuTitle = () => invoke.mock.lastCall?.at(1);
  expect(menuTitle()).toEqual({ collapsed: false });

  chooseMenuItem();
  expect(result.current.collapsed).toBe(true);
  expect(localStorage.getItem("pipeline.ui.navRailMode")).toBeNull();
  expect(menuTitle()).toEqual({ collapsed: true });

  chooseMenuItem();
  expect(result.current.collapsed).toBe(false);
  expect(menuTitle()).toEqual({ collapsed: false });

  resize(true);
  expect(menuTitle()).toEqual({ collapsed: true });
});

it("leaves focus in place when the View menu flips the sidebar", () => {
  renderHook(() => useNavRailCollapse());
  const composer = document.createElement("textarea");
  document.body.append(composer);

  composer.focus();
  chooseMenuItem();
  expect(document.activeElement).toBe(composer);

  composer.remove();
});

it("still flips the sidebar when the choice cannot be stored", () => {
  localStorage.setItem("pipeline.ui.navRailMode", "expanded");
  const { result } = renderHook(() => useNavRailCollapse());
  const composer = document.createElement("textarea");
  document.body.append(composer);
  composer.focus();
  const setItem = vi
    .spyOn(Storage.prototype, "setItem")
    .mockImplementation(() => {
      throw new DOMException("full", "QuotaExceededError");
    });
  try {
    act(() => result.current.toggle());
    expect(result.current.collapsed).toBe(true);
    expect(document.activeElement).toBe(composer);
    act(() => result.current.toggle());
    expect(result.current.collapsed).toBe(false);
    setItem.mockRestore();
    resize(true);
    expect(document.activeElement).toBe(composer);
    act(() => saveNavRailMode("auto"));
    expect(result.current.collapsed).toBe(true);
    expect(document.activeElement).toBe(composer);
  } finally {
    setItem.mockRestore();
    composer.remove();
  }
});
