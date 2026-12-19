import { useState, type FormEvent } from "react";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import Dialog from "./Dialog";

afterEach(() => {
  vi.useRealTimers();
});

/** useModalDialog moves focus on the next tick. */
const settleFocus = () =>
  act(() => {
    vi.runOnlyPendingTimers();
  });

describe("Dialog", () => {
  it("renders nothing while closed", () => {
    render(
      <Dialog open={false} onClose={() => {}} title="Rename">
        <input aria-label="Name" />
      </Dialog>,
    );
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("draws the shared frame on the dialog layer, named and described", () => {
    const { container } = render(
      <Dialog
        open
        onClose={() => {}}
        title="Rename project"
        description="The folder keeps its name."
        size="lg"
        footer={<button type="button">Rename</button>}
      >
        <input aria-label="Name" />
      </Dialog>,
    );
    const dialog = screen.getByRole("dialog", { name: "Rename project" });
    expect(dialog).toHaveAttribute("aria-modal", "true");
    expect(dialog).toHaveAccessibleDescription("The folder keeps its name.");
    expect(dialog).toHaveClass(
      "ui-overlay-frame",
      "ui-dialog",
      "ui-dialog--lg",
    );
    expect(dialog.parentElement).toHaveClass("ui-dialog-backdrop");
    // Portaled out of the pane, so no ancestor clips or stacks it.
    expect(container).not.toContainElement(dialog);
    expect(
      screen.getByRole("heading", { name: "Rename project" }),
    ).toBeVisible();
    expect(dialog.querySelector(".ui-dialog-footer")).toContainElement(
      screen.getByRole("button", { name: "Rename" }),
    );
  });

  it("focuses the first field rather than the close button, and returns focus", () => {
    vi.useFakeTimers();
    function Host() {
      const [open, setOpen] = useState(false);
      return (
        <>
          <button type="button" onClick={() => setOpen(true)}>
            Open
          </button>
          <Dialog open={open} onClose={() => setOpen(false)} title="Rename">
            <input aria-label="Name" />
          </Dialog>
        </>
      );
    }
    render(<Host />);
    const opener = screen.getByRole("button", { name: "Open" });
    opener.focus();
    fireEvent.click(opener);
    settleFocus();
    expect(screen.getByRole("textbox", { name: "Name" })).toHaveFocus();

    fireEvent.click(screen.getByRole("button", { name: "Close" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(opener).toHaveFocus();
  });

  it("prefers a control marked data-autofocus", () => {
    vi.useFakeTimers();
    render(
      <Dialog open onClose={() => {}} title="Move">
        <input aria-label="Search" />
        <select aria-label="Destination" data-autofocus>
          <option>Unfiled</option>
        </select>
      </Dialog>,
    );
    settleFocus();
    expect(screen.getByRole("combobox", { name: "Destination" })).toHaveFocus();
  });

  it("closes on Escape and from the close button", () => {
    const onClose = vi.fn();
    render(
      <Dialog open onClose={onClose} title="Files" closeLabel="Close files">
        <p>No files.</p>
      </Dialog>,
    );
    fireEvent.keyDown(document, { key: "Escape" });
    fireEvent.click(screen.getByRole("button", { name: "Close files" }));
    expect(onClose).toHaveBeenCalledTimes(2);
  });

  it("closes from the backdrop only when asked, and only for a press that starts there", () => {
    const onClose = vi.fn();
    const { rerender } = render(
      <Dialog open onClose={onClose} title="Catalog">
        <input aria-label="Search" />
      </Dialog>,
    );
    const backdrop = screen.getByRole("dialog").parentElement as HTMLElement;
    fireEvent.mouseDown(backdrop);
    expect(onClose).not.toHaveBeenCalled();

    rerender(
      <Dialog open onClose={onClose} title="Catalog" closeOnBackdrop>
        <input aria-label="Search" />
      </Dialog>,
    );
    // A selection dragged out of the field and released over the backdrop.
    fireEvent.mouseDown(screen.getByRole("textbox", { name: "Search" }));
    fireEvent.mouseUp(backdrop);
    fireEvent.click(backdrop);
    expect(onClose).not.toHaveBeenCalled();
    fireEvent.mouseDown(backdrop);
    expect(onClose).toHaveBeenCalledOnce();
  });

  it("stays open while work that must finish is running", () => {
    const onClose = vi.fn();
    render(
      <Dialog
        open
        onClose={onClose}
        title="Moving"
        dismissible={false}
        closeOnBackdrop
      >
        <p>Moving the conversation…</p>
      </Dialog>,
    );
    fireEvent.keyDown(document, { key: "Escape" });
    fireEvent.mouseDown(screen.getByRole("dialog").parentElement as Element);
    expect(screen.getByRole("button", { name: "Close" })).toBeDisabled();
    expect(onClose).not.toHaveBeenCalled();
  });

  it("leaves closing to the footer when there is one, unless asked", () => {
    const footer = <button type="button">Done</button>;
    const { rerender } = render(
      <Dialog open onClose={() => {}} title="Catalog" footer={footer} />,
    );
    expect(screen.queryByRole("button", { name: "Close" })).toBeNull();
    rerender(
      <Dialog
        open
        onClose={() => {}}
        title="Catalog"
        footer={footer}
        closeButton
      />,
    );
    expect(screen.getByRole("button", { name: "Close" })).toBeVisible();
  });

  it("submits as a form from a footer submit button", () => {
    const onSubmit = vi.fn((event: FormEvent) => event.preventDefault());
    render(
      <Dialog
        open
        onClose={() => {}}
        title="Create profile"
        onSubmit={onSubmit}
        footer={<button type="submit">Create profile</button>}
      >
        <input aria-label="Profile name" />
      </Dialog>,
    );
    expect(screen.getByRole("dialog").tagName).toBe("FORM");
    fireEvent.click(screen.getByRole("button", { name: "Create profile" }));
    expect(onSubmit).toHaveBeenCalledOnce();
  });

  it("gives Escape and Tab only to the top dialog of a stack", () => {
    vi.useFakeTimers();
    const closeLower = vi.fn();
    const closeUpper = vi.fn();
    function Stack({ upper }: { upper: boolean }) {
      return (
        <>
          <Dialog open onClose={closeLower} title="Settings">
            <input aria-label="Lower field" />
          </Dialog>
          <Dialog open={upper} onClose={closeUpper} title="Confirm">
            <button type="button">Keep</button>
          </Dialog>
        </>
      );
    }
    const { rerender } = render(<Stack upper />);
    settleFocus();
    const keep = screen.getByRole("button", { name: "Keep" });
    const upperClose = screen.getAllByRole("button", { name: "Close" })[1];
    expect(keep).toHaveFocus();

    // Tab wraps inside the upper dialog and never reaches the lower one.
    upperClose.focus();
    fireEvent.keyDown(document, { key: "Tab" });
    expect(keep).toHaveFocus();
    fireEvent.keyDown(document, { key: "Tab", shiftKey: true });
    expect(upperClose).toHaveFocus();

    fireEvent.keyDown(document, { key: "Escape" });
    expect(closeUpper).toHaveBeenCalledOnce();
    expect(closeLower).not.toHaveBeenCalled();

    rerender(<Stack upper={false} />);
    fireEvent.keyDown(document, { key: "Escape" });
    expect(closeLower).toHaveBeenCalledOnce();
  });
});
