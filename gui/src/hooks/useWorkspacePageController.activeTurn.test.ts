import { conversation, hostTurn } from "../test/activeTurnFixture";
import { openDraft } from "../test/openDraft";
import { renderHook, act, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useWorkspacePageController } from "./useWorkspacePageController";
import { createWorkspacePageFixture } from "../test/workspacePageFixture";
import { startupRoute } from "../lib/appPreferences";
import { router } from "../lib/router";
import type { EventCallback } from "@tauri-apps/api/event";
import type { WorkbenchEvent } from "../lib/workbench/runtimeTypes";
import type { Workspace } from "../lib/workbench/sessionTypes";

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
const fixture = createWorkspacePageFixture(mocks);

const emit = async (payload: WorkbenchEvent) => {
  await act(async () => {
    events.emit(payload);
  });
};
const settle = () =>
  act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 20));
  });

let saved: Record<string, any>;
const approval = {
  epoch: 1,
  kind: "serverRequest",
  requestId: 9,
  method: "item/commandExecution/requestApproval",
  params: { threadId: "thread-A", turnId: "turn-1", command: "make" },
  sessionId: "A",
};

async function open(id: string) {
  events.reset();
  localStorage.setItem("pipeline.workspace.sessionId", id);
  const hook = renderHook(() => useWorkspacePageController({}));
  await waitFor(() =>
    expect(hook.result.current.conversation.snapshot?.session.id).toBe(id),
  );
  await settle();
  return hook;
}

beforeEach(() => {
  events.reset();
  saved = { A: conversation("A"), B: conversation("B") };
  fixture.reset(() => saved.A);
  mocks.activeTurns.mockResolvedValue([]);
  mocks.listSessions.mockImplementation(async () => ({
    sessions: Object.values(saved).map((item) => item.session),
  }));
  mocks.conversationSnapshot.mockImplementation(
    async (id: string) => saved[id],
  );
  mocks.sessionSnapshot.mockImplementation(async (id: string) => saved[id]);
  mocks.updateSession.mockImplementation(async (request: any) => {
    const current = saved[request.sessionId];
    saved[request.sessionId] = {
      ...current,
      session: {
        ...current.session,
        ...request,
        revision: current.session.revision + 1,
      },
      sequence: current.sequence + 1,
    };
    return {
      record: saved[request.sessionId].session,
      sequence: saved[request.sessionId].sequence,
    };
  });
  mocks.interruptTurn.mockResolvedValue(undefined);
});

it("shows a waiting approval from another conversation after the page remounts", async () => {
  mocks.sendTurn.mockResolvedValueOnce({
    epoch: 1,
    threadId: "thread-A",
    turnId: "turn-1",
  });
  const first = await open("A");
  act(() => first.result.current.persistence.editDraft("Question"));
  await act(async () => {
    await first.result.current.sends.send();
  });
  first.unmount();

  mocks.activeTurns.mockResolvedValue([hostTurn()]);
  mocks.pendingRequests.mockResolvedValue([approval]);
  const { result, unmount } = await open("B");
  expect(result.current.activity.elsewhere[0]).toEqual({
    sessionId: "A",
    title: "Conversation A",
    waiting: 1,
    automated: false,
  });
  expect(result.current.activity.requests).toHaveLength(0);
  unmount();
});

it("counts an approval that arrives while the running conversation is out of view", async () => {
  mocks.activeTurns.mockResolvedValue([hostTurn()]);
  const { result, unmount } = await open("B");
  expect(result.current.activity.elsewhere[0]?.waiting).toBe(0);
  await emit(approval);
  expect(result.current.activity.elsewhere[0]?.waiting).toBe(1);
  await emit({ epoch: 1, kind: "serverRequestResolved", requestId: 9 });
  expect(result.current.activity.elsewhere[0]?.waiting).toBe(0);
  unmount();
});

it("follows the host when a running turn ends in the background", async () => {
  mocks.activeTurns.mockResolvedValue([hostTurn()]);
  const { result, unmount } = await open("B");
  expect(result.current.activity.elsewhere[0]?.sessionId).toBe("A");
  mocks.activeTurns.mockResolvedValue([]);
  await emit({ epoch: 0, kind: "activeTurnChanged" });
  await waitFor(() =>
    expect(result.current.activity.elsewhere[0]).toBeUndefined(),
  );
  unmount();
});

