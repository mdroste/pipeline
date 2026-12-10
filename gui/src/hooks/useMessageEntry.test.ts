import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import useMessageEntry, { MESSAGE_MARK_MS } from "./useMessageEntry";
import type { WorkspaceEntryTarget } from "./useWorkspaceRouteEntry";

const handlers = {
  loadEarlier: vi.fn(async () => undefined),
  jumpToMessage: vi.fn(),
  unmark: vi.fn(),
  onMissing: vi.fn(),
};
const target: WorkspaceEntryTarget = {
  page: "workspace",
  sessionId: "talk",
  messageId: "found",
  surface: "chat",
};
const older = { createdAt: "2026-03-01", id: "m200" };
type State = {
  target: WorkspaceEntryTarget | undefined;
  sessionId: string | undefined;
  items: { id: string }[];
  olderCursor: unknown;
  loadingEarlier: boolean;
};
const enter = (initial: State) =>
  renderHook((state: State) => useMessageEntry({ ...state, ...handlers }), {
    initialProps: initial,
  });

beforeEach(() => {
  vi.clearAllMocks();
  vi.useFakeTimers();
});
afterEach(() => vi.useRealTimers());

it("waits for the conversation, reads back to the message, and marks it for a moment", () => {
  // The conversation being left is still on screen.
  const { rerender } = enter({
    target,
    sessionId: "other",
    items: [{ id: "elsewhere" }],
    olderCursor: older,
    loadingEarlier: false,
  });
  // Then nothing while the next one loads.
  rerender({
    target,
    sessionId: undefined,
    items: [],
    olderCursor: null,
    loadingEarlier: false,
  });
  expect(handlers.loadEarlier).not.toHaveBeenCalled();

  const newest = [{ id: "m300" }];
  rerender({
    target,
    sessionId: "talk",
    items: newest,
    olderCursor: older,
    loadingEarlier: false,
  });
  expect(handlers.loadEarlier).toHaveBeenCalledWith("outline");
  rerender({
    target,
    sessionId: "talk",
    items: newest,
    olderCursor: older,
    loadingEarlier: true,
  });
  expect(handlers.loadEarlier).toHaveBeenCalledTimes(1);
  rerender({
    target,
    sessionId: "talk",
    items: [{ id: "found" }, ...newest],
    olderCursor: null,
    loadingEarlier: false,
  });
  expect(handlers.loadEarlier).toHaveBeenCalledTimes(1);
  expect(handlers.jumpToMessage).toHaveBeenCalledWith("found");
  expect(handlers.onMissing).not.toHaveBeenCalled();

  act(() => vi.advanceTimersByTime(MESSAGE_MARK_MS - 1));
  expect(handlers.unmark).not.toHaveBeenCalled();
  act(() => vi.advanceTimersByTime(1));
  expect(handlers.unmark).toHaveBeenCalledWith("found");
  // Later changes to the transcript do not jump again.
  rerender({
    target,
    sessionId: "talk",
    items: [{ id: "found" }, ...newest, { id: "m301" }],
    olderCursor: null,
    loadingEarlier: false,
  });
  expect(handlers.jumpToMessage).toHaveBeenCalledTimes(1);
});

it("says so when the conversation no longer holds the message", () => {
  const { rerender } = enter({
    target,
    sessionId: "talk",
    items: [{ id: "m1" }],
    olderCursor: null,
    loadingEarlier: false,
  });
  expect(handlers.onMissing).toHaveBeenCalledTimes(1);
  rerender({
    target,
    sessionId: "talk",
    items: [{ id: "m1" }, { id: "m2" }],
    olderCursor: null,
    loadingEarlier: false,
  });
  expect(handlers.onMissing).toHaveBeenCalledTimes(1);
  expect(handlers.jumpToMessage).not.toHaveBeenCalled();
});

it("stops when the researcher opens another conversation or a page keeps failing", () => {
  const { rerender } = enter({
    target,
    sessionId: "talk",
    items: [],
    olderCursor: older,
    loadingEarlier: false,
  });
  expect(handlers.loadEarlier).toHaveBeenCalledTimes(1);
  rerender({
    target,
    sessionId: "other",
    items: [],
    olderCursor: older,
    loadingEarlier: false,
  });
  rerender({
    target,
    sessionId: "talk",
    items: [{ id: "found" }],
    olderCursor: null,
    loadingEarlier: false,
  });
  expect(handlers.jumpToMessage).not.toHaveBeenCalled();

  // A new entry for the same message starts again. A read that fails leaves
  // the cursor where it was; after a few attempts the entry gives up.
  const again = { ...target };
  rerender({
    target: again,
    sessionId: "talk",
    items: [],
    olderCursor: older,
    loadingEarlier: false,
  });
  for (let attempt = 0; attempt < 4; attempt++) {
    rerender({
      target: again,
      sessionId: "talk",
      items: [],
      olderCursor: older,
      loadingEarlier: true,
    });
    rerender({
      target: again,
      sessionId: "talk",
      items: [],
      olderCursor: older,
      loadingEarlier: false,
    });
  }
  expect(handlers.loadEarlier).toHaveBeenCalledTimes(1 + 3);
  expect(handlers.onMissing).not.toHaveBeenCalled();
});

it("does nothing for an entry that names no message", () => {
  enter({
    target: { page: "workspace", sessionId: "talk" },
    sessionId: "talk",
    items: [],
    olderCursor: older,
    loadingEarlier: false,
  });
  expect(handlers.loadEarlier).not.toHaveBeenCalled();
  expect(handlers.onMissing).not.toHaveBeenCalled();
});
