import { act, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterAll, beforeAll, expect, it, vi } from "vitest";
import useModalDialog from "../hooks/useModalDialog";
import DialogService, {
  confirmDialog,
  notify,
  promptDialog,
} from "./DialogService";

// jsdom has no modal dialog support; mirror the open attribute it toggles.
const original = {
  showModal: HTMLDialogElement.prototype.showModal,
  close: HTMLDialogElement.prototype.close,
  open: Object.getOwnPropertyDescriptor(HTMLDialogElement.prototype, "open"),
};
beforeAll(() => {
  Object.defineProperty(HTMLDialogElement.prototype, "open", {
    configurable: true,
    get(this: HTMLDialogElement) {
      return this.hasAttribute("open");
    },
  });
  HTMLDialogElement.prototype.showModal = function (this: HTMLDialogElement) {
    this.setAttribute("open", "");
  };
  HTMLDialogElement.prototype.close = function (this: HTMLDialogElement) {
    this.removeAttribute("open");
  };
});
afterAll(() => {
  HTMLDialogElement.prototype.showModal = original.showModal;
  HTMLDialogElement.prototype.close = original.close;
  if (original.open)
    Object.defineProperty(HTMLDialogElement.prototype, "open", original.open);
  else delete (HTMLDialogElement.prototype as { open?: boolean }).open;
});

function Guide({ onClose }: { onClose: () => void }) {
  const ref = useModalDialog<HTMLDivElement>(onClose, true, true);
  return (
    <div ref={ref} role="dialog" aria-label="Guide">
      <button type="button">Next</button>
    </div>
  );
}

function mount() {
  return render(
    <DialogService>
      <button type="button">Origin</button>
    </DialogService>,
  );
}

it("resolves a prompt with the edited text and restores focus", async () => {
  const user = userEvent.setup();
  mount();
  const origin = screen.getByRole("button", { name: "Origin" });
  origin.focus();
  let answer: Promise<string | null> = Promise.resolve(null);
  act(() => {
    answer = promptDialog("Name this conversation.", {
      title: "Rename conversation",
      label: "Conversation title",
      defaultValue: "Old title",
      confirmLabel: "Rename",
    });
  });
  const field = await screen.findByRole("textbox", {
    name: "Conversation title",
  });
  expect(field).toHaveValue("Old title");
  expect(field).toHaveFocus();
  await user.clear(field);
  await user.type(field, "New title{Enter}");
  await expect(answer).resolves.toBe("New title");
  expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
  await act(() => new Promise((resolve) => setTimeout(resolve, 0)));
  expect(origin).toHaveFocus();
});

it("opens a long message at its start, though focus goes to a button below it", async () => {
  // WebKit reveals the focused button in a task after the dialog opens.
  const showModal = HTMLDialogElement.prototype.showModal;
  HTMLDialogElement.prototype.showModal = function (this: HTMLDialogElement) {
    this.setAttribute("open", "");
    window.setTimeout(() => {
      this.scrollTop = 678;
    }, 0);
  };
  try {
    mount();
    act(() => {
      void confirmDialog("• One\n".repeat(60), {
        title: "Backup saved without some files",
        confirmLabel: "Close",
        acknowledgeOnly: true,
      });
    });
    const close = await screen.findByRole("button", { name: "Close" });
    await act(() => new Promise((resolve) => setTimeout(resolve, 5)));
    expect(close.closest("dialog")!.scrollTop).toBe(0);
    fireEvent.click(close);
  } finally {
    HTMLDialogElement.prototype.showModal = showModal;
  }
});

it("resolves a cancelled prompt with null, including Escape", async () => {
  const user = userEvent.setup();
  mount();
  let first: Promise<string | null> = Promise.resolve("");
  act(() => {
    first = promptDialog("Name", { defaultValue: "Kept" });
  });
  await user.click(await screen.findByRole("button", { name: "Cancel" }));
  await expect(first).resolves.toBeNull();

  let second: Promise<string | null> = Promise.resolve("");
  act(() => {
    second = promptDialog("Name", { defaultValue: "Kept" });
  });
  const dialog = document.querySelector("dialog")!;
  fireEvent(dialog, new Event("cancel", { cancelable: true }));
  await expect(second).resolves.toBeNull();
});