it("reports a busy conversation at once and keeps the message for a later send", async () => {
  // A response in another conversation never refuses a send here.
  mocks.activeTurns.mockResolvedValue([hostTurn()]);
  mocks.sendTurn.mockRejectedValueOnce({
    code: "turn_busy",
    message: "A response is still running in this conversation",
    retryable: true,
  });
  const { result, unmount } = await open("B");
  // The host started a response in B after the page read it.
  mocks.activeTurns.mockResolvedValue([
    hostTurn(),
    hostTurn({
      sessionId: "B",
      title: "Conversation B",
      threadId: "thread-B",
      epoch: 2,
    }),
  ]);
  act(() => result.current.persistence.editDraft("A question for B"));
  await act(async () => {
    await result.current.sends.send();
  });
  expect(mocks.sendTurn).toHaveBeenCalledTimes(1);
  expect(result.current.conversation.error).toBe(
    "Message not sent: a response is still running in this conversation. Send it when that response finishes.",
  );
  expect(openDraft(result.current)).toBe("A question for B");
  expect(result.current.conversation.pendingUser).toBeNull();
  expect(result.current.conversation.submitting).toBe(false);
  expect(result.current.activity.elsewhere[0]?.sessionId).toBe("A");

  // The refused text is an ordinary draft: one later send, one delivery.
  mocks.activeTurns.mockResolvedValue([hostTurn()]);
  await emit({ epoch: 0, kind: "activeTurnChanged" });
  mocks.sendTurn.mockResolvedValueOnce({
    epoch: 1,
    threadId: "thread-B",
    turnId: "turn-2",
  });
  await act(async () => {
    await result.current.sends.send();
  });
  expect(mocks.sendTurn).toHaveBeenCalledTimes(2);
  expect(mocks.sendTurn.mock.lastCall?.[0]).toMatchObject({
    sessionId: "B",
    text: "A question for B",
  });
  expect(openDraft(result.current)).toBe("");
  expect(localStorage.getItem("pipeline.pendingDraft.B")).toBeNull();
  unmount();
});

it("names the automation that refused a send and points at Automations", async () => {
  mocks.activeTurns.mockResolvedValue([]);
  mocks.sendTurn.mockRejectedValueOnce({ code: "turn_busy", message: "Busy" });
  const { result, unmount } = await open("B");
  mocks.activeTurns.mockResolvedValue([
    hostTurn({
      sessionId: "B",
      title: "Conversation B",
      threadId: "thread-B",
      automated: true,
      composer: false,
    }),
  ]);
  act(() => result.current.persistence.editDraft("Later"));
  await act(async () => {
    await result.current.sends.send();
  });
  expect(result.current.activity.notices).toMatchObject([
    { sessionId: "B", automated: true, waiting: 0 },
  ]);
  expect(result.current.conversation.error).toContain(
    "an automation is running in this conversation",
  );
  expect(result.current.conversation.error).toContain("open Automations");
  expect(openDraft(result.current)).toBe("Later");
  unmount();
});

it("explains a busy host when nothing is left running to name", async () => {
  mocks.sendTurn.mockRejectedValueOnce({ code: "turn_busy", message: "Busy" });
  const { result, unmount } = await open("B");
  act(() => result.current.persistence.editDraft("Again"));
  await act(async () => {
    await result.current.sends.send();
  });
  expect(result.current.conversation.error).toBe(
    "Message not sent: Pipeline was busy for a moment. Send it again.",
  );
  expect(openDraft(result.current)).toBe("Again");
  unmount();
});

const unacknowledged = () =>
  hostTurn({ threadId: null, turnId: null, epoch: null, setup: true });

it("keeps an unacknowledged send locked after a remount with no second copy to send", async () => {
  saved.A = conversation("A", "Question");
  mocks.activeTurns.mockResolvedValue([unacknowledged()]);
  const { result, unmount } = await open("A");
  expect(result.current.conversation.submitting).toBe(true);
  expect(result.current.conversation.pendingUser).toBe("Question");
  expect(openDraft(result.current)).toBe("");
  await act(async () => {
    await result.current.sends.send();
  });
  expect(mocks.sendTurn).not.toHaveBeenCalled();

  // Waiting past the autosave delay must not clear the saved copy either.
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 400));
  });
  expect(mocks.updateSession).not.toHaveBeenCalled();
  unmount();
  expect(mocks.updateSession).not.toHaveBeenCalled();
});

it("returns the message when an unacknowledged send fails definitely", async () => {
  saved.A = conversation("A", "Question");
  mocks.activeTurns.mockResolvedValue([unacknowledged()]);
  const { result, unmount } = await open("A");
  mocks.activeTurns.mockResolvedValue([]);
  await emit({
    epoch: 0,
    kind: "activeTurnChanged",
    sessionId: "A",
    sendError: { code: "turn_not_sent", message: "Model unavailable" },
  });
  await waitFor(() => expect(openDraft(result.current)).toBe("Question"));
  expect(result.current.conversation.submitting).toBe(false);
  expect(result.current.conversation.pendingUser).toBeNull();
  await waitFor(() =>
    expect(result.current.conversation.error).toBe(
      "Message not sent: Model unavailable",
    ),
  );
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 400));
  });
  expect(saved.A.session.draft).toBe("Question");
  unmount();
});

