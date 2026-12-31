import { useDraftFlush } from "../useDraftFlush";
import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { appEvents } from "../../lib/appEvents";
import {
  publishDecisions,
  forgetReportDraft,
} from "../../lib/reportDraftRecovery";
import { useNativeCloseProtection } from "./useNativeCloseProtection";

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  listen: vi.fn(),
  confirm: vi.fn(),
  notify: vi.fn(),
  destroy: vi.fn(),
  stopClose: vi.fn(),
  stopQuit: vi.fn(),
  native: undefined as undefined | ((event: unknown) => Promise<void>),
  quit: undefined as undefined | (() => Promise<void>),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.invoke }));
vi.mock("@tauri-apps/api/event", async (original) => ({
  ...(await original<typeof import("@tauri-apps/api/event")>()),
  listen: mocks.listen,
}));
vi.mock("../../components/DialogService", () => ({
  confirmDialog: mocks.confirm,
  notify: mocks.notify,
}));
vi.mock("@tauri-apps/api/window", async (original) => {
  const actual = await original<typeof import("@tauri-apps/api/window")>();
  const window = {
    listen: vi.fn(async (_name: string, callback: typeof mocks.native) => {
      mocks.native = callback;
      return mocks.stopClose;
    }),
    destroy: mocks.destroy,
    // Exercise the installed Tauri wrapper, including its implicit destroy.
    onCloseRequested: actual.Window.prototype.onCloseRequested,
  };
  return { ...actual, getCurrentWindow: () => window };
});

beforeEach(() => {
  vi.clearAllMocks();
  mocks.native = undefined;
  mocks.quit = undefined;
  mocks.invoke.mockImplementation(async (command: string) =>
    command === "app_close_hides" ? false : undefined,
  );
  mocks.listen.mockImplementation(
    async (_name: string, callback: typeof mocks.quit) => {
      mocks.quit = callback;
      return mocks.stopQuit;
    },
  );
  mocks.confirm.mockResolvedValue(false);
});

const idle = {
  unsavedChanges: false,
  reviewDraft: false,
  reviews: false,
  waitingReviews: 0,
  conversations: false,
};
async function setup(work: Partial<typeof idle> = {}) {
  const ref = { current: { ...idle, ...work } };
  const hook = renderHook(() =>
    useNativeCloseProtection(() => ({ ...ref.current })),
  );
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith(
      "set_app_close_guard",
      expect.objectContaining({ active: true }),
    ),
  );
  return { ...hook, ref };
}
async function closeWindow() {
  await act(async () => {
    await mocks.native?.({
      event: "tauri://close-requested",
      id: 1,
      payload: null,
    });
  });
}

it("hides a clean background window without Tauri destroying it", async () => {
  mocks.invoke.mockImplementation(async (command: string) =>
    command === "app_close_hides" ? true : undefined,
  );
  await setup();
  await closeWindow();
  expect(mocks.invoke).toHaveBeenCalledWith("complete_app_close", {
    action: "hide",
  });
  expect(mocks.destroy).not.toHaveBeenCalled();
  expect(mocks.confirm).not.toHaveBeenCalled();
});

it("keeps dirty drafts when hiding, but asks before tray or menu Quit", async () => {
  mocks.invoke.mockImplementation(async (command: string) =>
    command === "app_close_hides" ? true : undefined,
  );
  const { ref } = await setup({ unsavedChanges: true });
  await closeWindow();
  expect(ref.current.unsavedChanges).toBe(true);
  expect(mocks.confirm).not.toHaveBeenCalled();
  await act(async () => {
    await mocks.quit?.();
  });
  expect(mocks.confirm).toHaveBeenCalledOnce();
  expect(mocks.invoke).not.toHaveBeenCalledWith("complete_app_close", {
    action: "quit",
  });
  expect(mocks.destroy).not.toHaveBeenCalled();
});

it("allows a confirmed quit and keeps Cancel open", async () => {
  await setup({ unsavedChanges: true });
  await closeWindow();
  expect(mocks.invoke).not.toHaveBeenCalledWith("complete_app_close", {
    action: "quit",
  });
  mocks.confirm.mockResolvedValueOnce(true);
  await closeWindow();
  expect(mocks.invoke).toHaveBeenCalledWith("complete_app_close", {
    action: "quit",
  });
  expect(mocks.destroy).not.toHaveBeenCalled();
});

