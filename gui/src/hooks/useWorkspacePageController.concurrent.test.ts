import { renderHook, act, waitFor } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { useWorkspacePageController } from "./useWorkspacePageController";
import type { EventCallback } from "@tauri-apps/api/event";
import type { ActiveTurn, WorkbenchEvent } from "../lib/workbench/runtimeTypes";

const events = await vi.hoisted(async () => {
  const { nativeEventHarness } = await import("../test/nativeEventHarness");
  return nativeEventHarness<WorkbenchEvent>();
});
const mocks = vi.hoisted(() => ({
  activeTurns: vi.fn(),
  listWorkspaces: vi.fn(),
  pendingRequests: vi.fn(),
  connectCodex: vi.fn(),
  accountState: vi.fn(),
  listSessions: vi.fn(),
  conversationSnapshot: vi.fn(),
  sessionSnapshot: vi.fn(),
  reconcileSession: vi.fn(),
  updateSession: vi.fn(),
  sendTurn: vi.fn(),
  interruptTurn: vi.fn(),
}));
vi.mock("../lib/workbench/workspaceClient", () => ({ workspaceClient: mocks }));
vi.mock("../lib/workbench/conversationClient", () => ({
  conversationClient: mocks,
}));
vi.mock("../lib/workbench/runtimeClient", () => ({ runtimeClient: mocks }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (name: string, cb: EventCallback<WorkbenchEvent>) => {
    if (name !== "workbench:event") return () => {};
    const registered = events.register(cb);
    events.ready();
    return registered;
  }),
}));

const emit = async (payload: WorkbenchEvent) => {
  await act(async () => {
    events.emit(payload);
  });
};
const settle = () =>
  act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 20));
  });

const conversation = (id: string) => ({
  workspace: null,
  session: {
    id,
    title: `Conversation ${id}`,
    workspaceId: null,
    paperId: null,
    presetId: null,
    overrides: {},
    draft: "",
    revision: 1,
    archivedAt: null,
    createdAt: "now",
    updatedAt: "now",
  },
  sequence: 1,
  activeBinding: { id: `binding-${id}`, providerThreadId: `thread-${id}` },
  turns: [],
  items: [],
});
let saved: Record<string, ReturnType<typeof conversation>>;
/** The host's running turns: each conversation's own, on its own connection. */
let host: ActiveTurn[];
const running = (id: string, epoch: number): ActiveTurn => ({
  sessionId: id,
  title: `Conversation ${id}`,
  threadId: `thread-${id}`,
  turnId: `turn-${id}`,
  epoch,
  setup: false,
  runtime: "codex",
  automated: false,
  composer: true,
});

beforeEach(() => {
  vi.clearAllMocks();
  events.reset();
  localStorage.clear();
  host = [];
  saved = { A: conversation("A"), B: conversation("B") };
  mocks.listWorkspaces.mockResolvedValue({ workspaces: [] });
  mocks.pendingRequests.mockResolvedValue([]);
  mocks.connectCodex.mockResolvedValue({});
  mocks.accountState.mockResolvedValue({ status: "signedOut" });
  mocks.activeTurns.mockImplementation(async () => host);
  mocks.listSessions.mockImplementation(async () => ({
    sessions: Object.values(saved).map((item) => item.session),
  }));
  mocks.reconcileSession.mockResolvedValue(false);
  mocks.conversationSnapshot.mockImplementation(
    async (id: string) => saved[id],
  );
  mocks.sessionSnapshot.mockImplementation(async (id: string) => saved[id]);
  mocks.updateSession.mockImplementation(async (request: any) => ({
    record: { ...saved[request.sessionId].session, ...request, revision: 2 },
    sequence: 2,
  }));
  mocks.interruptTurn.mockResolvedValue(undefined);
});