it("warns instead of calling an uncertain send unsent after a remount", async () => {
  saved.A = conversation("A", "Question");
  mocks.activeTurns.mockResolvedValue([unacknowledged()]);
  const { result, unmount } = await open("A");
  mocks.activeTurns.mockResolvedValue([]);
  await emit({
    epoch: 0,
    kind: "activeTurnChanged",
    sessionId: "A",
    sendError: { code: "transport_lost", message: "Connection lost" },
  });
  await waitFor(() =>
    expect(result.current.conversation.error).toContain(
      "Delivery is unconfirmed",
    ),
  );
  expect(openDraft(result.current)).toBe("Question");
  expect(mocks.sendTurn).not.toHaveBeenCalled();
  unmount();
});

it("takes over an unacknowledged send once it is accepted, with Stop on the running turn", async () => {
  saved.A = conversation("A", "Question");
  mocks.activeTurns.mockResolvedValue([unacknowledged()]);
  const { result, unmount } = await open("A");
  saved.A = conversation("A", "");
  mocks.activeTurns.mockResolvedValue([hostTurn()]);
  await emit({ epoch: 0, kind: "activeTurnChanged" });
  await waitFor(() =>
    expect(result.current.conversation.active?.turnId).toBe("turn-1"),
  );
  expect(result.current.conversation.submitting).toBe(false);
  expect(openDraft(result.current)).toBe("");
  await act(async () => {
    await result.current.actions.stopCurrent();
  });
  expect(mocks.interruptTurn).toHaveBeenCalledWith("thread-A", "turn-1");

  mocks.activeTurns.mockResolvedValue([]);
  await emit({
    epoch: 1,
    kind: "turnCompleted",
    threadId: "thread-A",
    turnId: "turn-1",
    status: "failed",
  });
  await waitFor(() => expect(result.current.conversation.active).toBeNull());
  await settle();
  expect(openDraft(result.current)).toBe("");
  unmount();
});

it("does not restore a message whose turn finished while setup was ending", async () => {
  saved.A = conversation("A", "Question");
  mocks.activeTurns.mockResolvedValue([unacknowledged()]);
  const { result, unmount } = await open("A");
  // The host cleared the draft on acknowledgement, before it announced the end.
  saved.A = conversation("A", "");
  mocks.activeTurns.mockResolvedValue([]);
  await emit({ epoch: 0, kind: "activeTurnChanged" });
  await waitFor(() =>
    expect(result.current.conversation.submitting).toBe(false),
  );
  expect(openDraft(result.current)).toBe("");
  expect(result.current.conversation.error).toBeNull();
  unmount();
});

it("reaches Stop from the owning conversation when only the host knows the turn", async () => {
  mocks.activeTurns.mockResolvedValue([hostTurn({ setup: true })]);
  const { result, unmount } = await open("A");
  expect(result.current.conversation.active).toEqual({
    threadId: "thread-A",
    turnId: "turn-1",
  });
  await act(async () => {
    await result.current.actions.stopCurrent();
  });
  expect(mocks.interruptTurn).toHaveBeenCalledWith("thread-A", "turn-1");
  unmount();
});

it("leaves the composer alone for a follow-up or automation preparing in this conversation", async () => {
  saved.A = conversation("A", "My unsent note");
  mocks.activeTurns.mockResolvedValue([
    hostTurn({
      threadId: null,
      turnId: null,
      epoch: null,
      setup: true,
      automated: true,
      composer: false,
    }),
  ]);
  const automation = await open("A");
  const { conversation: view, activity } = automation.result.current;
  expect(view.submitting).toBe(false);
  expect(view.pendingUser).toBeNull();
  expect(view.active).toBeNull();
  expect(activity.elsewhere[0]).toMatchObject({
    sessionId: "A",
    automated: true,
  });
  expect(openDraft(automation.result.current)).toBe("My unsent note");
  automation.unmount();

  mocks.activeTurns.mockResolvedValue([
    hostTurn({ threadId: null, turnId: null, setup: true, composer: false }),
  ]);
  const followUp = await open("A");
  expect(followUp.result.current.conversation.submitting).toBe(false);
  expect(openDraft(followUp.result.current)).toBe("My unsent note");
  expect(followUp.result.current.activity.elsewhere[0]).toBeUndefined();
  followUp.unmount();
});

it("keeps another conversation's draft when a message box left meanwhile finishes an edit", async () => {
  const { result, unmount } = await open("A");
  act(() => result.current.persistence.editDraft("Queue this"));
  const left = result.current.persistence.editDraft;
  saved.B = conversation("B", "Half a thought for B");
  await act(async () => {
    await result.current.navigation.selectSession("B");
  });
  await waitFor(() =>
    expect(openDraft(result.current)).toBe("Half a thought for B"),
  );
  // Queueing clears the box it was typed in, once the message is saved.
  act(() => left(""));
  expect(openDraft(result.current)).toBe("Half a thought for B");
  expect(localStorage.getItem("pipeline.pendingDraft.A")).toBe("");
  unmount();
});

it("does not add Stop for an automation even with a durable running turn", async () => {
  mocks.activeTurns.mockResolvedValue([
    hostTurn({ automated: true, composer: false }),
  ]);
  saved.A.turns = [
    {
      id: "record",
      bindingId: "binding-A",
      providerTurnId: "turn-1",
      terminalAt: null,
    },
  ];
  const { result, unmount } = await open("A");
  expect(result.current.conversation.active).toBeNull();
  expect(result.current.activity.elsewhere[0]).toMatchObject({
    sessionId: "A",
    automated: true,
    waiting: 0,
  });
  unmount();
});