it("queues a second request instead of stranding the first", async () => {
  const user = userEvent.setup();
  mount();
  let first: Promise<boolean> = Promise.resolve(false);
  let second: Promise<boolean> = Promise.resolve(false);
  act(() => {
    first = confirmDialog("Leave this page?", { confirmLabel: "Leave" });
    second = confirmDialog("Quit Pipeline?", { confirmLabel: "Quit" });
  });
  expect(await screen.findByText("Leave this page?")).toBeVisible();
  expect(screen.queryByText("Quit Pipeline?")).not.toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Leave" }));
  await expect(first).resolves.toBe(true);
  expect(await screen.findByText("Quit Pipeline?")).toBeVisible();
  expect(document.querySelector("dialog")).toHaveAttribute("open");
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  await expect(second).resolves.toBe(false);
  expect(document.querySelector("dialog")).not.toHaveAttribute("open");
});

it("offers only the confirm button for a report to read", async () => {
  mount();
  let answer: Promise<boolean> | undefined;
  act(() => {
    answer = confirmDialog("Backup saved without some files.", {
      confirmLabel: "OK",
      acknowledgeOnly: true,
    });
  });
  expect(screen.queryByRole("button", { name: "Cancel" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "OK" }));
  await expect(answer).resolves.toBe(true);
});

it("resolves to cancel when no dialog host is mounted", async () => {
  await expect(confirmDialog("Delete?")).resolves.toBe(false);
  await expect(promptDialog("Name?")).resolves.toBeNull();
});

function toastTimers() {
  vi.useFakeTimers();
  return () => vi.useRealTimers();
}

it("offers the issues link on error toasts only", () => {
  const restore = toastTimers();
  try {
    mount();
    act(() => notify("Couldn’t copy the file.", "error"));
    expect(
      screen.getByRole("link", { name: "Report this" }),
    ).toBeInTheDocument();
    act(() => vi.advanceTimersByTime(6000));
    expect(screen.getByRole("alert")).toBeInTheDocument();
    fireEvent.click(
      screen.getByRole("button", { name: "Dismiss notification" }),
    );
    act(() => notify("Copied.", "success"));
    expect(screen.getByRole("status")).toBeInTheDocument();
    expect(screen.queryByRole("link")).not.toBeInTheDocument();
  } finally {
    restore();
  }
});

it("keeps a toast while the pointer is on it, then lets it leave", () => {
  const restore = toastTimers();
  try {
    mount();
    act(() => notify("Copied.", "success"));
    const toast = screen.getByRole("status");
    fireEvent.mouseEnter(toast);
    act(() => vi.advanceTimersByTime(20_000));
    expect(toast).toBeInTheDocument();
    fireEvent.mouseLeave(toast);
    act(() => vi.advanceTimersByTime(6000));
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
  } finally {
    restore();
  }
});

it("keeps a toast while keyboard focus is inside it", () => {
  const restore = toastTimers();
  try {
    mount();
    act(() => notify("Copied.", "success"));
    const dismiss = screen.getByRole("button", {
      name: "Dismiss notification",
    });
    act(() => dismiss.focus());
    act(() => vi.advanceTimersByTime(20_000));
    expect(screen.getByRole("status")).toBeInTheDocument();
    act(() => dismiss.blur());
    act(() => vi.advanceTimersByTime(6000));
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
  } finally {
    restore();
  }
});

it("lets an untouched toast leave after six seconds, and a later one keeps its own time", () => {
  const restore = toastTimers();
  try {
    mount();
    act(() => notify("First", "info"));
    act(() => vi.advanceTimersByTime(4000));
    act(() => notify("Second", "info"));
    act(() => vi.advanceTimersByTime(2000));
    expect(screen.queryByText("First")).not.toBeInTheDocument();
    expect(screen.getByText("Second")).toBeInTheDocument();
  } finally {
    restore();
  }
});

it("closes a toast when its action runs", () => {
  const run = vi.fn();
  mount();
  act(() => notify("Moved", "info", { label: "Undo", run }));
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));
  expect(run).toHaveBeenCalledOnce();
  expect(screen.queryByText("Moved")).not.toBeInTheDocument();
});