/** Opens A and sends there, then opens B and sends there too. */
async function twoResponses() {
  localStorage.setItem("pipeline.workspace.sessionId", "A");
  const hook = renderHook(() => useWorkspacePageController({}));
  const { result } = hook;
  await waitFor(() =>
    expect(result.current.conversation.snapshot?.session.id).toBe("A"),
  );
  await settle();
  for (const [id, epoch] of [
    ["A", 1],
    ["B", 2],
  ] as const) {
    if (id === "B") {
      await act(async () => await result.current.navigation.selectSession(id));
      await waitFor(() =>
        expect(result.current.conversation.snapshot?.session.id).toBe(id),
      );
      await settle();
    }
    mocks.sendTurn.mockImplementationOnce(async () => {
      host = [...host, running(id, epoch)];
      return { epoch, threadId: `thread-${id}`, turnId: `turn-${id}` };
    });
    act(() => result.current.persistence.editDraft(`Question for ${id}`));
    await act(async () => {
      await result.current.conversation.send();
    });
    expect(result.current.feedback.error).toBeNull();
    expect(result.current.conversation.active).toEqual({
      threadId: `thread-${id}`,
      turnId: `turn-${id}`,
    });
  }
  await emit({ epoch: 0, kind: "activeTurnChanged" });
  return hook;
}

it("sends in a second conversation while the first is still responding", async () => {
  const { result, unmount } = await twoResponses();
  expect(mocks.sendTurn).toHaveBeenCalledTimes(2);
  expect(
    mocks.sendTurn.mock.calls.map(([request]) => request.sessionId),
  ).toEqual(["A", "B"]);
  expect([...result.current.conversation.runningSessions].sort()).toEqual([
    "A",
    "B",
  ]);
  // Only an approval or an automation here asks for anything.
  expect(result.current.conversation.backgroundNotices).toEqual([]);
  expect(result.current.conversation.activity).toMatchObject([
    { sessionId: "A", waiting: 0 },
  ]);
  unmount();
});

it("stops only the conversation on screen and leaves the other responding", async () => {
  const { result, unmount } = await twoResponses();
  await act(async () => {
    await result.current.conversation.stopCurrent();
  });
  expect(mocks.interruptTurn).toHaveBeenCalledTimes(1);
  expect(mocks.interruptTurn).toHaveBeenCalledWith("thread-B", "turn-B");
  host = host.filter((turn) => turn.sessionId !== "B");
  await emit({
    epoch: 2,
    kind: "turnCompleted",
    threadId: "thread-B",
    turnId: "turn-B",
    status: "interrupted",
  });
  await waitFor(() => expect(result.current.conversation.active).toBeNull());
  expect(result.current.conversation.notice).toBe("Response stopped.");
  expect([...result.current.conversation.runningSessions]).toEqual(["A"]);

  // A's answer still reaches A when the researcher goes back to it.
  await emit({
    epoch: 1,
    kind: "agentMessageDelta",
    threadId: "thread-A",
    turnId: "turn-A",
    itemId: "agent-A",
    delta: "A's answer",
  });
  await act(async () => await result.current.navigation.selectSession("A"));
  await waitFor(() =>
    expect(result.current.conversation.active).toEqual({
      threadId: "thread-A",
      turnId: "turn-A",
    }),
  );
  expect(result.current.conversation.streamStore.get()).toBe("A's answer");
  unmount();
});

it("ends only the response whose connection closed", async () => {
  const { result, unmount } = await twoResponses();
  host = host.filter((turn) => turn.sessionId !== "A");
  await emit({ epoch: 1, kind: "connectionClosed" });
  await settle();
  // B, on screen, keeps responding on its own connection.
  expect(result.current.conversation.active).toEqual({
    threadId: "thread-B",
    turnId: "turn-B",
  });
  expect(result.current.feedback.error).toBeNull();
  expect([...result.current.conversation.runningSessions]).toEqual(["B"]);
  // A's problem waits for the researcher in A.
  await act(async () => await result.current.navigation.selectSession("A"));
  await waitFor(() =>
    expect(result.current.feedback.error).toBe(
      "The connection to the assistant closed before the response finished.",
    ),
  );
  unmount();
});