const delta = (text: string, itemId = "answer") => ({
  epoch: 1,
  kind: "agentMessageDelta",
  threadId: "thread-A",
  turnId: "turn-1",
  itemId,
  delta: text,
});
/** A running turn in conversation A whose prompt the host has saved. */
const savePrompt = (extra: Record<string, unknown>[] = []) => {
  saved.A = {
    ...saved.A,
    sequence: saved.A.sequence + 1,
    turns: [
      {
        id: "turn-record",
        bindingId: "binding-A",
        clientSubmissionId: "submission",
        providerTurnId: "turn-1",
        state: "inProgress",
        error: null,
        createdAt: "now",
        updatedAt: "now",
        terminalAt: null,
      },
    ],
    items: [
      {
        id: "item-prompt",
        turnId: "turn-record",
        providerItemId: "prompt",
        itemKind: "userMessage",
        payload: { text: "Question" },
        isFinal: true,
        createdAt: "now",
        updatedAt: "now",
      },
      ...extra,
    ],
  };
};
async function sendInA() {
  mocks.sendTurn.mockResolvedValueOnce({
    epoch: 1,
    threadId: "thread-A",
    turnId: "turn-1",
  });
  const hook = await open("A");
  act(() => hook.result.current.persistence.editDraft("Question"));
  await act(async () => {
    await hook.result.current.sends.send();
  });
  mocks.activeTurns.mockResolvedValue([hostTurn()]);
  return hook;
}
const showing = (hook: Awaited<ReturnType<typeof open>>, id: string) =>
  waitFor(() =>
    expect(hook.result.current.conversation.snapshot?.session.id).toBe(id),
  );

it("clears a running response from the page when an empty project opens", async () => {
  mocks.listSessions.mockImplementation(async (workspace: string | null) => ({
    sessions: workspace ? [] : [saved.A.session, saved.B.session],
  }));
  const hook = await sendInA();
  await emit(delta("Partial answer"));
  const { conversation } = hook.result.current;
  await waitFor(() =>
    expect(conversation.streamStore.get()).toBe("Partial answer"),
  );
  await act(async () => {
    await hook.result.current.navigation.projectCreated({
      id: "empty",
      name: "Empty",
    } as Workspace);
  });
  await settle();
  const view = hook.result.current.conversation;
  expect(hook.result.current.selection.sessionId).toBeNull();
  expect(view.pendingUser).toBeNull();
  expect(view.active).toBeNull();
  expect(view.submitting).toBe(false);
  expect(view.streamStore.get()).toBe("");
  expect(hook.result.current.activity.elsewhere[0]?.sessionId).toBe("A");
  hook.unmount();
});

it("shows one copy of the prompt and the whole reply on returning to a running conversation", async () => {
  const hook = await sendInA();
  await emit(delta("Said while here. "));
  await waitFor(() =>
    expect(hook.result.current.conversation.streamStore.get()).toBe(
      "Said while here. ",
    ),
  );
  await act(async () => {
    await hook.result.current.navigation.selectSession("B");
  });
  await showing(hook, "B");
  await settle();
  expect(hook.result.current.conversation.streamStore.get()).toBe("");
  await emit(delta("Said while away. "));

  savePrompt();
  await act(async () => {
    await hook.result.current.navigation.selectSession("A");
  });
  await showing(hook, "A");
  await settle();
  const view = hook.result.current.conversation;
  expect(view.pendingUser).toBeNull();
  expect(view.active).toEqual({ threadId: "thread-A", turnId: "turn-1" });
  expect(view.streamStore.get()).toBe("Said while here. Said while away. ");

  await emit(delta("Said after returning."));
  await waitFor(() =>
    expect(hook.result.current.conversation.streamStore.get()).toBe(
      "Said while here. Said while away. Said after returning.",
    ),
  );
  hook.unmount();
});

it("keeps the prompt on screen until the transcript holds this turn's copy", async () => {
  const hook = await sendInA();
  await act(async () => {
    await hook.result.current.navigation.selectSession("B");
  });
  await showing(hook, "B");
  await act(async () => {
    await hook.result.current.navigation.selectSession("A");
  });
  await showing(hook, "A");
  await settle();
  expect(hook.result.current.conversation.pendingUser).toBe("Question");
  hook.unmount();
});

it("does not repeat a finished message of a running turn in the live reply", async () => {
  const hook = await sendInA();
  await emit(delta("First I will look.", "preamble"));
  await act(async () => {
    await hook.result.current.navigation.selectSession("B");
  });
  await showing(hook, "B");
  await emit(delta("Here is the answer", "answer"));
  savePrompt([
    {
      id: "item-preamble",
      turnId: "turn-record",
      providerItemId: "preamble",
      itemKind: "agentMessage",
      payload: { text: "First I will look." },
      isFinal: true,
      createdAt: "now",
      updatedAt: "now",
    },
  ]);
  await act(async () => {
    await hook.result.current.navigation.selectSession("A");
  });
  await showing(hook, "A");
  await settle();
  expect(hook.result.current.conversation.streamStore.get()).toBe(
    "Here is the answer",
  );
  hook.unmount();
});

