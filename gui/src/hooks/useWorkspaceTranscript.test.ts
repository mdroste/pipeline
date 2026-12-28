import { act, renderHook, waitFor } from "@testing-library/react";
import { useState } from "react";
import { expect, it, vi } from "vitest";
import useWorkspaceTranscript from "./useWorkspaceTranscript";
import type {
  ConversationSnapshot,
  TranscriptItem,
} from "../lib/workbench/sessionTypes";
const mocks = vi.hoisted(() => ({
  transcriptPage: vi.fn(),
  messageWindow: vi.fn(),
}));
vi.mock("../lib/workbench/conversationClient", () => ({
  conversationClient: mocks,
}));
// Paging does not depend on the window's size; these pages are 200 long.
vi.mock("../lib/workspaceTranscript", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../lib/workspaceTranscript")>()),
  TRANSCRIPT_OPENING: 200,
  TRANSCRIPT_WINDOW: 200,
  TRANSCRIPT_LIMIT: 600,
}));
const following = { current: true };
const items = (start: number): TranscriptItem[] =>
  Array.from({ length: 200 }, (_, i) => ({
    id: String(start + i),
    providerItemId: String(start + i),
    turnId: null,
    itemKind: "agentMessage",
    payload: { text: String(start + i) },
    isFinal: true,
    createdAt: "now",
    updatedAt: "now",
  }));
const initial = {
  session: { id: "A" },
  items: items(200),
  olderCursor: { createdAt: "now", id: "200" },
} as ConversationSnapshot;
it("fetches older pages on demand and extends the window above what is shown", async () => {
  mocks.transcriptPage.mockResolvedValue({ items: items(0), nextCursor: null });
  const { result } = renderHook(() => {
    const [snapshot, setSnapshot] = useState<ConversationSnapshot | null>(
      initial,
    );
    return {
      ...useWorkspaceTranscript(snapshot, setSnapshot, vi.fn(), following),
      snapshot,
      setSnapshot,
    };
  });
  expect(result.current.renderedItems[0].id).toBe("200");
  expect(mocks.transcriptPage).not.toHaveBeenCalled();
  await act(async () => {
    await result.current.loadEarlier();
  });
  // The earlier page joins the window; the messages already shown stay.
  expect(result.current.renderedItems.length).toBe(400);
  expect(result.current.renderedItems[0].id).toBe("0");
  expect(result.current.renderedItems[399].id).toBe("399");
  expect(result.current.snapshot!.olderCursor).toBeNull();
  act(() => result.current.showLatest());
  expect(result.current.renderedItems[0].id).toBe("200");
});

it("trims the far end once the window passes its limit, and extends back toward the newest", async () => {
  const many = {
    ...initial,
    items: [...items(0), ...items(200), ...items(400), ...items(600)],
    olderCursor: null,
  } as ConversationSnapshot;
  const { result } = renderHook(() => {
    const [snapshot, setSnapshot] = useState<ConversationSnapshot | null>(many);
    return useWorkspaceTranscript(snapshot, setSnapshot, vi.fn(), following);
  });
  expect(result.current.renderedItems[0].id).toBe("600");
  for (let step = 0; step < 3; step += 1)
    await act(() => result.current.loadEarlier());
  // At most three steps stay mounted: the newest were trimmed.
  expect(result.current.renderedItems).toHaveLength(600);
  expect(result.current.renderedItems[0].id).toBe("0");
  expect(result.current.transcriptEnd).toBe(600);
  act(() => result.current.showNewer());
  expect(result.current.renderedItems).toHaveLength(600);
  expect(result.current.renderedItems[0].id).toBe("200");
  expect(result.current.transcriptEnd).toBe(800);
  act(() => result.current.showAround(10));
  expect(result.current.renderedItems).toHaveLength(200);
  expect(result.current.renderedItems.some((item) => item.id === "10")).toBe(
    true,
  );
});
it("does not append an older page to a refreshed or different conversation", async () => {
  let resolve!: (v: any) => void;
  mocks.transcriptPage.mockImplementation(
    () =>
      new Promise((r) => {
        resolve = r;
      }),
  );
  const { result } = renderHook(() => {
    const [snapshot, setSnapshot] = useState<ConversationSnapshot | null>(
      initial,
    );
    return {
      ...useWorkspaceTranscript(snapshot, setSnapshot, vi.fn(), following),
      snapshot,
      setSnapshot,
    };
  });
  let pending!: Promise<void>;
  act(() => {
    pending = result.current.loadEarlier();
  });
  act(() =>
    result.current.setSnapshot({
      ...initial,
      session: { ...initial.session, id: "B" },
    }),
  );
  await act(async () => {
    resolve({ items: items(0), nextCursor: null });
    await pending;
  });
  expect(result.current.snapshot!.items.length).toBe(200);
  expect(result.current.snapshot!.session.id).toBe("B");
});

