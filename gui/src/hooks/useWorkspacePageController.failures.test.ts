import { openDraft } from "../test/openDraft";
import { renderHook, act, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useWorkspacePageController } from "./useWorkspacePageController";
import { useUnsavedText } from "../lib/unsavedText";
import { createWorkspacePageFixture } from "../test/workspacePageFixture";
import type { Workspace } from "../lib/workbench/sessionTypes";

const mocks = vi.hoisted(() => ({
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
  activeTurns: vi.fn(),
  notify: vi.fn(),
  confirmDialog: vi.fn(),
  deleteSession: vi.fn(),
  moveSession: vi.fn(),
  resolveServerRequest: vi.fn(),
  listeners: [] as any[],
}));
vi.mock("../lib/workbench/workspaceClient", () => ({ workspaceClient: mocks }));
vi.mock("../lib/workbench/conversationClient", () => ({
  conversationClient: mocks,
}));
vi.mock("../lib/workbench/runtimeClient", () => ({ runtimeClient: mocks }));
vi.mock("../components/DialogService", () => ({
  notify: mocks.notify,
  confirmDialog: mocks.confirmDialog,
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (name: string, cb: any) => {
    if (name === "workbench:event") mocks.listeners.push(cb);
    return () => {};
  }),
}));
const fixture = createWorkspacePageFixture(mocks);