it("forgets a finished turn's text, so a stale reply never returns", async () => {
  const hook = await sendInA();
  await emit(delta("Finished reply"));
  await act(async () => {
    await hook.result.current.navigation.selectSession("B");
  });
  await showing(hook, "B");
  await emit({
    epoch: 1,
    kind: "turnCompleted",
    threadId: "thread-A",
    turnId: "turn-1",
    status: "completed",
  });
  await settle();
  savePrompt();
  await act(async () => {
    await hook.result.current.navigation.selectSession("A");
  });
  await showing(hook, "A");
  await settle();
  expect(hook.result.current.conversation.streamStore.get()).toBe("");
  hook.unmount();
});

describe("the saved route", () => {
  beforeEach(() => {
    localStorage.setItem(
      "pipeline.ui.preferences",
      JSON.stringify({ startup: "restore" }),
    );
  });
  const initial = router.getSnapshot().route;
  afterEach(() => router.init(initial));
  const openRoute = async (
    target: Extract<Parameters<typeof router.apply>[0], { page: "workspace" }>,
  ) => {
    router.apply(target);
    const hook = renderHook(() =>
      useWorkspacePageController({ entryTarget: target }),
    );
    await settle();
    return hook;
  };

  it("follows the project, conversation and destination chosen inside the page", async () => {
    saved.A.session.workspaceId = "P";
    saved.B.session.workspaceId = "Q";
    mocks.listSessions.mockImplementation(async (workspace: string | null) => ({
      sessions: workspace === "Q" ? [saved.B.session] : [saved.A.session],
    }));
    const { result, unmount } = await openRoute({
      page: "workspace",
      projectId: "P",
      surface: "project",
    });
    await act(async () => {
      await result.current.navigation.selectProject("Q");
    });
    await settle();
    expect(startupRoute(localStorage)).toMatchObject({
      page: "workspace",
      projectId: "Q",
      sessionId: "B",
      surface: "project",
    });
    act(() => result.current.chrome.navigateProject("writing"));
    expect(startupRoute(localStorage)).toMatchObject({
      projectId: "Q",
      destination: "writing",
    });
    unmount();
  });

  it("keeps the routed conversation until its entry has been applied", async () => {
    let release!: (value: unknown) => void;
    mocks.sessionSnapshot.mockImplementationOnce(
      () => new Promise((resolve) => (release = resolve)),
    );
    const { result, unmount } = await openRoute({
      page: "workspace",
      sessionId: "B",
      surface: "chat",
    });
    expect(startupRoute(localStorage)).toMatchObject({ sessionId: "B" });
    await act(async () => release(saved.B));
    await settle();
    expect(result.current.selection.sessionId).toBe("B");
    expect(startupRoute(localStorage)).toMatchObject({ sessionId: "B" });
    unmount();
  });

  it("does not let a page that has been left replace the saved route", async () => {
    const { result, unmount } = await openRoute({
      page: "workspace",
      surface: "chat",
    });
    await act(async () => {
      await result.current.navigation.selectSession("A");
    });
    router.apply({ page: "tasks" });
    await act(async () => {
      await result.current.navigation.selectSession("B");
    });
    await settle();
    expect(startupRoute(localStorage)).toEqual({ page: "tasks" });
    unmount();
  });
});

it("still leaves a conversation after a model save fails, keeping Send's barrier", async () => {
  const { result, unmount } = await open("A");
  mocks.updateSession.mockRejectedValueOnce(new Error("revision conflict"));
  act(() => {
    result.current.conversation.setModel("chosen-model");
    result.current.conversation.setEffort("high");
    result.current.persistence.saveSelection("chosen-model", "high");
  });
  await waitFor(() =>
    expect(result.current.conversation.error).toContain(
      "Couldn't save the model selection",
    ),
  );
  expect(result.current.conversation.model).toBe("");
  expect(result.current.conversation.effort).toBe("");
  await expect(
    result.current.persistence.saveCurrentDraft(),
  ).resolves.toBeUndefined();
  await act(async () => {
    await result.current.navigation.selectSession("B");
  });
  expect(result.current.selection.sessionId).toBe("B");
  unmount();
});

it("does not undo a newer model choice when an earlier save fails", async () => {
  const { result, unmount } = await open("A");
  mocks.updateSession.mockRejectedValueOnce(new Error("revision conflict"));
  act(() => {
    result.current.conversation.setModel("first");
    result.current.persistence.saveSelection("first", "");
    result.current.conversation.setModel("second");
    result.current.persistence.saveSelection("second", "");
  });
  await waitFor(() => expect(saved.A.session.overrides.model).toBe("second"));
  await settle();
  expect(result.current.conversation.model).toBe("second");
  unmount();
});