it("does not skip a boundary message when a page includes tool items", async () => {
  mocks.transcriptPage.mockResolvedValue({ items: items(0), nextCursor: null });
  const short = { ...initial, items: items(200).slice(1) };
  const { result } = renderHook(() => {
    const [snapshot, setSnapshot] = useState<ConversationSnapshot | null>(
      short,
    );
    return useWorkspaceTranscript(snapshot, setSnapshot, vi.fn(), following);
  });
  const seen = new Set(result.current.renderedItems.map((i) => i.id));
  await act(async () => {
    await result.current.loadEarlier();
  });
  result.current.renderedItems.forEach((i) => seen.add(i.id));
  await act(async () => {
    await result.current.loadEarlier();
  });
  result.current.renderedItems.forEach((i) => seen.add(i.id));
  expect(seen.size).toBe(399);
});

it("reads back past tool-only pages until a message appears", async () => {
  const tool = (id: string) =>
    ({ ...items(1)[0], id, itemKind: "commandExecution" }) as any;
  mocks.transcriptPage
    .mockReset()
    .mockResolvedValueOnce({ items: [tool("t1")], nextCursor: "older" })
    .mockResolvedValueOnce({
      items: items(1).slice(0, 1),
      nextCursor: "oldest",
    });
  const toolsOnly = {
    ...initial,
    items: [tool("t2")],
    olderCursor: "first",
  } as any;
  const { result } = renderHook(() => {
    const [snapshot, setSnapshot] = useState<ConversationSnapshot | null>(
      toolsOnly,
    );
    return useWorkspaceTranscript(snapshot, setSnapshot, vi.fn(), following);
  });
  await waitFor(() => expect(result.current.renderedItems).toHaveLength(1));
  expect(mocks.transcriptPage).toHaveBeenCalledTimes(2);
});

it("fetches the earlier persisted page for outline search without moving the displayed page", async () => {
  mocks.transcriptPage.mockResolvedValue({ items: items(0), nextCursor: null });
  const { result } = renderHook(() => {
    const [snapshot, setSnapshot] = useState<ConversationSnapshot | null>({
      ...initial,
      items: [...items(200), ...items(400)],
    });
    return useWorkspaceTranscript(snapshot, setSnapshot, vi.fn(), following);
  });
  await act(() => result.current.loadEarlier("outline"));
  expect(result.current.renderedItems[0].id).toBe("400");
  expect(result.current.allRenderedItems[0].id).toBe("0");
});

