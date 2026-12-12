import useSecondModel from "./workspace/useSecondModel";
import { renderHook, act, waitFor } from "@testing-library/react";
import { it, expect, vi } from "vitest";
import { useWorkspacePageController } from "./useWorkspacePageController";
import { OPINION_REQUEST } from "../lib/secondModel";

const mocks = vi.hoisted(() => ({
  listWorkspaces: vi.fn(),
  apiModelCatalog: vi.fn(async () => []),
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

it("sends a spoken question to the primary model and restores it on refusal", async () => {
  const { result, unmount } = await fixture();
  const question = {
    spokenText: "Check the estimates.",
    clientSubmissionId: "submission-voice",
  };
  mocks.sendTurn.mockRejectedValueOnce({
    code: "turn_not_sent",
    message: "Choose a connection.",
  });
  await act(async () => {
    await result.current.conversation.send(question);
  });
  expect(mocks.sendTurn).toHaveBeenCalledExactlyOnceWith({
    sessionId: "A",
    text: question.spokenText,
    clientSubmissionId: question.clientSubmissionId,
    model: null,
    effort: null,
    expectedPrimary: { runtime: "codex", revision: 1 },
  });
  expect(result.current.persistence.draft).toBe(question.spokenText);
  await act(async () => {
    expect(
      await result.current.conversation.send({
        ...question,
        spokenText: "A late transcription",
      }),
    ).toBe(false);
  });
  expect(result.current.persistence.draft).toBe(question.spokenText);
  expect(mocks.sendTurn).toHaveBeenCalledTimes(1);
  unmount();
});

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
    second: {
      kind: "opinion",
      subjectItemId: "answer-1",
      expected: { runtime: "claude" },
    },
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
      second: { kind: "reply", expected: { runtime: "claude" } },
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
      second: {
        kind: "independent",
        firstSubmissionId: first.clientSubmissionId,
        expected: { runtime: "claude" },
      },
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
async function combinedFixture() {
  const original = await fixture();
  original.unmount();
  const hook = mountComposer();
  await waitFor(() => expect(hook.result.current.model.second).toBe("claude"));
  return { ...hook, saved: original.saved };
}
function mountComposer() {
  return renderHook(() => {
    const page = useWorkspacePageController({});
    const model = useSecondModel({
      destination: page.persistence.destination,
      sessionId: page.navigation.sessionId,
      snapshot: page.conversation.snapshot,
      runtime: page.conversation.runtime,
      live: page.conversation.liveSecond,
      send: page.conversation.send,
      sendBoth: page.conversation.sendBoth,
      saveSecondModel: page.persistence.saveSecondModel,
    });
    return { page, model };
  });
}
it("a refused destination cannot route a later opinion to the previously saved connection", async () => {
  const { result, saved } = await combinedFixture();
  mocks.updateSession.mockRejectedValueOnce({
    code: "storage_conflict",
    message: "Conflict",
  });
  await act(async () => {
    result.current.model.change({ runtime: "local", model: "", effort: "" });
  });
  await waitFor(() =>
    expect(result.current.page.feedback.error).toContain("could not be saved"),
  );
  expect(result.current.model.second).toBeNull();
  await act(async () => {
    result.current.model.view!.askOpinion("answer-1");
  });
  expect(mocks.sendTurn).not.toHaveBeenCalled();
  expect(saved().session.overrides.secondModel.runtime).toBe("claude");
  await act(async () => {
    result.current.model.view!.choose("local");
    result.current.model.view!.askOpinion("answer-1");
  });
  await waitFor(() => expect(mocks.sendTurn).toHaveBeenCalled());
  expect(mocks.sendTurn.mock.calls[0][0].second.expected).toEqual({
    runtime: "local",
  });
});
it("an unsent addressed draft keeps its recipient on retry", async () => {
  const { result } = await combinedFixture();
  act(() => {
    result.current.page.persistence.editDraft("Please check my data.");
    result.current.model.view!.setRecipient("second");
  });
  mocks.sendTurn.mockRejectedValueOnce({
    code: "turn_not_sent",
    message: "offline",
  });
  await act(async () => {
    result.current.model.sendMessage();
  });
  await waitFor(() =>
    expect(result.current.page.feedback.error).toContain("not sent"),
  );
  expect(result.current.page.persistence.draft).toBe("Please check my data.");
  await act(async () => {
    result.current.model.sendMessage();
  });
  await waitFor(() => expect(mocks.sendTurn).toHaveBeenCalledTimes(2));
  expect(mocks.sendTurn.mock.calls[1][0].second).toEqual({
    kind: "reply",
    expected: { runtime: "claude" },
  });
});

it("a later choice supersedes a failed save in the same conversation", async () => {
  const { result, saved, unmount } = await combinedFixture();
  mocks.updateSession.mockRejectedValueOnce({
    code: "storage_conflict",
    message: "Conflict",
  });
  await act(async () => {
    result.current.model.view!.choose("openai-api");
    result.current.model.view!.choose("local");
    result.current.model.view!.askOpinion("answer-1");
  });
  await waitFor(() => expect(mocks.sendTurn).toHaveBeenCalledTimes(1));
  expect(mocks.sendTurn.mock.calls[0][0].second.expected).toEqual({
    runtime: "local",
  });
  expect(saved().session.overrides.secondModel.runtime).toBe("local");
  expect(result.current.model.second).toBe("local");
  unmount();
});

it("keeps Both on a busy refusal and honors a new address before retry", async () => {
  const { result, unmount } = await combinedFixture();
  act(() => {
    result.current.page.persistence.editDraft("Two answers please.");
    result.current.model.view!.setRecipient("both");
  });
  mocks.sendTurn.mockRejectedValueOnce({ code: "turn_busy", message: "Busy" });
  await act(async () => {
    result.current.model.sendMessage();
  });
  await waitFor(() =>
    expect(result.current.page.persistence.draft).toBe("Two answers please."),
  );
  expect(result.current.model.view!.recipient).toBe("both");
  act(() => result.current.model.view!.setRecipient("second"));
  await act(async () => {
    result.current.model.sendMessage();
  });
  await waitFor(() => expect(mocks.sendTurn).toHaveBeenCalledTimes(2));
  expect(mocks.sendTurn.mock.calls[1][0].second.kind).toBe("reply");
  expect(result.current.model.view!.recipient).toBeNull();
  unmount();
});

it.each(["second", "both"] as const)(
  "restores the %s recipient after a refused send and a restart",
  async (to) => {
    const original = await combinedFixture();
    let result = original.result;
    act(() => {
      result.current.page.persistence.editDraft("Please check my data.");
      result.current.model.view!.setRecipient(to);
    });
    mocks.sendTurn.mockRejectedValueOnce({
      code: "turn_not_sent",
      message: "offline",
    });
    await act(async () => {
      result.current.model.sendMessage();
    });
    await waitFor(() =>
      expect(result.current.page.feedback.error).toContain("not sent"),
    );
    expect(result.current.page.persistence.draft).toBe("Please check my data.");
    await act(async () => {
      await result.current.page.persistence.saveCurrentDraft();
    });
    original.unmount();
    // The on-disk draft survives even if the browser cache is gone.
    localStorage.clear();
    localStorage.setItem("pipeline.workspace.sessionId", "A");
    const hook = mountComposer();
    result = hook.result;
    await waitFor(() =>
      expect(result.current.page.persistence.draft).toBe(
        "Please check my data.",
      ),
    );
    expect(result.current.model.view!.recipient).toBe(to);
    await act(async () => {
      result.current.model.sendMessage();
    });
    await waitFor(() => expect(mocks.sendTurn).toHaveBeenCalledTimes(2));
    const retry = mocks.sendTurn.mock.calls[1][0];
    if (to === "second") {
      expect(retry.second).toEqual({
        kind: "reply",
        expected: { runtime: "claude" },
      });
    } else {
      expect(retry.expectedPrimary.runtime).toBe("codex");
    }
    hook.unmount();
  },
);

it("requires a new choice if a second model changed while an addressed draft was closed", async () => {
  const original = await combinedFixture();
  act(() => {
    original.result.current.model.view!.setRecipient("second");
    original.result.current.page.persistence.editDraft("First version");
  });
  await act(async () =>
    original.result.current.page.persistence.saveCurrentDraft(),
  );
  act(() => original.result.current.page.persistence.editDraft("New version"));
  await act(async () =>
    original.result.current.page.persistence.saveCurrentDraft(),
  );
  original.unmount();
  original.saved().session.overrides.secondModel = { runtime: "local" };
  const reopened = mountComposer();
  await waitFor(() =>
    expect(reopened.result.current.page.persistence.draft).toBe("New version"),
  );
  expect(reopened.result.current.model.view!.name).toBeNull();
  await act(async () => {
    reopened.result.current.model.sendMessage();
  });
  expect(mocks.sendTurn).not.toHaveBeenCalled();
  await act(async () => {
    reopened.result.current.model.view!.choose("local");
  });
  await act(async () => {
    reopened.result.current.model.sendMessage();
  });
  expect(mocks.sendTurn.mock.calls[0][0].second.expected.runtime).toBe("local");
  reopened.unmount();
});

it("rolls back a failed primary save even when a second model was saved next", async () => {
  const { result, saved } = await combinedFixture();
  mocks.updateSession.mockRejectedValueOnce({
    code: "storage_conflict",
    message: "Conflict",
  });
  await act(async () => {
    result.current.page.conversation.setRuntime("local");
    result.current.page.persistence.saveSelection("", "", "local");
    result.current.model.view!.choose("openai-api");
  });
  await waitFor(() =>
    expect(saved().session.overrides.secondModel.runtime).toBe("openai-api"),
  );
  act(() => result.current.page.persistence.editDraft("For local processing."));
  await act(async () => {
    result.current.model.sendMessage();
  });
  expect(result.current.page.conversation.runtime).toBe("codex");
  expect(mocks.sendTurn.mock.calls[0][0].expectedPrimary).toEqual({
    runtime: "codex",
    revision: saved().session.revision,
  });
});

it("keeps the chosen primary when only the second save fails", async () => {
  const { result, saved } = await combinedFixture();
  const update = mocks.updateSession.getMockImplementation()!;
  mocks.updateSession.mockImplementationOnce(update).mockRejectedValueOnce({
    code: "storage_conflict",
    message: "Conflict",
  });
  await act(async () => {
    result.current.page.conversation.setRuntime("local");
    result.current.page.persistence.saveSelection("", "", "local");
    result.current.model.view!.choose("openai-api");
  });
  expect(result.current.model.second).toBeNull();
  act(() => result.current.page.persistence.editDraft("For local processing."));
  await act(async () => {
    result.current.model.sendMessage();
  });
  expect(result.current.page.conversation.runtime).toBe("local");
  expect(mocks.sendTurn.mock.calls[0][0].expectedPrimary).toEqual({
    runtime: "local",
    revision: saved().session.revision,
  });
});

it.each(["accepted", "refused"])(
  "keeps an autosaved draft across a switch when a generated reply is %s",
  async (outcome) => {
    const { result, saved } = await combinedFixture();
    const b = {
      ...saved(),
      session: { ...saved().session, id: "B", title: "B" },
    };
    const read = async (id: string) => (id === "B" ? b : saved());
    mocks.conversationSnapshot.mockImplementation(read);
    mocks.sessionSnapshot.mockImplementation(read);
    mocks.listSessions.mockImplementation(async () => ({
      sessions: [saved().session, b.session],
    }));
    const draft = "Unrelated research note";
    act(() => result.current.page.persistence.editDraft(draft));
    await act(async () => {
      await result.current.page.persistence.saveCurrentDraft();
    });
    expect(saved().session.draft).toBe(draft);
    expect(localStorage.getItem("pipeline.pendingDraft.A")).toBeNull();
    let acknowledge!: () => void;
    const gate = new Promise<void>((resolve) => {
      acknowledge = resolve;
    });
    // Mirror SendTurnRequest::keeps_draft and the ordinary host draft writes.
    mocks.sendTurn.mockImplementationOnce(async (request) => {
      const keep = request.expectedPrimary?.generatedReply;
      if (!keep) saved().session.draft = request.text;
      await gate;
      if (outcome === "refused")
        throw { code: "turn_not_sent", message: "offline" };
      if (!keep && saved().session.draft === request.text)
        saved().session.draft = "";
      return {
        threadId: "thread",
        turnId: "new",
        epoch: 1,
        draftCleared: !keep,
      };
    });
    act(() => result.current.model.view!.respond());
    await waitFor(() => expect(mocks.sendTurn).toHaveBeenCalledTimes(1));
    await act(async () => {
      await result.current.page.navigation.selectSession("B");
    });
    await waitFor(() =>
      expect(result.current.page.conversation.snapshot?.session.id).toBe("B"),
    );
    await act(async () => {
      acknowledge();
      await gate;
    });
    expect(mocks.sendTurn.mock.calls[0][0].expectedPrimary.generatedReply).toBe(
      true,
    );
    expect(saved().session.draft).toBe(draft);
    expect(localStorage.getItem("pipeline.pendingDraft.A")).toBeNull();
  },
);
