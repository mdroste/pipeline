import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { appEvents } from "../lib/appEvents";
import useConversationIndex from "./useConversationIndex";

const mocks = vi.hoisted(() => ({
  index: vi.fn(),
  listWorkspaces: vi.fn(),
  listeners: [] as Array<(event: { payload: { kind: string } }) => void>,
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (_name: string, listener: any) => {
    mocks.listeners.push(listener);
    return () => {
      mocks.listeners.splice(mocks.listeners.indexOf(listener), 1);
    };
  }),
}));
vi.mock("../lib/workbench/conversationClient", () => ({
  conversationClient: { index: mocks.index },
}));
vi.mock("../lib/workbench/workspaceClient", () => ({
  workspaceClient: { listWorkspaces: mocks.listWorkspaces },
}));

const session = (id: string, updatedAt: string) => ({ id, updatedAt });

beforeEach(() => {
  vi.clearAllMocks();
  mocks.listeners.length = 0;
  mocks.listWorkspaces.mockResolvedValue({ workspaces: [] });
  mocks.index.mockImplementation(
    async (_archived, _unfiled, _query, _palette, cursor) =>
      cursor
        ? {
            items: [
              { session: session("older", "2026-01-01"), projectName: null },
            ],
            nextCursor: null,
          }
        : {
            items: [
              { session: session("newest", "2026-02-01"), projectName: null },
            ],
            nextCursor: { updatedAt: "2026-02-01", id: "newest" },
          },
  );
});

it("continues from the cursor when older chats are requested", async () => {
  const { result } = renderHook(() => useConversationIndex());
  await waitFor(() => expect(result.current.loading).toBe(false));
  act(() => result.current.loadMore());
  await waitFor(() => expect(result.current.conversations.length).toBe(2));
  expect(result.current.conversations.map(({ session }) => session.id)).toEqual(
    ["newest", "older"],
  );
});

it("stops at the newest page for a caller that shows only those", async () => {
  const { result } = renderHook(() => useConversationIndex());
  await waitFor(() => expect(result.current.loading).toBe(false));
  expect(result.current.conversations.map(({ session }) => session.id)).toEqual(
    ["newest"],
  );
  expect(mocks.index).toHaveBeenCalledTimes(1);
});

const reads = () => mocks.index.mock.calls.length;
const ids = (rows: Array<{ session: { id: string } }>) =>
  rows.map(({ session }) => session.id);

it("keeps the pages added with Load more when the list reads again", async () => {
  const { result, unmount } = renderHook(() => useConversationIndex());
  await waitFor(() => expect(mocks.listeners).toHaveLength(1));
  await waitFor(() => expect(result.current.loading).toBe(false));
  act(() => result.current.loadMore());
  await waitFor(() => expect(result.current.conversations).toHaveLength(2));
  const before = reads();
  act(() => mocks.listeners[0]({ payload: { kind: "turnCompleted" } }));
  // Both pages are read again from the start before the list is replaced.
  await waitFor(() => expect(reads()).toBe(before + 2));
  await waitFor(() => expect(result.current.loading).toBe(false));
  expect(mocks.index.mock.calls.slice(before).map((call) => call[4])).toEqual([
    null,
    { updatedAt: "2026-02-01", id: "newest" },
  ]);
  expect(ids(result.current.conversations)).toEqual(["newest", "older"]);
  expect(result.current.more).toBe(false);
  unmount();
});

it("starts from the first page again when the filters change", async () => {
  const { result, rerender } = renderHook(
    ({ archived }) => useConversationIndex({ archived }),
    { initialProps: { archived: false } },
  );
  await waitFor(() => expect(result.current.loading).toBe(false));
  act(() => result.current.loadMore());
  await waitFor(() => expect(result.current.conversations).toHaveLength(2));
  const before = reads();
  rerender({ archived: true });
  await waitFor(() => expect(result.current.loading).toBe(false));
  expect(reads()).toBe(before + 1);
  expect(ids(result.current.conversations)).toEqual(["newest"]);
});

it("keeps the loaded rows and reports a failed Load more beside the control", async () => {
  const firstPage = mocks.index.getMockImplementation()!;
  const { result } = renderHook(() => useConversationIndex());
  await waitFor(() => expect(result.current.loading).toBe(false));
  mocks.index.mockImplementationOnce(async () => {
    throw new Error("The conversation list could not be read.");
  });
  act(() => result.current.loadMore());
  await waitFor(() =>
    expect(result.current.moreError).toBe(
      "The conversation list could not be read.",
    ),
  );
  expect(result.current.loading).toBe(false);
  expect(result.current.error).toBeNull();
  expect(ids(result.current.conversations)).toEqual(["newest"]);
  // The same control tries the same page again.
  expect(result.current.more).toBe(true);
  mocks.index.mockImplementation(firstPage);
  act(() => result.current.loadMore());
  await waitFor(() => expect(result.current.conversations).toHaveLength(2));
  expect(result.current.moreError).toBeNull();
  expect(mocks.index.mock.calls.at(-1)?.[4]).toEqual({
    updatedAt: "2026-02-01",
    id: "newest",
  });
});

it.each(["sessionTitleUpdated", "turnCompleted"])(
  "reads the list again after %s",
  async (kind) => {
    const { result, unmount } = renderHook(() => useConversationIndex());
    await waitFor(() => expect(mocks.listeners).toHaveLength(1));
    await waitFor(() => expect(result.current.loading).toBe(false));
    const before = reads();
    act(() => mocks.listeners[0]({ payload: { kind } }));
    await waitFor(() => expect(reads()).toBeGreaterThan(before));
    unmount();
  },
);

it("reads the list again after a conversation changes here", async () => {
  const { result, unmount } = renderHook(() => useConversationIndex());
  await waitFor(() => expect(result.current.loading).toBe(false));
  mocks.index.mockImplementation(async () => ({
    items: [{ session: session("renamed", "2026-03-01"), projectName: null }],
    nextCursor: null,
  }));
  act(() => appEvents.emit("conversations-changed", {}));
  await waitFor(() =>
    expect(result.current.conversations[0]?.session.id).toBe("renamed"),
  );
  unmount();
});

it("ignores other events and stops listening when closed", async () => {
  const { result, unmount } = renderHook(() => useConversationIndex());
  await waitFor(() => expect(mocks.listeners).toHaveLength(1));
  await waitFor(() => expect(result.current.loading).toBe(false));
  const before = reads();
  act(() => mocks.listeners[0]({ payload: { kind: "agentMessageDelta" } }));
  unmount();
  await waitFor(() => expect(mocks.listeners).toHaveLength(0));
  act(() => appEvents.emit("conversations-changed", {}));
  expect(reads()).toBe(before);
});

it("keeps a limited Home request separate from the full conversation list", async () => {
  const { result } = renderHook(() => ({
    home: useConversationIndex({ limit: 3 }),
    list: useConversationIndex(),
  }));
  await waitFor(() =>
    expect(result.current.home.loading || result.current.list.loading).toBe(
      false,
    ),
  );
  expect(mocks.index).toHaveBeenCalledTimes(2);
  expect(mocks.index.mock.calls.map((call) => call[6])).toEqual([3, undefined]);
});