it("keeps what is being read in place as newer messages arrive", () => {
  const reading = { current: true };
  const loaded = [...items(0), ...items(200)];
  const { result } = renderHook(() => {
    const [snapshot, setSnapshot] = useState<ConversationSnapshot | null>({
      ...initial,
      items: loaded,
      olderCursor: null,
    });
    return {
      ...useWorkspaceTranscript(snapshot, setSnapshot, vi.fn(), reading),
      setSnapshot,
    };
  });
  let arrived = loaded;
  const arrive = (start: number, count: number) => {
    arrived = [...arrived, ...items(start).slice(0, count)];
    act(() =>
      result.current.setSnapshot((old) => ({ ...old!, items: arrived })),
    );
  };
  const shown = () => [
    result.current.renderedItems[0].id,
    result.current.renderedItems.at(-1)!.id,
  ];
  expect(shown()).toEqual(["200", "399"]);
  // Following: the window moves along, and the oldest leaves it.
  arrive(400, 2);
  expect(shown()).toEqual(["202", "401"]);
  // Reading further up: the new ones join below.
  reading.current = false;
  arrive(600, 3);
  expect(shown()).toEqual(["202", "602"]);
  // Past the limit the newest are left out, not what is being read.
  arrive(1000, 200);
  arrive(1200, 200);
  arrive(1400, 200);
  expect(result.current.renderedItems).toHaveLength(600);
  expect(shown()[0]).toBe("202");
  expect(result.current.transcriptEnd).toBeLessThan(arrived.length);
  const before = shown();
  arrive(1600, 5);
  expect(shown()).toEqual(before);
});

it("seeks once, evicts distant pages in both directions and keeps the refreshed live tail", async () => {
  mocks.messageWindow
    .mockReset()
    .mockImplementation(async (_session, position) => {
      const start = position.target
        ? Number(position.target)
        : position.before
          ? Number(position.before.id) - 200
          : Number(position.after.id) + 1;
      return {
        items: items(start),
        nextCursor: { createdAt: "now", id: String(start + 199) },
      };
    });
  const reading = { current: false };
  const { result } = renderHook(() => {
    const [snapshot, setSnapshot] = useState<ConversationSnapshot | null>({
      ...initial,
      items: items(12000),
    });
    return {
      ...useWorkspaceTranscript(snapshot, setSnapshot, vi.fn(), reading),
      snapshot,
      setSnapshot,
    };
  });
  const missing = vi.fn();
  await act(() => result.current.locateMessage("1000", () => true, missing));
  expect(mocks.messageWindow).toHaveBeenCalledTimes(1);
  expect(missing).not.toHaveBeenCalled();
  expect(result.current.renderedItems[0].id).toBe("1000");
  act(() => result.current.setSnapshot({ ...initial, items: items(12200) }));
  expect(result.current.renderedItems[0].id).toBe("1000");
  for (let i = 0; i < 5; i++) {
    await act(() => result.current.loadEarlier());
    expect(result.current.allRenderedItems.length).toBeLessThanOrEqual(600);
  }
  expect(result.current.renderedItems[0].id).toBe("0");
  await act(async () => result.current.showNewer());
  expect(mocks.messageWindow).toHaveBeenLastCalledWith("A", {
    after: { id: "599", createdAt: "now" },
  });
  expect(result.current.allRenderedItems.length).toBe(600);
  expect(result.current.renderedItems[0].id).toBe("200");
  act(() => result.current.showLatest());
  expect(result.current.renderedItems[0].id).toBe("12200");
  expect(result.current.snapshot?.items).toHaveLength(200);
});

it("ignores a stale result and leaves no history behind after a missing seek", async () => {
  mocks.messageWindow
    .mockReset()
    .mockResolvedValueOnce({ items: items(0), nextCursor: null })
    .mockResolvedValueOnce({ items: [], nextCursor: null });
  const { result } = renderHook(() =>
    useWorkspaceTranscript(initial, vi.fn(), vi.fn(), { current: true }),
  );
  const missing = vi.fn();
  await act(() => result.current.locateMessage("0", () => false, missing));
  expect(result.current.browsingHistory).toBe(false);
  await act(() => result.current.locateMessage("missing", () => true, missing));
  expect(missing).toHaveBeenCalledOnce();
  expect(mocks.messageWindow).toHaveBeenCalledTimes(2);
  expect(result.current.browsingHistory).toBe(false);
});