describe("entering a conversation by route", () => {
  const entry = { page: "workspace", sessionId: "A" } as const;

  it("reads the routed conversation just once after an unchanged refresh", async () => {
    const { result, unmount } = renderHook(() =>
      useWorkspacePageController({ entryTarget: entry }),
    );
    await waitFor(() =>
      expect(result.current.conversation.snapshot?.session.id).toBe("A"),
    );
    await settle();
    expect(mocks.reconcileSession).toHaveBeenCalledWith("A", { opening: true });
    expect(
      mocks.conversationSnapshot.mock.calls.filter(([id]) => id === "A"),
    ).toHaveLength(1);
    expect(mocks.listSessions).toHaveBeenCalledTimes(1);
    unmount();
  });

  it("waits for the named conversation instead of opening the first row while resolving its project", async () => {
    let finish!: () => void;
    const pending = new Promise<void>((resolve) => {
      finish = resolve;
    });
    mocks.sessionSnapshot.mockImplementationOnce(async () => {
      await pending;
      return saved.A;
    });
    mocks.listSessions.mockResolvedValue({ sessions: [saved.B.session] });
    const { result, unmount } = renderHook(() =>
      useWorkspacePageController({ entryTarget: entry, entrySurface: "chat" }),
    );
    await settle();
    expect(mocks.connectCodex).not.toHaveBeenCalled();
    expect(mocks.listSessions).not.toHaveBeenCalled();
    await act(async () => finish());
    await waitFor(() =>
      expect(result.current.conversation.snapshot?.session.id).toBe("A"),
    );
    expect(mocks.conversationSnapshot).not.toHaveBeenCalledWith("B");
    expect(mocks.listSessions).toHaveBeenCalledTimes(1);
    unmount();
  });

  it("refreshes a routed snapshot if recovery did work", async () => {
    let finish!: (changed: boolean) => void;
    mocks.reconcileSession.mockImplementationOnce(
      () =>
        new Promise<boolean>((resolve) => {
          finish = resolve;
        }),
    );
    const { result, unmount } = renderHook(() =>
      useWorkspacePageController({ entryTarget: entry }),
    );
    await waitFor(() =>
      expect(result.current.conversation.snapshot?.session.id).toBe("A"),
    );
    saved.A = { ...saved.A, sequence: 42 };
    await act(async () => finish(true));
    await waitFor(() =>
      expect(result.current.conversation.snapshot?.sequence).toBe(42),
    );
    unmount();
  });

  it("fills the list when the conversation loads before the list", async () => {
    let finishList!: () => void;
    const listed = new Promise<void>((resolve) => (finishList = resolve));
    const list = { sessions: [saved.A.session, saved.B.session] };
    mocks.listSessions.mockImplementation(() => listed.then(() => list));
    const { result, unmount } = renderHook(() =>
      useWorkspacePageController({ entryTarget: entry }),
    );
    await waitFor(() =>
      expect(result.current.conversation.snapshot?.session.id).toBe("A"),
    );
    expect(mocks.sessionSnapshot).toHaveBeenCalledWith("A");
    await act(async () => finishList());
    await waitFor(() =>
      expect(result.current.selection.sessions).toHaveLength(2),
    );
    unmount();
  });

  it("keeps a conversation the list leaves out", async () => {
    mocks.listSessions.mockImplementation(async () => ({
      sessions: [saved.B.session],
    }));
    const { result, unmount } = renderHook(() =>
      useWorkspacePageController({ entryTarget: entry }),
    );
    await settle();
    await waitFor(() =>
      expect(result.current.selection.sessions).toEqual([saved.B.session]),
    );
    expect(result.current.selection.sessionId).toBe("A");
    unmount();
  });
});

describe("a conversation's load errors", () => {
  it("keeps a failed refresh on screen once the saved transcript appears", async () => {
    mocks.reconcileSession.mockRejectedValue(new Error("offline"));
    const { result, unmount } = await open("A");
    expect(result.current.conversation.error).toContain(
      "Could not refresh the conversation",
    );
    unmount();
  });

  it("keeps a failed list load on screen once the conversation appears", async () => {
    mocks.listSessions.mockRejectedValue(new Error("offline"));
    const { result, unmount } = await open("A");
    expect(result.current.conversation.error).toContain(
      "Could not load the conversation list",
    );
    unmount();
  });

  it("leaves an error behind with the conversation it belonged to", async () => {
    mocks.reconcileSession.mockRejectedValueOnce(new Error("offline"));
    const { result, unmount } = await open("A");
    expect(result.current.conversation.error).not.toBeNull();
    await act(async () => {
      await result.current.navigation.selectSession("B");
    });
    await settle();
    expect(result.current.conversation.snapshot?.session.id).toBe("B");
    expect(result.current.conversation.error).toBeNull();
    unmount();
  });
});