it("quits a clean window through the application handler", async () => {
  await setup();
  await closeWindow();
  expect(mocks.invoke).toHaveBeenCalledWith("complete_app_close", {
    action: "quit",
  });
  expect(mocks.destroy).not.toHaveBeenCalled();
});

it("keeps the window intact after a close failure and permits a retry", async () => {
  await setup();
  let failing = true;
  mocks.invoke.mockImplementation(async (command: string) => {
    if (command === "complete_app_close" && failing)
      throw new Error("connection unavailable");
    return command === "app_close_hides" ? false : undefined;
  });
  await closeWindow();
  expect(mocks.notify).toHaveBeenCalledWith(
    expect.stringContaining("connection unavailable"),
    "error",
  );
  expect(mocks.destroy).not.toHaveBeenCalled();
  failing = false;
  mocks.invoke.mockClear();
  await closeWindow();
  expect(mocks.invoke).toHaveBeenCalledWith("complete_app_close", {
    action: "quit",
  });
});

const quitting = ["complete_app_close", { action: "quit" }] as const;

it("asks once before quitting stops running work, and says what is waiting", async () => {
  const { ref } = await setup({ reviews: true, waitingReviews: 3 });
  await closeWindow();
  expect(mocks.confirm).toHaveBeenCalledExactlyOnceWith(
    "Quitting will stop running reviews. 3 reviews are waiting to run and won’t start.",
    { title: "Quit Pipeline?", confirmLabel: "Quit", destructive: true },
  );
  expect(mocks.invoke).not.toHaveBeenCalledWith(...quitting);
  // Unsaved changes and running work share the question.
  ref.current = { ...idle, unsavedChanges: true, conversations: true };
  mocks.confirm.mockResolvedValueOnce(true);
  await act(async () => mocks.quit?.());
  expect(mocks.confirm).toHaveBeenLastCalledWith(
    "Quitting will discard your unsaved changes and stop running conversations.",
    expect.objectContaining({ confirmLabel: "Discard and quit" }),
  );
  expect(mocks.confirm).toHaveBeenCalledTimes(2);
  expect(mocks.invoke).toHaveBeenCalledWith(...quitting);
});

it("asks about automations and local jobs, which only Rust knows", async () => {
  await setup();
  mocks.invoke.mockImplementation(async (command: string) =>
    command === "update_running_automations"
      ? 1
      : command === "update_has_local_jobs",
  );
  await act(async () => mocks.quit?.());
  expect(mocks.confirm).toHaveBeenCalledWith(
    "Quitting will stop running automations and local jobs.",
    expect.anything(),
  );
});

it("hides without a question while work runs in the background", async () => {
  await setup({ reviews: true, waitingReviews: 1 });
  mocks.invoke.mockImplementation(async (command: string) =>
    command === "app_close_hides" ? true : 2,
  );
  await closeWindow();
  expect(mocks.confirm).not.toHaveBeenCalled();
  expect(mocks.invoke).toHaveBeenCalledWith("complete_app_close", {
    action: "hide",
  });
});

it.each([
  ["fail", () => Promise.reject(new Error("connection unavailable"))],
  ["never answer", () => new Promise(() => undefined)],
])("can still quit when the native checks %s", async (_name, check) => {
  await setup();
  mocks.invoke.mockImplementation((command: string) =>
    command === "complete_app_close" ? Promise.resolve() : check(),
  );
  mocks.confirm.mockResolvedValue(true);
  vi.useFakeTimers();
  try {
    const closing = closeWindow();
    await vi.advanceTimersByTimeAsync(60_000);
    await closing;
  } finally {
    vi.useRealTimers();
  }
  expect(mocks.confirm).toHaveBeenCalledExactlyOnceWith(
    "Pipeline couldn’t check for running work. Quitting may stop automations or local jobs.",
    expect.objectContaining({ title: "Quit Pipeline?" }),
  );
  expect(mocks.invoke).toHaveBeenCalledWith(...quitting);
});

it("does not queue duplicate quit confirmations and removes both listeners", async () => {
  const { unmount } = await setup({ unsavedChanges: true });
  let answer!: (value: boolean) => void;
  mocks.confirm.mockImplementationOnce(
    () =>
      new Promise<boolean>((resolve) => {
        answer = resolve;
      }),
  );
  let first!: Promise<void>;
  await act(async () => {
    first = mocks.quit!();
  });
  await act(async () => {
    await mocks.quit?.();
  });
  expect(mocks.confirm).toHaveBeenCalledOnce();
  await act(async () => {
    answer(false);
    await first;
  });
  unmount();
  expect(mocks.stopClose).toHaveBeenCalledOnce();
  expect(mocks.stopQuit).toHaveBeenCalledOnce();
});

