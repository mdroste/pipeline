import { renderHook, act, waitFor } from "@testing-library/react";
import { it, expect, vi } from "vitest";
import { useWorkspacePageController } from "./useWorkspacePageController";
import { OPINION_REQUEST } from "../lib/secondModel";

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
  listeners: [] as any[],
}));
vi.mock("../lib/workbench/workspaceClient", () => ({ workspaceClient: mocks }));
vi.mock("../lib/workbench/conversationClient", () => ({
  conversationClient: mocks,
}));
vi.mock("../lib/workbench/runtimeClient", () => ({ runtimeClient: mocks }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (name: string, cb: any) => {
    if (name === "workbench:event") mocks.listeners.push(cb);
    return () => {};
  }),
}));

/** A conversation with ChatGPT whose second model is Claude. */
async function fixture() {
  vi.clearAllMocks();
  mocks.listeners.length = 0;
  localStorage.clear();
  localStorage.setItem("pipeline.workspace.sessionId", "A");
  let saved: any = {
    workspace: null,
    session: {
      id: "A",
      title: "A",
      workspaceId: null,
      paperId: null,
      presetId: null,
      overrides: { secondModel: { runtime: "claude" } },
      draft: "",
      revision: 1,
      archivedAt: null,
      createdAt: "now",
      updatedAt: "now",
    },
    sequence: 1,
    activeBinding: null,
    turns: [],
    items: [],
  };
  mocks.listWorkspaces.mockResolvedValue({ workspaces: [] });
  mocks.pendingRequests.mockResolvedValue([]);
  mocks.connectCodex.mockResolvedValue({});
  mocks.accountState.mockResolvedValue({ status: "signedOut" });
  mocks.listSessions.mockImplementation(async () => ({
    sessions: [saved.session],
  }));
  mocks.conversationSnapshot.mockImplementation(async () => saved);
  mocks.sessionSnapshot.mockImplementation(async () => saved);
  mocks.reconcileSession.mockResolvedValue(false);
  mocks.updateSession.mockImplementation(async (r: any) => {
    saved = {
      ...saved,
      session: { ...saved.session, ...r, revision: saved.session.revision + 1 },
      sequence: saved.sequence + 1,
    };
    return { record: saved.session, sequence: saved.sequence };
  });
  let turn = 0;
  mocks.sendTurn.mockImplementation(async () => {
    turn += 1;
    return { epoch: 1, threadId: "thread", turnId: `turn-${turn}` };
  });
  const hook = renderHook(() => useWorkspacePageController({}));
  await waitFor(() =>
    expect(hook.result.current.conversation.snapshot?.session.id).toBe("A"),
  );
  return {
    ...hook,
    saved: () => saved,
    /** Ends the running turn and saves it as the newest turn. */
    finish: async (
      turnId: string,
      submission: string,
      status = "completed",
    ) => {
      saved = {
        ...saved,
        turns: [
          {
            id: `saved-${turnId}`,
            bindingId: "binding",
            clientSubmissionId: submission,
            providerTurnId: turnId,
            state: status,
            error: null,
            createdAt: "now",
            updatedAt: "now",
            terminalAt: "now",
          },
          ...saved.turns,
        ],
      };
      await act(async () => {
        for (const cb of mocks.listeners)
          cb({
            payload: {
              epoch: 1,
              kind: "turnCompleted",
              threadId: "thread",
              turnId,
              status,
            },
          });
      });
    },
  };
}

it("asks for a second opinion without sending or clearing what is being typed", async () => {
  const { result, saved, unmount } = await fixture();
  act(() => result.current.persistence.editDraft("half a thought"));
  await act(async () => {
    await result.current.conversation.send({
      text: OPINION_REQUEST,
      second: { kind: "opinion", subjectItemId: "answer-1" },
    });
  });
  expect(mocks.sendTurn).toHaveBeenCalledExactlyOnceWith({
    sessionId: "A",
    text: OPINION_REQUEST,
    clientSubmissionId: expect.stringMatching(/^second-opinion-/),
    // The host gives the second model its own model and thinking.
    model: null,
    effort: null,
    second: { kind: "opinion", subjectItemId: "answer-1" },
  });
  // No message from the researcher appears, and the draft stays theirs.
  expect(result.current.conversation.pendingUser).toBeNull();
  expect(result.current.persistence.draft).toBe("half a thought");
  expect(localStorage.getItem("pipeline.pendingDraft.A")).toBe(
    "half a thought",
  );
  expect(saved().session.draft).not.toBe(OPINION_REQUEST);
  expect(result.current.conversation.liveSecond).toBe("opinion");
  unmount();
});