it("loads a conversation opened while the one left finishes", async () => {
  const hook = await sendInA();
  let release!: () => void;
  const held = new Promise<void>((resolve) => (release = resolve));
  mocks.conversationSnapshot.mockImplementation(async (id: string) => {
    if (id === "B") await held;
    return saved[id];
  });
  await act(async () => {
    await hook.result.current.navigation.selectSession("B");
  });
  await waitFor(() =>
    expect(mocks.conversationSnapshot).toHaveBeenCalledWith("B"),
  );
  await emit({
    epoch: 1,
    kind: "turnCompleted",
    threadId: "thread-A",
    turnId: "turn-1",
    status: "completed",
  });
  await act(async () => release());
  await showing(hook, "B");
  hook.unmount();
});

describe("a send reopened near the end of its setup", () => {
  it("does not offer a message whose turn was just acknowledged", async () => {
    saved.A = conversation("A", "Question");
    mocks.activeTurns.mockResolvedValue([hostTurn({ setup: true })]);
    const { result, unmount } = await open("A");
    expect(openDraft(result.current)).toBe("");
    expect(result.current.conversation.active?.turnId).toBe("turn-1");
    unmount();
  });

  it("does not take a message for a draft when setup ended during the read", async () => {
    saved.A = conversation("A", "Question");
    mocks.activeTurns.mockResolvedValue([hostTurn()]);
    const { result, unmount } = await open("A");
    expect(openDraft(result.current)).toBe("");
    unmount();
  });

  it("still shows a real draft beside a follow-up running here", async () => {
    saved.A = conversation("A", "My next question");
    mocks.activeTurns.mockResolvedValue([hostTurn({ composer: false })]);
    const { result, unmount } = await open("A");
    expect(openDraft(result.current)).toBe("My next question");
    unmount();
  });

  it("stays locked when the unsent message can't be read back", async () => {
    saved.A = conversation("A", "Question");
    mocks.activeTurns.mockResolvedValue([unacknowledged()]);
    const { result, unmount } = await open("A");
    mocks.activeTurns.mockResolvedValue([]);
    mocks.conversationSnapshot.mockRejectedValue(new Error("offline"));
    await emit({ epoch: 0, kind: "activeTurnChanged" });
    await waitFor(() =>
      expect(result.current.conversation.error).toContain(
        "Reopen the conversation to send it",
      ),
    );
    expect(result.current.conversation.submitting).toBe(true);

    // Neither autosave nor leaving may write the empty composer over the text.
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 400));
    });
    mocks.conversationSnapshot.mockImplementation(
      async (id: string) => saved[id],
    );
    await act(async () => {
      await result.current.navigation.selectSession("B");
    });
    await settle();
    expect(saved.A.session.draft).toBe("Question");
    await act(async () => {
      await result.current.navigation.selectSession("A");
    });
    await waitFor(() => expect(openDraft(result.current)).toBe("Question"));
    expect(result.current.conversation.submitting).toBe(false);
    unmount();
  });

  it("returns the unsent message through the next read that lands", async () => {
    saved.A = conversation("A", "Question");
    mocks.activeTurns.mockResolvedValue([unacknowledged()]);
    const { result, unmount } = await open("A");
    mocks.activeTurns.mockResolvedValue([]);
    mocks.conversationSnapshot.mockRejectedValue(new Error("offline"));
    await emit({ epoch: 0, kind: "activeTurnChanged" });
    await waitFor(() =>
      expect(result.current.conversation.error).toContain(
        "Reopen the conversation to send it",
      ),
    );
    mocks.conversationSnapshot.mockImplementation(
      async (id: string) => saved[id],
    );
    await act(async () => {
      await result.current.conversation.hydrate("A");
    });
    expect(openDraft(result.current)).toBe("Question");
    expect(result.current.conversation.submitting).toBe(false);
    await settle();
    expect(mocks.updateSession).not.toHaveBeenCalled();
    unmount();
  });
});

it("keeps an archived conversation opened from another project", async () => {
  saved.Q = conversation("Q");
  saved.Q.session.workspaceId = "project-q";
  saved.Q.session.archivedAt = "earlier";
  saved.B.session.workspaceId = "project-q";
  mocks.listSessions.mockImplementation(async (workspace: string | null) => ({
    sessions: workspace === "project-q" ? [saved.B.session] : [],
  }));
  const hook = renderHook(
    (props: Parameters<typeof useWorkspacePageController>[0]) =>
      useWorkspacePageController(props),
    {
      initialProps: {
        entryTarget: { page: "workspace", projectId: "project-p" },
        entryRequest: 1,
      },
    },
  );
  await settle();
  hook.rerender({
    entryTarget: { page: "workspace", sessionId: "Q" },
    entryRequest: 2,
  });
  await waitFor(() =>
    expect(hook.result.current.selection.workspaceId).toBe("project-q"),
  );
  await settle();
  expect(hook.result.current.selection.sessionId).toBe("Q");
  expect(hook.result.current.conversation.snapshot?.session.id).toBe("Q");
  expect(hook.result.current.selection.sessions).toEqual([saved.B.session]);
  hook.unmount();
});

