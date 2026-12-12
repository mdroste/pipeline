import { act, renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import useMessageSearch from "./useMessageSearch";
import type {
  MessageSearchHit,
  MessageSearchPage,
} from "../lib/workbench/messageSearchClient";

const mocks = vi.hoisted(() => ({ search: vi.fn() }));
vi.mock("../lib/workbench/messageSearchClient", () => ({
  messageSearchClient: { search: mocks.search },
}));

const hit = (itemId: string): MessageSearchHit => ({
  sessionId: "talk",
  sessionTitle: "Standard errors",
  workspaceId: "trade",
  projectName: "Trade paper",
  itemId,
  speaker: "assistant",
  runtime: "claude",
  createdAt: "2026-03-01T09:00:05Z",
  excerpt: "clustered by firm",
});
const cursor = { updatedAt: "2026-03-01", sessionId: "talk", item: null };
const page = (
  ids: string[],
  more: boolean,
  conversations = 1,
): MessageSearchPage => ({
  hits: ids.map(hit),
  nextCursor: more ? cursor : null,
  conversations,
  messages: ids.length,
});

beforeEach(() => {
  vi.clearAllMocks();
});
afterEach(() => vi.useRealTimers());

it("searches the scope for the phrase and reads older messages on request", async () => {
  mocks.search
    .mockResolvedValueOnce(page(["newest"], true, 50))
    .mockResolvedValueOnce(page(["older"], false, 3));
  const { result } = renderHook(() =>
    useMessageSearch("  clustered ", "All types", "trade"),
  );
  await waitFor(() => expect(result.current.entries).toHaveLength(1));
  expect(mocks.search).toHaveBeenCalledWith(
    "clustered",
    "trade",
    null,
    20,
    expect.any(AbortSignal),
  );
  expect(result.current.conversations).toBe(50);
  expect(result.current.more).toBe(true);
  expect(result.current.entries[0]).toMatchObject({
    sessionId: "talk",
    messageId: "newest",
    matchedQuery: "clustered",
  });

  act(() => result.current.loadMore());
  expect(result.current.loading).toBe(true);
  await waitFor(() => expect(result.current.entries).toHaveLength(2));
  expect(mocks.search).toHaveBeenLastCalledWith(
    "clustered",
    "trade",
    cursor,
    20,
    expect.any(AbortSignal),
  );
  expect(result.current.entries.map((entry) => entry.messageId)).toEqual([
    "newest",
    "older",
  ]);
  expect(result.current.conversations).toBe(53);
  expect(result.current.more).toBe(false);
  expect(result.current.loading).toBe(false);
});

it("reads nothing for short phrases or other result types", async () => {
  vi.useFakeTimers();
  const { result, rerender } = renderHook(
    ({ query, kind }) => useMessageSearch(query, kind, null),
    { initialProps: { query: "x", kind: "All types" } },
  );
  await act(() => vi.advanceTimersByTimeAsync(400));
  expect(result.current.valid).toBe(false);
  rerender({ query: "clustered", kind: "Documents" });
  await act(() => vi.advanceTimersByTimeAsync(400));
  expect(result.current.enabled).toBe(false);
  expect(result.current.loading).toBe(false);
  expect(mocks.search).not.toHaveBeenCalled();
});

it("drops the results of a phrase that has since changed", async () => {
  vi.useFakeTimers();
  let finish!: (value: MessageSearchPage) => void;
  mocks.search.mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        finish = resolve;
      }),
  );
  mocks.search.mockResolvedValue(page(["second"], false));
  const { result, rerender } = renderHook(
    ({ query }) => useMessageSearch(query, "Messages", null),
    { initialProps: { query: "first" } },
  );
  await act(() => vi.advanceTimersByTimeAsync(300));
  expect(mocks.search).toHaveBeenCalledTimes(1);
  rerender({ query: "second" });
  expect(mocks.search.mock.calls[0][4].aborted).toBe(true);
  expect(result.current.entries).toEqual([]);
  expect(result.current.loading).toBe(true);
  await act(async () => finish(page(["first"], false)));
  await act(() => vi.advanceTimersByTimeAsync(300));
  expect(mocks.search).toHaveBeenCalledTimes(2);
  expect(mocks.search).toHaveBeenLastCalledWith(
    "second",
    null,
    null,
    20,
    expect.any(AbortSignal),
  );
  expect(result.current.entries.map((entry) => entry.messageId)).toEqual([
    "second",
  ]);
});

it("reports a failed search and searches again on retry", async () => {
  mocks.search
    .mockRejectedValueOnce(new Error("store busy"))
    .mockResolvedValue(page(["found"], false));
  const { result } = renderHook(() =>
    useMessageSearch("clustered", "All types", null),
  );
  await waitFor(() => expect(result.current.failed).toBe(true));
  expect(result.current.entries).toEqual([]);
  act(() => result.current.retry());
  expect(result.current.failed).toBe(false);
  await waitFor(() => expect(result.current.entries).toHaveLength(1));
});