it("wraps long unbroken paths in toasts and dialogs", async () => {
  mount();
  const path = `/Users/example/${"very-long-folder-name-".repeat(12)}/draft.tex`;
  act(() => notify(path, "error"));
  expect(screen.getByText(path)).toHaveClass("break-words");
  act(() => {
    void confirmDialog(path, { title: path });
  });
  expect(document.getElementById("pipeline-confirm-title")).toHaveClass(
    "break-words",
  );
  expect(document.getElementById("pipeline-confirm-description")).toHaveClass(
    "break-words",
  );
});

it("keeps errors and actions until dismissed, without duplicating repeats", () => {
  const restore = toastTimers();
  try {
    mount();
    const recover = vi.fn();
    act(() => {
      notify("Save failed", "error");
      notify("Save failed", "error");
      notify("Moved item", "info", { label: "Undo move", run: recover });
    });
    act(() => vi.advanceTimersByTime(60_000));
    expect(screen.getAllByText("Save failed")).toHaveLength(1);
    expect(screen.getByRole("button", { name: "Undo move" })).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: "Undo move" }));
    expect(recover).toHaveBeenCalledOnce();
    expect(screen.queryByRole("button", { name: "Undo move" })).toBeNull();
    expect(screen.getByText("Save failed")).toBeVisible();
  } finally {
    restore();
  }
});

it("turns the message’s question into the title when none is given", async () => {
  const user = userEvent.setup();
  mount();
  let answer: Promise<boolean> | undefined;
  act(() => {
    answer = confirmDialog(
      "You have unsaved changes. Leave and discard them?",
      { destructive: true },
    );
  });
  const dialog = await screen.findByRole("dialog", {
    name: "Leave and discard them?",
  });
  expect(dialog).toHaveAccessibleDescription("You have unsaved changes.");
  expect(screen.queryByText("Please confirm")).not.toBeInTheDocument();
  // The destructive button names what it does instead of "Continue".
  const discard = screen.getByRole("button", { name: "Discard changes" });
  expect(discard).toHaveClass("ui-button--danger");
  await user.click(discard);
  await expect(answer).resolves.toBe(true);
});

it("keeps a specific title and label, and the red style only when destructive", async () => {
  mount();
  act(() => {
    void confirmDialog("Tools: none.", {
      title: "Import step “Methods”?",
      confirmLabel: "Import",
    });
  });
  expect(
    await screen.findByRole("dialog", { name: "Import step “Methods”?" }),
  ).toHaveAccessibleDescription("Tools: none.");
  const confirm = screen.getByRole("button", { name: "Import" });
  expect(confirm).toHaveClass("ui-button--primary");
  expect(confirm).not.toHaveClass("ui-button--danger");
});

it("puts toasts in live regions that exist before the toast", () => {
  const restore = toastTimers();
  try {
    mount();
    const polite = document.querySelector('[aria-live="polite"]');
    const assertive = document.querySelector('[aria-live="assertive"]');
    expect(polite).toBeInTheDocument();
    expect(assertive).toBeInTheDocument();
    act(() => notify("Copied.", "success"));
    expect(polite).toContainElement(screen.getByRole("status"));
    act(() => notify("Couldn’t copy the file.", "error"));
    expect(assertive).toContainElement(screen.getByRole("alert"));
  } finally {
    restore();
  }
});

it("answers over a dialog that makes the rest of the window inert", async () => {
  const closeGuide = vi.fn();
  render(
    <DialogService>
      <p>Page</p>
      <Guide onClose={closeGuide} />
    </DialogService>,
  );
  expect(screen.getByText("Page").closest("[inert]")).not.toBeNull();
  let answer: Promise<boolean> = Promise.resolve(false);
  act(() => {
    answer = confirmDialog("Requests use your plan.", {
      title: "You’re using your plan",
      confirmLabel: "Got it",
      acknowledgeOnly: true,
    });
    notify("Couldn’t open the page.", "error");
  });
  const accept = await screen.findByRole("button", { name: "Got it" });
  expect(accept.closest("[inert]")).toBeNull();
  expect(
    screen
      .getByRole("button", { name: "Dismiss notification" })
      .closest("[inert]"),
  ).toBeNull();
  // Escape belongs to the question on top, not to the guide under it.
  fireEvent.keyDown(accept, { key: "Escape" });
  expect(closeGuide).not.toHaveBeenCalled();
  fireEvent.click(accept);
  await expect(answer).resolves.toBe(true);
  fireEvent.keyDown(document, { key: "Escape" });
  expect(closeGuide).toHaveBeenCalledOnce();
});