it("preserves a newer durable composer draft when the host correctly refuses to clear it", async () => {
  const { result, unmount } = await open("A");
  act(() => result.current.persistence.editDraft("Original prompt"));
  mocks.sendTurn.mockImplementationOnce(async () => {
    // Another writer edits the persisted draft between submit and acknowledgement.
    saved.A = {
      ...saved.A,
      session: {
        ...saved.A.session,
        revision: saved.A.session.revision + 1,
        draft: "A newer unpublished thought",
      },
    };
    return {
      epoch: 1,
      threadId: "thread-A",
      turnId: "turn-1",
      draftCleared: false,
    };
  });
  await act(async () => {
    await result.current.sends.send();
  });
  await waitFor(() =>
    expect(openDraft(result.current)).toBe("A newer unpublished thought"),
  );
  expect(saved.A.session.draft).toBe("A newer unpublished thought");
  unmount();
});

it("follows a queued message the host sends in the conversation on screen", async () => {
  const { result, unmount } = await open("B");
  const queued = {
    sessionId: "B",
    title: "Conversation B",
    composer: false,
    epoch: 2,
  };
  mocks.activeTurns.mockResolvedValue([
    hostTurn({ ...queued, setup: true, threadId: null, turnId: null }),
  ]);
  act(() => result.current.persistence.editDraft("My next question"));
  await emit({ epoch: 0, kind: "activeTurnChanged" });
  await waitFor(() => expect(result.current.startingQueued).toBe(true));
  expect(openDraft(result.current)).toBe("My next question");

  // Once it has a turn, its message and answer are this conversation's own.
  mocks.conversationSnapshot.mockClear();
  mocks.activeTurns.mockResolvedValue([
    hostTurn({ ...queued, threadId: "thread-B", turnId: "turn-queued" }),
  ]);
  await emit({ epoch: 0, kind: "activeTurnChanged" });
  await waitFor(() =>
    expect(result.current.conversation.active).toEqual({
      threadId: "thread-B",
      turnId: "turn-queued",
    }),
  );
  expect(mocks.conversationSnapshot).toHaveBeenCalledWith("B");
  expect(result.current.startingQueued).toBe(false);
  expect(openDraft(result.current)).toBe("My next question");

  // The queue of another conversation is not this page's.
  const revision = result.current.conversation.queueRevision;
  await emit({ epoch: 0, kind: "queueChanged", sessionId: "A" });
  expect(result.current.conversation.queueRevision).toBe(revision);
  await emit({ epoch: 0, kind: "queueChanged", sessionId: "B" });
  expect(result.current.conversation.queueRevision).toBe(revision + 1);
  unmount();
});

it("sends here while a queued message is on its way in another conversation", async () => {
  mocks.activeTurns.mockResolvedValue([
    hostTurn({ composer: false, setup: true, threadId: null, turnId: null }),
  ]);
  mocks.sendTurn.mockResolvedValueOnce({
    epoch: 2,
    threadId: "thread-B",
    turnId: "turn-B",
  });
  const { result, unmount } = await open("B");
  expect(result.current.startingQueued).toBe(false);
  act(() => result.current.persistence.editDraft("A question for B"));
  await act(async () => {
    await result.current.sends.send();
  });
  expect(mocks.sendTurn).toHaveBeenCalledTimes(1);
  unmount();
});

it.each([
  ["queued", ""],
  ["queued suffix", "suffix"],
  ["replacement", "replacement"],
])(
  "acknowledges a detached queued draft without losing %s",
  async (latest, expected) => {
    const hook = await open("A");
    act(() => hook.result.current.persistence.editDraft("queued"));
    const finish = hook.result.current.persistence.beginQueue("queued")!;
    act(() => hook.result.current.persistence.editDraft(latest));
    await act(async () => {
      await hook.result.current.navigation.selectSession("B");
    });
    await showing(hook, "B");
    act(() => hook.result.current.persistence.editDraft("B text"));
    await act(async () => finish(true));
    expect(openDraft(hook.result.current)).toBe("B text");
    await act(async () => {
      await hook.result.current.navigation.selectSession("A");
    });
    await showing(hook, "A");
    expect(openDraft(hook.result.current)).toBe(expected);
    hook.unmount();
  },
);

it("removes Stop and the old stream before a slow conversation loads", async () => {
  const hook = await sendInA();
  await emit(delta("Partial answer"));
  await waitFor(() =>
    expect(hook.result.current.conversation.streamStore.get()).toBe(
      "Partial answer",
    ),
  );
  mocks.conversationSnapshot.mockImplementation(async (id: string) =>
    id === "B" ? new Promise(() => {}) : saved.A,
  );
  await act(async () => {
    await hook.result.current.navigation.selectSession("B");
  });
  expect(hook.result.current.conversation.active).toBeNull();
  expect(hook.result.current.conversation.activeRef.current).toBeNull();
  expect(hook.result.current.conversation.streamStore.get()).toBe("");
  hook.unmount();
});