const make = (id: string) => ({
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
type Result = {
  current: ReturnType<typeof useWorkspacePageController>;
};
const emit = async (payload: Record<string, unknown>) => {
  await act(async () => {
    for (const cb of mocks.listeners) cb({ payload });
  });
};
const open = async (result: Result, id: string) => {
  await act(async () => await result.current.navigation.selectSession(id));
  await waitFor(() =>
    expect(result.current.conversation.snapshot?.session.id).toBe(id),
  );
};
const type = (result: Result, text: string) =>
  act(() => result.current.persistence.editDraft(text));

beforeEach(() => {
  mocks.listeners.length = 0;
  const snaps: Record<string, ReturnType<typeof make>> = {
    A: make("A"),
    B: make("B"),
  };
  fixture.reset(() => snaps.A);
  localStorage.setItem("pipeline.workspace.sessionId", "A");
  mocks.activeTurns.mockResolvedValue([]);
  mocks.listSessions.mockResolvedValue({
    sessions: [snaps.A.session, snaps.B.session],
  });
  mocks.conversationSnapshot.mockImplementation(
    async (id: string) => snaps[id],
  );
  mocks.sessionSnapshot.mockImplementation(async (id: string) => snaps[id]);
  mocks.updateSession.mockImplementation(async (r: any) => ({
    record: { ...snaps[r.sessionId].session, ...r, revision: 2 },
    sequence: 2,
  }));
  mocks.sendTurn.mockResolvedValue({
    epoch: 1,
    threadId: "thread-A",
    turnId: "turn-1",
  });
});

async function mount() {
  const hook = renderHook(() => useWorkspacePageController({}));
  await waitFor(() =>
    expect(hook.result.current.conversation.snapshot?.session.id).toBe("A"),
  );
  return hook;
}

it.each(["getItem", "setItem", "removeItem"] as const)(
  "keeps conversations usable when optional storage %s fails",
  async (method) => {
    const spy = vi.spyOn(Storage.prototype, method).mockImplementation(() => {
      throw new DOMException("Storage unavailable", "QuotaExceededError");
    });
    try {
      const entryTarget = { page: "workspace" as const, sessionId: "A" };
      const { result, unmount } = renderHook(() =>
        useWorkspacePageController({ entryTarget }),
      );
      await waitFor(() =>
        expect(result.current.conversation.snapshot?.session.id).toBe("A"),
      );
      type(result, "Keep my draft");
      await open(result, "B");
      expect(mocks.updateSession).toHaveBeenCalledWith(
        expect.objectContaining({ sessionId: "A", draft: "Keep my draft" }),
      );
      unmount();
    } finally {
      spy.mockRestore();
    }
  },
);

it("does not let one failed model save block Send afterwards", async () => {
  const { result, unmount } = await mount();
  mocks.updateSession.mockRejectedValueOnce(new Error("revision conflict"));
  act(() => result.current.persistence.saveSelection("chosen", "high"));
  await waitFor(() =>
    expect(result.current.conversation.error).toContain(
      "Couldn’t save the model selection",
    ),
  );
  await open(result, "B");
  type(result, "A question in another conversation");
  await act(async () => {
    await result.current.sends.send();
  });
  expect(mocks.sendTurn).toHaveBeenCalledWith(
    expect.objectContaining({ sessionId: "B" }),
  );
  expect(result.current.conversation.error).toBeNull();
  unmount();
});

it("does not let a failed draft autosave block Send", async () => {
  const { result, unmount } = await mount();
  mocks.updateSession.mockRejectedValueOnce(new Error("store busy"));
  type(result, "Question");
  await waitFor(() =>
    expect(result.current.conversation.error).toContain(
      "Couldn’t save your draft",
    ),
  );
  await act(async () => {
    await result.current.sends.send();
  });
  expect(mocks.sendTurn).toHaveBeenCalledTimes(1);
  unmount();
});

it("reports a refused send after the researcher left its conversation", async () => {
  const { result, unmount } = await mount();
  let refuse!: (cause: unknown) => void;
  mocks.sendTurn.mockImplementationOnce(
    () => new Promise((_resolve, reject) => (refuse = reject)),
  );
  type(result, "Question");
  let sending!: Promise<unknown>;
  await act(async () => {
    sending = result.current.sends.send();
  });
  await waitFor(() => expect(refuse).toBeDefined());
  await open(result, "B");
  await act(async () => {
    refuse({ code: "turn_not_sent", message: "Sign in to ChatGPT again." });
    await sending;
  });

  // Not on the conversation it doesn't belong to, but announced with a way back.
  expect(result.current.conversation.error).toBeNull();
  expect(mocks.notify).toHaveBeenCalledWith(
    "Message not sent: Sign in to ChatGPT again.",
    "error",
    expect.objectContaining({ label: "Open conversation" }),
  );

  await open(result, "A");
  expect(result.current.conversation.error).toBe(
    "Message not sent: Sign in to ChatGPT again.",
  );
  expect(openDraft(result.current)).toBe("Question");

  // Said once: it does not come back on a later visit.
  await open(result, "B");
  await open(result, "A");
  expect(result.current.conversation.error).toBeNull();
  unmount();
});

it("keeps an unconfirmed send as a draft after the researcher left its conversation", async () => {
  const { result, unmount } = await mount();
  let lose!: (cause: unknown) => void;
  mocks.sendTurn.mockImplementationOnce(
    () => new Promise((_resolve, reject) => (lose = reject)),
  );
  type(result, "Question");
  let sending!: Promise<unknown>;
  await act(async () => {
    sending = result.current.sends.send();
  });
  await waitFor(() => expect(lose).toBeDefined());
  await open(result, "B");
  await act(async () => {
    lose(new Error("connection reset"));
    await sending;
  });
  expect(mocks.notify).toHaveBeenCalledTimes(1);
  await open(result, "A");
  expect(result.current.conversation.error).toContain(
    "Delivery is unconfirmed",
  );
  expect(openDraft(result.current)).toBe("Question");
  unmount();
});

it("treats a message the assistant accepted as received even when recording it fails", async () => {
  const { result, unmount } = await mount();
  mocks.sendTurn.mockRejectedValueOnce({
    code: "accepted_turn_bookkeeping_failed",
    message: "Failed to record the turn.",
    retryable: false,
    recovery: "The native turn was accepted.",
  });
  mocks.activeTurns.mockResolvedValue([
    {
      sessionId: "A",
      title: "Conversation A",
      threadId: "thread-A",
      turnId: "turn-9",
      epoch: 1,
      setup: false,
      runtime: "codex",
      automated: false,
      composer: true,
    },
  ]);
  type(result, "Question");
  // The host saved the draft before sending and never got to clear it.
  const saved = make("A");
  saved.session.draft = "Question";
  mocks.sessionSnapshot.mockResolvedValue(saved);
  await act(async () => {
    await result.current.sends.send();
  });
  const error = result.current.conversation.error ?? "";
  expect(error).toContain("Message received");
  expect(error).toContain("don’t send it again");
  expect(error).not.toContain("Delivery is unconfirmed");
  expect(error).not.toContain("native turn");
  expect(openDraft(result.current)).toBe("");
  // The host's saved draft is cleared too, so reopening can't bring it back.
  expect(mocks.updateSession).toHaveBeenCalledWith(
    expect.objectContaining({ sessionId: "A", draft: "" }),
  );
  expect(localStorage.getItem("pipeline.pendingDraft.A")).toBeNull();
  unmount();
});

const send = async (result: Result) => {
  type(result, "Question");
  await act(async () => {
    await result.current.sends.send();
  });
};

it("names the reason a turn failed", async () => {
  const { result, unmount } = await mount();
  await send(result);
  await emit({
    epoch: 1,
    kind: "turnCompleted",
    threadId: "thread-A",
    turnId: "turn-1",
    status: "failed",
    turn: {
      id: "turn-1",
      status: "failed",
      error: {
        message: "You have reached your usage limit",
        codexErrorInfo: "usageLimitExceeded",
      },
    },
  });
  await waitFor(() =>
    expect(result.current.conversation.error).toBe(
      "The answer failed: You have reached your usage limit.",
    ),
  );
  unmount();
});

it("still says the answer failed when no reason came with it", async () => {
  const { result, unmount } = await mount();
  await send(result);
  await emit({
    epoch: 1,
    kind: "turnCompleted",
    threadId: "thread-A",
    turnId: "turn-1",
    status: "failed",
    turn: { id: "turn-1", status: "failed", error: null },
  });
  expect(result.current.conversation.error).toBe("The answer failed.");
  unmount();
});

it("redraws an approval when its file change arrives after it", async () => {
  const { result, unmount } = await mount();
  await send(result);
  await emit({
    epoch: 1,
    kind: "serverRequest",
    requestId: 3,
    method: "item/fileChange/requestApproval",
    params: { threadId: "thread-A", turnId: "turn-1", itemId: "change-1" },
  });
  const [request] = result.current.activity.requests;
  const before = result.current.activity.requestItem;
  expect(before(request)).toBeNull();
  const item = {
    type: "fileChange",
    id: "change-1",
    changes: [{ path: "paper.tex", kind: { type: "update" }, diff: "-a\n+b" }],
  };
  await emit({
    epoch: 1,
    kind: "itemStarted",
    threadId: "thread-A",
    turnId: "turn-1",
    itemId: "change-1",
    itemKind: "fileChange",
    item,
  });
  // A new lookup means the page drew again with the item.
  expect(result.current.activity.requestItem).not.toBe(before);
  expect(before(request)).toBeNull();
  expect(result.current.activity.requestItem(request)).toEqual(item);
  unmount();
});

const captureFailed =
  "The working copy could not be captured: a file is too large. Its files are retained; refresh before accepting changes.";

it("shows a warning on the conversation whose response raised it, until the next send", async () => {
  const { result, unmount } = await mount();
  await send(result);
  await emit({ epoch: 1, kind: "protocolWarning", message: captureFailed });
  await emit({ epoch: 1, kind: "protocolWarning", message: captureFailed });
  await emit({
    epoch: 1,
    kind: "protocolWarning",
    message: "Ignored response for unknown or expired request 9",
  });
  expect(result.current.conversation.warnings).toEqual([captureFailed]);
  await emit({
    epoch: 1,
    kind: "turnCompleted",
    threadId: "thread-A",
    turnId: "turn-1",
    status: "interrupted",
    turn: { id: "turn-1", status: "interrupted" },
  });
  await waitFor(() => expect(result.current.conversation.active).toBeNull());
  // The stopped-response notice must not take its place.
  expect(result.current.conversation.warnings).toEqual([captureFailed]);
  await send(result);
  expect(result.current.conversation.warnings).toEqual([]);
  unmount();
});

it("reports an accepted turn that fails after the researcher left", async () => {
  const { result, unmount } = await mount();
  await send(result);
  await open(result, "B");
  await emit({
    epoch: 1,
    kind: "turnCompleted",
    threadId: "thread-A",
    turnId: "turn-1",
    status: "failed",
    turn: {
      id: "turn-1",
      status: "failed",
      error: { message: "You have reached your usage limit" },
    },
  });
  const problem = "The answer failed: You have reached your usage limit.";
  await waitFor(() =>
    expect(mocks.notify).toHaveBeenCalledWith(
      problem,
      "error",
      expect.objectContaining({ label: "Open conversation" }),
    ),
  );
  expect(result.current.conversation.error).toBeNull();
  await open(result, "A");
  expect(result.current.conversation.error).toBe(problem);
  unmount();
});

it("does not let a later warning replace a waiting failure", async () => {
  const { result, unmount } = await mount();
  await send(result);
  await open(result, "B");
  await emit({ epoch: 1, kind: "protocolWarning", message: captureFailed });
  await emit({
    epoch: 1,
    kind: "turnCompleted",
    threadId: "thread-A",
    turnId: "turn-1",
    status: "failed",
    turn: { id: "turn-1", status: "failed", error: { message: "It stopped" } },
  });
  const problem = "The answer failed: It stopped.";
  await waitFor(() =>
    expect(mocks.notify).toHaveBeenCalledWith(
      problem,
      "error",
      expect.anything(),
    ),
  );
  await emit({ epoch: 1, kind: "protocolWarning", message: captureFailed });
  await open(result, "A");
  expect(result.current.conversation.error).toBe(problem);
  unmount();
});

it("carries a warning back to a conversation the researcher left", async () => {
  const { result, unmount } = await mount();
  await send(result);
  await open(result, "B");
  await emit({ epoch: 1, kind: "protocolWarning", message: captureFailed });
  expect(result.current.conversation.warnings).toEqual([]);
  expect(mocks.notify).toHaveBeenCalledWith(
    captureFailed,
    "error",
    expect.objectContaining({ label: "Open conversation" }),
  );
  await open(result, "A");
  expect(result.current.conversation.error).toBe(captureFailed);
  unmount();
});

it("announces a warning with no conversation of its own", async () => {
  const { result, unmount } = await mount();
  await emit({ epoch: 1, kind: "protocolWarning", message: captureFailed });
  expect(result.current.conversation.warnings).toEqual([]);
  expect(mocks.notify).toHaveBeenCalledWith(captureFailed, "info");
  unmount();
});

describe("changing another conversation", () => {
  // Open but unlisted, as an archived or older conversation is.
  const unlisted = async () => {
    const hook = await mount();
    const C = make("C");
    mocks.sessionSnapshot.mockImplementation(async (id: string) =>
      id === "C" ? C : make(id),
    );
    mocks.conversationSnapshot.mockImplementation(async (id: string) =>
      id === "C" ? C : make(id),
    );
    mocks.listSessions.mockResolvedValue({
      sessions: [make("A").session],
    });
    mocks.deleteSession.mockResolvedValue(undefined);
    mocks.moveSession.mockResolvedValue(undefined);
    mocks.confirmDialog.mockResolvedValue(true);
    await open(hook.result, "C");
    return hook;
  };
  const stayed = async (result: Result) => {
    await waitFor(() => expect(mocks.listSessions).toHaveBeenCalled());
    expect(result.current.conversation.snapshot?.session.id).toBe("C");
  };

  it("stays on an open conversation the list omits after an archive", async () => {
    const { result, unmount } = await unlisted();
    mocks.listSessions.mockClear();
    await act(async () => {
      await result.current.mutations.archiveSession(make("B").session as any);
    });
    await stayed(result);
    unmount();
  });

  it("stays on an open conversation the list omits after a delete", async () => {
    const { result, unmount } = await unlisted();
    mocks.listSessions.mockClear();
    await act(async () => {
      await result.current.mutations.deleteSession(make("B").session as any);
    });
    await stayed(result);
    unmount();
  });

  it("stays on an open conversation the list omits after a move", async () => {
    const { result, unmount } = await unlisted();
    mocks.listSessions.mockClear();
    await act(async () => {
      await result.current.mutations.moveSession(
        make("B").session as any,
        "project",
      );
    });
    await stayed(result);
    unmount();
  });

  it("still chooses another when the open conversation is the one deleted", async () => {
    const { result, unmount } = await unlisted();
    await act(async () => {
      await result.current.mutations.deleteSession(make("C").session as any);
    });
    await waitFor(() =>
      expect(result.current.conversation.snapshot?.session.id).toBe("A"),
    );
    unmount();
  });
});

describe("with text in the project's views that is not saved", () => {
  const typed = async () => {
    const hook = await mount();
    const text = renderHook(() => useUnsavedText("note", true));
    mocks.confirmDialog.mockReset();
    mocks.moveSession.mockReset().mockResolvedValue(undefined);
    const move = (id: string) =>
      act(async () => {
        await hook.result.current.mutations.moveSession(
          make(id).session as any,
          "project",
        );
      });
    const close = () => {
      text.unmount();
      hook.unmount();
    };
    return { ...hook, move, close };
  };

  it("asks before the open conversation takes the page to another project", async () => {
    const { result, move, close } = await typed();
    mocks.confirmDialog.mockResolvedValueOnce(false);
    await move("A");
    expect(mocks.confirmDialog).toHaveBeenCalledExactlyOnceWith(
      "Your changes to this note haven't been saved and will be lost.",
      expect.objectContaining({ confirmLabel: "Discard changes" }),
    );
    expect(mocks.moveSession).not.toHaveBeenCalled();
    expect(result.current.selection.workspaceId).toBeNull();

    mocks.confirmDialog.mockResolvedValueOnce(true);
    await move("A");
    expect(mocks.moveSession).toHaveBeenCalledOnce();
    expect(result.current.selection.workspaceId).toBe("project");
    close();
  });

  it("moves a conversation that is not open without asking", async () => {
    const { move, close } = await typed();
    await move("B");
    expect(mocks.moveSession).toHaveBeenCalledOnce();
    expect(mocks.confirmDialog).not.toHaveBeenCalled();
    close();
  });

  it("lists a new project without opening it when the text is kept", async () => {
    const { result, close } = await typed();
    const created = { id: "new", name: "New" } as Workspace;
    mocks.confirmDialog.mockResolvedValueOnce(false);
    await act(() => result.current.navigation.projectCreated(created));
    expect(mocks.confirmDialog).toHaveBeenCalledOnce();
    expect(result.current.selection.workspaces).toContainEqual(created);
    expect(result.current.selection.workspaceId).toBeNull();
    expect(result.current.chrome.projectDialog).toBe(false);

    mocks.confirmDialog.mockResolvedValueOnce(true);
    await act(() => result.current.navigation.projectCreated(created));
    expect(result.current.selection.workspaceId).toBe("new");
    close();
  });
});

describe("changing a conversation with none open", () => {
  const closed = async () => {
    const hook = await mount();
    await act(async () => {
      expect(await hook.result.current.navigation.closeSession()).toBe(true);
    });
    expect(hook.result.current.conversation.snapshot).toBeNull();
    mocks.deleteSession.mockResolvedValue(undefined);
    mocks.confirmDialog.mockResolvedValue(true);
    mocks.listSessions.mockClear();
    return hook;
  };
  const stillClosed = async (result: Result) => {
    await waitFor(() => expect(mocks.listSessions).toHaveBeenCalled());
    await act(async () => {});
    expect(result.current.conversation.snapshot).toBeNull();
    expect(result.current.selection.sessionId).toBeNull();
  };

  it("opens nothing after an archive", async () => {
    const { result, unmount } = await closed();
    await act(async () => {
      await result.current.mutations.archiveSession(make("B").session as any);
    });
    await stillClosed(result);
    unmount();
  });

  it("opens nothing after a delete", async () => {
    const { result, unmount } = await closed();
    await act(async () => {
      await result.current.mutations.deleteSession(make("B").session as any);
    });
    await stillClosed(result);
    unmount();
  });
});

it("reports a delete whose local files remain as a completed delete", async () => {
  const { result, unmount } = await mount();
  mocks.confirmDialog.mockResolvedValue(true);
  mocks.deleteSession.mockRejectedValue({
    code: "session_cleanup_pending",
    message: "The conversation was deleted, but its working folder is in use.",
  });
  mocks.listSessions.mockResolvedValue({ sessions: [make("B").session] });
  let deleted: boolean | undefined;
  await act(async () => {
    deleted = await result.current.mutations.deleteSession(
      make("A").session as any,
    );
  });
  expect(deleted).toBe(true);
  await waitFor(() =>
    expect(result.current.conversation.snapshot?.session.id).toBe("B"),
  );
  expect(mocks.notify).toHaveBeenCalledWith(
    "The conversation was deleted, but its working folder is in use.",
    "error",
  );
  unmount();
});

it("keeps an autosave failure off the conversation opened after it", async () => {
  const { result, unmount } = await mount();
  let fail!: (cause: unknown) => void;
  mocks.updateSession.mockImplementationOnce(
    () => new Promise((_resolve, reject) => (fail = reject)),
  );
  type(result, "Half a thought");
  await waitFor(() => expect(fail).toBeDefined());
  mocks.deleteSession.mockResolvedValue(undefined);
  mocks.confirmDialog.mockResolvedValue(true);
  mocks.listSessions.mockResolvedValue({ sessions: [make("B").session] });
  await act(async () => {
    await result.current.mutations.deleteSession(make("A").session as any);
  });
  await waitFor(() =>
    expect(result.current.conversation.snapshot?.session.id).toBe("B"),
  );
  await act(async () => {
    fail({ code: "store_busy", message: "The store is busy." });
  });
  expect(result.current.conversation.error).toBeNull();
  unmount();
});

it("shows a failed approval decision on its own conversation", async () => {
  const { result, unmount } = await mount();
  let fail!: (cause: unknown) => void;
  mocks.resolveServerRequest.mockImplementationOnce(
    () => new Promise((_resolve, reject) => (fail = reject)),
  );
  const request = {
    epoch: 1,
    kind: "serverRequest",
    sessionId: "A",
    requestId: 7,
    method: "item/commandExecution/requestApproval",
    params: { threadId: "thread-A" },
  };
  let deciding!: Promise<void>;
  await act(async () => {
    deciding = result.current.activity.resolve(request as any, {
      decision: "accept",
    });
  });
  await open(result, "B");
  await act(async () => {
    fail({ code: "connection_lost", message: "The connection was lost." });
    await deciding;
  });

  expect(result.current.conversation.error).toBeNull();
  expect(mocks.notify).toHaveBeenCalledWith(
    "The connection was lost.",
    "error",
    expect.objectContaining({ label: "Open conversation" }),
  );
  await open(result, "A");
  expect(result.current.conversation.error).toBe("The connection was lost.");
  unmount();
});

describe("a conversation that failed to load", () => {
  const failedLoad = async (props: Record<string, unknown> = {}) => {
    mocks.conversationSnapshot.mockRejectedValueOnce({
      code: "store_busy",
      message: "The store is busy.",
    });
    const hook = renderHook(
      (next: Record<string, unknown>) => useWorkspacePageController(next),
      { initialProps: props },
    );
    await waitFor(() =>
      expect(hook.result.current.conversation.error).toBe("The store is busy."),
    );
    expect(hook.result.current.conversation.snapshot).toBeNull();
    return hook;
  };
  const loaded = async (result: Result) => {
    await waitFor(() =>
      expect(result.current.conversation.snapshot?.session.id).toBe("A"),
    );
    expect(result.current.conversation.error).toBeNull();
  };

  it("loads again when its row is clicked", async () => {
    const { result, unmount } = await failedLoad();
    await act(async () => await result.current.navigation.selectSession("A"));
    await loaded(result);
    unmount();
  });

  it("loads again when a link opens it", async () => {
    const { result, rerender, unmount } = await failedLoad();
    rerender({
      entryTarget: { page: "workspace", sessionId: "A" },
      entryRequest: 1,
    });
    await loaded(result);
    unmount();
  });

  it("reads nothing again once it is on screen", async () => {
    const { result, unmount } = await mount();
    mocks.conversationSnapshot.mockClear();
    await act(async () => await result.current.navigation.selectSession("A"));
    expect(mocks.conversationSnapshot).not.toHaveBeenCalled();
    unmount();
  });
});