it("leaves the draft alone when a second opinion cannot be sent", async () => {
  const { result, unmount } = await fixture();
  act(() => result.current.persistence.editDraft("half a thought"));
  mocks.sendTurn.mockRejectedValueOnce({
    code: "turn_not_sent",
    message: "Choose a second model for this conversation first.",
  });
  await act(async () => {
    await result.current.conversation.send({
      text: OPINION_REQUEST,
      second: { kind: "opinion" },
    });
  });
  expect(result.current.persistence.draft).toBe("half a thought");
  expect(result.current.feedback.error).toContain("Request not sent");
  expect(result.current.feedback.error).toContain("Choose a second model");
  expect(result.current.conversation.liveSecond).toBeNull();
  unmount();
});

it("addresses a typed message to the second model as an ordinary send", async () => {
  const { result, unmount } = await fixture();
  act(() => result.current.persistence.editDraft("Do you agree?"));
  await act(async () => {
    await result.current.conversation.send({ second: { kind: "reply" } });
  });
  expect(mocks.sendTurn).toHaveBeenCalledExactlyOnceWith(
    expect.objectContaining({
      text: "Do you agree?",
      clientSubmissionId: expect.stringMatching(/^second-reply-/),
      second: { kind: "reply" },
    }),
  );
  expect(result.current.conversation.pendingUser).toBe("Do you agree?");
  expect(result.current.persistence.draft).toBe("");
  unmount();
});

it("has the second model answer a message for both once the first has", async () => {
  const { result, finish, unmount } = await fixture();
  act(() => result.current.persistence.editDraft("Is the estimate robust?"));
  await act(async () => {
    await result.current.conversation.sendBoth();
  });
  expect(mocks.sendTurn).toHaveBeenCalledTimes(1);
  const first = mocks.sendTurn.mock.calls[0][0];
  expect(first.second).toBeUndefined();
  expect(first.text).toBe("Is the estimate robust?");
  await finish("turn-1", first.clientSubmissionId);
  await waitFor(() => expect(mocks.sendTurn).toHaveBeenCalledTimes(2));
  expect(mocks.sendTurn.mock.calls[1][0]).toEqual(
    expect.objectContaining({
      text: "Is the estimate robust?",
      clientSubmissionId: expect.stringMatching(/^second-independent-/),
      second: { kind: "independent" },
    }),
  );
  // The question is on screen once, from the first send.
  await waitFor(() =>
    expect(result.current.conversation.liveSecond).toBe("independent"),
  );
  expect(result.current.conversation.pendingUser).toBeNull();
  // The second answer does not start a third.
  await finish("turn-2", mocks.sendTurn.mock.calls[1][0].clientSubmissionId);
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 20));
  });
  expect(mocks.sendTurn).toHaveBeenCalledTimes(2);
  unmount();
});

it("does not ask the second model when the first answer was stopped", async () => {
  const { result, finish, unmount } = await fixture();
  act(() => result.current.persistence.editDraft("Is the estimate robust?"));
  await act(async () => {
    await result.current.conversation.sendBoth();
  });
  await finish(
    "turn-1",
    mocks.sendTurn.mock.calls[0][0].clientSubmissionId,
    "interrupted",
  );
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 20));
  });
  expect(mocks.sendTurn).toHaveBeenCalledTimes(1);
  unmount();
});

it("saves the second model beside the conversation's other settings", async () => {
  const { result, saved, unmount } = await fixture();
  await act(async () => {
    result.current.persistence.saveSecondModel({
      runtime: "anthropic-api",
      model: "claude-second",
      effort: "high",
    });
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
  await waitFor(() =>
    expect(saved().session.overrides.secondModel).toEqual({
      runtime: "anthropic-api",
      model: "claude-second",
      effort: "high",
    }),
  );
  // Thinking is a level of a chosen model; Automatic saves the connection only.
  await act(async () => {
    result.current.persistence.saveSecondModel({
      runtime: "claude",
      model: "",
      effort: "high",
    });
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
  await waitFor(() =>
    expect(saved().session.overrides.secondModel).toEqual({
      runtime: "claude",
    }),
  );
  await act(async () => {
    result.current.persistence.saveSecondModel(null);
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
  await waitFor(() => expect(saved().session.overrides.secondModel).toBeNull());
  unmount();
});