it("keeps drafts before quitting without a question", async () => {
  publishDecisions(
    "quit",
    { a: { status: "accept", note: "" } },
    { text: "{}" },
  );
  const flush = vi.fn(() => true);
  renderHook(() => useDraftFlush(flush));
  await setup();
  await closeWindow();
  expect(flush).toHaveBeenCalled();
  expect(localStorage.getItem("pipeline.reportDraft.quit")).toContain("accept");
  forgetReportDraft("quit");
  expect(mocks.confirm).not.toHaveBeenCalled();
  expect(mocks.invoke).toHaveBeenCalledWith(...quitting);
});

it("asks once when drafts can’t be kept, and quits when they are given up", async () => {
  vi.spyOn(console, "warn").mockImplementation(() => undefined);
  renderHook(() => useDraftFlush(() => false));
  await setup();
  await act(async () => mocks.quit?.());
  expect(mocks.confirm).toHaveBeenCalledExactlyOnceWith(
    "Quitting will discard your unsaved changes.",
    expect.objectContaining({ confirmLabel: "Discard and quit" }),
  );
  expect(mocks.invoke).not.toHaveBeenCalledWith(...quitting);
  mocks.confirm.mockResolvedValueOnce(true);
  await act(async () => mocks.quit?.());
  expect(mocks.confirm).toHaveBeenCalledTimes(2);
  expect(mocks.invoke).toHaveBeenCalledWith(...quitting);
});

it("asks about text typed during the checks that can’t be kept", async () => {
  vi.spyOn(console, "warn").mockImplementation(() => undefined);
  const flush = vi.fn(() => false).mockReturnValueOnce(true);
  renderHook(() => useDraftFlush(flush));
  await setup();
  await closeWindow();
  expect(mocks.confirm).toHaveBeenCalledOnce();
  expect(mocks.invoke).not.toHaveBeenCalledWith(...quitting);
});

it("answers every quit request first, even while the question is open", async () => {
  await setup({ reviews: true });
  let answer!: (value: boolean) => void;
  mocks.confirm.mockImplementationOnce(
    () => new Promise<boolean>((resolve) => (answer = resolve)),
  );
  const heard = () =>
    mocks.invoke.mock.calls.filter(([name]) => name.startsWith("acknowledge"))
      .length;
  mocks.invoke.mockClear();
  let first!: Promise<void>;
  await act(async () => {
    first = mocks.quit!();
  });
  expect(mocks.invoke.mock.calls[0]).toEqual(["acknowledge_quit_request"]);
  await act(async () => mocks.quit?.());
  expect(heard()).toBe(2);
  expect(mocks.confirm).toHaveBeenCalledOnce();
  await act(async () => {
    answer(false);
    await first;
  });
  expect(mocks.invoke).not.toHaveBeenCalledWith(...quitting);
});

describe("the close-tab key with no tab open", () => {
  const press = () => act(async () => appEvents.emit("close-window", {}));

  it("hides the window when closing only hides it", async () => {
    await setup({ reviews: true });
    mocks.invoke.mockImplementation(async () => true);
    await press();
    expect(mocks.confirm).not.toHaveBeenCalled();
    expect(mocks.invoke).toHaveBeenCalledWith("complete_app_close", {
      action: "hide",
    });
  });

  it("always asks before it quits", async () => {
    await setup();
    await press();
    expect(mocks.confirm).toHaveBeenCalledExactlyOnceWith(
      "No tab is open, so closing the window quits Pipeline.",
      { title: "Quit Pipeline?", confirmLabel: "Quit", destructive: false },
    );
    expect(mocks.invoke).not.toHaveBeenCalledWith(...quitting);
    mocks.confirm.mockResolvedValueOnce(true);
    await press();
    expect(mocks.invoke).toHaveBeenCalledWith(...quitting);
  });

  it("names what would be lost instead when something would be", async () => {
    await setup({ reviewDraft: true });
    await press();
    expect(mocks.confirm).toHaveBeenCalledExactlyOnceWith(
      "Quitting will discard the review you’re setting up.",
      expect.objectContaining({ confirmLabel: "Discard and quit" }),
    );
  });
});
