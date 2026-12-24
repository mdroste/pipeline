import { fireEvent, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import WindowControls from "../components/WindowControls";
import useModalDialog from "./useModalDialog";

vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({
    isMaximized: async () => false,
    onResized: async () => () => {},
  }),
}));

function Dialog({
  onClose,
  inertBackground = false,
}: {
  onClose: () => void;
  inertBackground?: boolean;
}) {
  const ref = useModalDialog<HTMLDivElement>(onClose, true, inertBackground);
  return (
    <div ref={ref} role="dialog" aria-modal="true" aria-label="Search">
      <input aria-label="Query" />
    </div>
  );
}

it("leaves an Escape that only cancels an input-method composition", () => {
  const onClose = vi.fn();
  render(<Dialog onClose={onClose} />);
  const field = screen.getByRole("textbox", { name: "Query" });
  fireEvent.keyDown(field, { key: "Escape", isComposing: true });
  fireEvent.keyDown(field, { key: "Escape", keyCode: 229 });
  expect(onClose).not.toHaveBeenCalled();
  fireEvent.keyDown(field, { key: "Escape" });
  expect(onClose).toHaveBeenCalledOnce();
});

it("gives Escape to the most recently opened dialog", () => {
  const closeFirst = vi.fn();
  const closeSecond = vi.fn();
  const first = render(<Dialog onClose={closeFirst} />);
  const second = render(<Dialog onClose={closeSecond} />);
  fireEvent.keyDown(document, { key: "Escape" });
  expect(closeSecond).toHaveBeenCalledOnce();
  expect(closeFirst).not.toHaveBeenCalled();
  second.unmount();
  fireEvent.keyDown(document, { key: "Escape" });
  expect(closeFirst).toHaveBeenCalledOnce();
  first.unmount();
});

it("leaves the window's own buttons working while the page behind is inert", () => {
  const page = (open: boolean) => (
    <div>
      <WindowControls />
      <main>
        <button>Behind</button>
        <button inert>Off already</button>
      </main>
      {open && <Dialog onClose={vi.fn()} inertBackground />}
    </div>
  );
  const view = render(page(true));
  const inert = (name: string) =>
    screen.getByRole("button", { name, hidden: true }).closest("[inert]");
  expect(inert("Close")).toBeNull();
  expect(inert("Minimize")).toBeNull();
  expect(inert("Behind")).not.toBeNull();
  expect(screen.getByRole("dialog").closest("[inert]")).toBeNull();
  view.rerender(page(false));
  expect(inert("Behind")).toBeNull();
  expect(inert("Off already")).not.toBeNull();
});

it("keeps the page inert until the last dialog closes, whichever that is", () => {
  const page = (first: boolean, second: boolean) => (
    <>
      <main>
        <button>Behind</button>
      </main>
      {first && <Dialog onClose={vi.fn()} inertBackground />}
      <div>{second && <Dialog onClose={vi.fn()} inertBackground />}</div>
    </>
  );
  const view = render(page(true, false));
  const behind = screen.getByRole("button", { name: "Behind", hidden: true });
  view.rerender(page(true, true));
  view.rerender(page(false, true));
  expect(behind.closest("[inert]")).not.toBeNull();
  expect(screen.getByRole("dialog").closest("[inert]")).toBeNull();
  view.rerender(page(false, false));
  expect(behind.closest("[inert]")).toBeNull();
});
