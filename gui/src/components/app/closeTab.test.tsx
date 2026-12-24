import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { appEvents } from "../../lib/appEvents";
import { useAppShortcuts } from "./useAppShortcuts";

const mocks = vi.hoisted(() => ({
  close: vi.fn(),
  menu: undefined as undefined | (() => void),
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (name: string, handler: () => void) => {
    if (name === "menu:close-tab") mocks.menu = handler;
    return () => undefined;
  }),
}));
vi.mock("../../lib/platform", async (original) => ({
  ...(await original<typeof import("../../lib/platform")>()),
  isMac: true,
}));

const actions = {
  searchOpen: false,
  toggleSearch: vi.fn(),
  newConversation: vi.fn(),
  openSettings: vi.fn(),
  toggleSidebar: vi.fn(),
  openShortcuts: vi.fn(),
};
const closed = vi.fn();
function Tab({ kind, name }: { kind: string; name: string }) {
  return (
    <button data-close-tab={kind} onClick={() => closed(name)}>
      Close {name}
    </button>
  );
}
function Shell({ children }: { children?: React.ReactNode }) {
  useAppShortcuts(actions);
  return (
    <>
      <button>Sidebar</button>
      {children}
    </>
  );
}
const panes = (
  <>
    <section>
      <Tab kind="conversation" name="chat" />
      <textarea aria-label="Message" />
      <p>Transcript</p>
    </section>
    <section>
      <div data-focused="false">
        <Tab kind="file" name="left.tex" />
      </div>
      <div data-focused="true">
        <Tab kind="file" name="right.tex" />
        <textarea aria-label="Editor" />
      </div>
      <input aria-label="File list" />
    </section>
  </>
);
const press = (init: KeyboardEventInit = {}) =>
  fireEvent.keyDown(document.activeElement ?? document.body, {
    key: "w",
    metaKey: true,
    ...init,
  });

let stopListening = () => {};
beforeEach(() => {
  vi.clearAllMocks();
  mocks.menu = undefined;
  stopListening = appEvents.on("close-window", mocks.close);
});
afterEach(() => {
  stopListening();
  vi.useRealTimers();
});

it("closes the tab of the pane in use", () => {
  render(<Shell>{panes}</Shell>);
  screen.getByLabelText("Message").focus();
  // The page took the key, so the menu item does not fire as well.
  expect(press()).toBe(false);
  expect(closed).toHaveBeenLastCalledWith("chat");
  screen.getByLabelText("Editor").focus();
  press();
  expect(closed).toHaveBeenLastCalledWith("right.tex");
  // Beside the panes, the one files open into.
  screen.getByLabelText("File list").focus();
  press();
  expect(closed).toHaveBeenLastCalledWith("right.tex");
  expect(closed).toHaveBeenCalledTimes(3);
  expect(mocks.close).not.toHaveBeenCalled();
});

it("goes by the last press when nothing has the focus", () => {
  render(<Shell>{panes}</Shell>);
  press();
  expect(closed).toHaveBeenLastCalledWith("right.tex");
  fireEvent.pointerDown(screen.getByText("Transcript"));
  press();
  expect(closed).toHaveBeenLastCalledWith("chat");
});

it("closes the window only when no tab is open, and a held key closes once", () => {
  const { rerender } = render(
    <Shell>
      <Tab kind="file" name="only.tex" />
    </Shell>,
  );
  press();
  press({ repeat: true });
  expect(closed).toHaveBeenCalledOnce();
  rerender(
    <Shell>
      <div hidden>
        <Tab kind="file" name="elsewhere.tex" />
      </div>
    </Shell>,
  );
  press({ repeat: true });
  expect(mocks.close).not.toHaveBeenCalled();
  press();
  expect(mocks.close).toHaveBeenCalledOnce();
  expect(closed).toHaveBeenCalledOnce();
});

it("keeps the window when the tab cannot close yet", () => {
  render(
    <Shell>
      <button data-close-tab="conversation" disabled>
        Close
      </button>
    </Shell>,
  );
  press();
  expect(mocks.close).not.toHaveBeenCalled();
});

it.each([
  ["dialog", <div key="d" role="dialog" aria-modal="true" />],
  ["menu", <div key="m" data-ui-popover role="menu" />],
])("leaves tabs behind an open %s alone", (_name, layer) => {
  render(
    <Shell>
      {panes}
      {layer}
    </Shell>,
  );
  press();
  act(() => mocks.menu?.());
  expect(closed).not.toHaveBeenCalled();
  expect(mocks.close).not.toHaveBeenCalled();
});

it("leaves the tab behind a side panel alone while the panel has the focus", () => {
  render(
    <Shell>
      <section>
        <Tab kind="file" name="draft.tex" />
        <div role="dialog" aria-label="Comments">
          <input aria-label="Comment" />
        </div>
      </section>
    </Shell>,
  );
  screen.getByLabelText("Comment").focus();
  press();
  expect(closed).not.toHaveBeenCalled();
  expect(mocks.close).not.toHaveBeenCalled();
});

it("answers the menu item, but not twice for one key press", () => {
  vi.useFakeTimers();
  render(<Shell>{panes}</Shell>);
  press();
  act(() => mocks.menu?.());
  expect(closed).toHaveBeenCalledOnce();
  vi.advanceTimersByTime(1000);
  act(() => mocks.menu?.());
  expect(closed).toHaveBeenCalledTimes(2);
});

it("closes one tab while the menu repeats a held key", () => {
  vi.useFakeTimers();
  render(<Shell>{panes}</Shell>);
  // On a Russian layout only the menu recognizes the key.
  for (let repeat = 0; repeat < 20; repeat++) {
    act(() => mocks.menu?.());
    vi.advanceTimersByTime(90);
  }
  expect(closed).toHaveBeenCalledOnce();
  vi.advanceTimersByTime(1000);
  act(() => mocks.menu?.());
  expect(closed).toHaveBeenCalledTimes(2);
});
