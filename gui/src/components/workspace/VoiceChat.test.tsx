import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import type {
  ConversationSnapshot,
  TranscriptItem,
} from "../../lib/workbench/sessionTypes";
import type { VoiceEvent } from "../../lib/workbench/voiceClient";
import VoiceChat from "./VoiceChat";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({
  invoke,
  Channel: class {
    id = invoke.mock.calls.length + 1;
    constructor(public receive: (event: VoiceEvent) => void) {}
  },
}));

const send = vi.fn<(text: string, id: string) => Promise<boolean>>();
beforeEach(() => {
  invoke.mockReset().mockResolvedValue(undefined);
  send.mockReset().mockResolvedValue(true);
});

function message(text: string, phase?: string): TranscriptItem {
  return {
    id: text,
    turnId: "turn",
    providerItemId: text,
    itemKind: "agentMessage",
    payload: { text, phase },
    isFinal: true,
    createdAt: "now",
    updatedAt: "now",
  };
}

function view(
  id = "older",
  busy = false,
  state = "completed",
  items = [message("**Yes**, see [Table 1](paper.pdf).")],
) {
  const snapshot: ConversationSnapshot = {
    session: {
      id: "one",
      workspaceId: null,
      paperId: null,
      title: "Chat",
      presetId: null,
      overrides: {},
      draft: "",
      revision: 1,
      archivedAt: null,
      createdAt: "now",
      updatedAt: "now",
    },
    activeBinding: null,
    workspace: null,
    sequence: 1,
    turns: [
      {
        id: "turn",
        clientSubmissionId: id,
        bindingId: "binding",
        providerTurnId: "reply",
        state,
        terminalAt: state === "inProgress" ? null : "now",
        error: null,
        createdAt: "now",
        updatedAt: "now",
      },
    ],
    items,
  };
  return (
    <VoiceChat
      snapshot={snapshot}
      assistant="ChatGPT"
      busy={busy}
      onSend={send}
    />
  );
}

const click = (name: string) =>
  fireEvent.click(screen.getByRole("button", { name }));
const starts = () =>
  invoke.mock.calls
    .filter(([name]) => name === "workbench_voice_start")
    .map(([, args]) => args);
async function event(index: number, kind: VoiceEvent["kind"], text = "") {
  await act(async () => starts()[index].events.receive({ kind, text }));
}
function start() {
  const page = render(view());
  click("Voice chat");
  expect(invoke).not.toHaveBeenCalled();
  expect(screen.getByText(/sends the text when you pause/)).toBeVisible();
  click("Start talking");
  expect(starts()[0].text).toBeNull();
  return page;
}

it("sends once, waits for the matching completed reply, reads it and listens again", async () => {
  const page = start();
  await event(0, "listening");
  await event(0, "partial", "Check the");
  expect(screen.getByText("Check the")).toBeVisible();
  expect(send).not.toHaveBeenCalled();
  await event(0, "final", " Check the estimates. ");
  await event(0, "final", "Duplicate");
  expect(send).toHaveBeenCalledExactlyOnceWith(
    "Check the estimates.",
    expect.stringMatching(/^submission-/),
  );
  const id = send.mock.calls[0][1];
  page.rerender(view(id, true, "inProgress"));
  page.rerender(view(id, false, "inProgress"));
  page.rerender(view("another"));
  expect(starts()).toHaveLength(1);
  const items = [
    message("**Yes**, see [Table 1](paper.pdf).", "final_answer"),
    message("progress", "commentary"),
    message("truncated", "incomplete"),
    { ...message("unrelated"), turnId: "elsewhere" },
    { ...message("tool"), itemKind: "commandExecution" },
    { ...message("partial"), isFinal: false },
  ];
  page.rerender(view(id, false, "completed", items));
  await waitFor(() => expect(starts()[1]?.text).toBe("Yes, see Table 1."));
  page.rerender(view(id));
  expect(starts()).toHaveLength(2);
  await event(1, "spoken");
  expect(starts()).toHaveLength(3);
  expect(starts()[2].text).toBeNull();
  await event(2, "final", "Which sample?");
  expect(send).toHaveBeenCalledTimes(2);
  expect(send.mock.calls[1][1]).not.toBe(id);
});

it("drops late transcriptions after muting, Escape and leaving the conversation", async () => {
  const page = start();
  await event(0, "partial", "A draft");
  click("Mute mic");
  await event(0, "final", "Do not send");
  expect(invoke).toHaveBeenCalledWith("workbench_voice_stop", {
    id: starts()[0].events.id,
  });
  click("Resume");
  fireEvent.keyDown(document, { key: "Escape" });
  await event(1, "final", "Do not send");
  click("Voice chat");
  click("Start talking");
  page.unmount();
  await event(2, "final", "Do not send");
  expect(send).not.toHaveBeenCalled();
  expect(
    invoke.mock.calls.filter(([name]) => name === "workbench_voice_stop"),
  ).toHaveLength(3);
});

it("honors End even before the native operation registers", async () => {
  let ready!: () => void;
  invoke.mockImplementationOnce(
    () =>
      new Promise<void>((resolve) => {
        ready = resolve;
      }),
  );
  start();
  click("End voice chat");
  await event(0, "final", "Do not send");
  expect(invoke).toHaveBeenCalledTimes(1);
  await act(async () => ready());
  expect(invoke).toHaveBeenLastCalledWith("workbench_voice_stop", {
    id: starts()[0].events.id,
  });
  expect(send).not.toHaveBeenCalled();
});

it("allows interruption during playback without letting a late completion restart the mic", async () => {
  const page = start();
  await event(0, "final", "Read the table");
  page.rerender(view(send.mock.calls[0][1]));
  fireEvent.click(await screen.findByRole("button", { name: "Skip answer" }));
  await event(1, "spoken");
  expect(starts().map(({ text }) => text)).toEqual([
    null,
    "Yes, see Table 1.",
    null,
  ]);
  await event(2, "listening");
  fireEvent.blur(window);
  await event(2, "final", "Not in the foreground");
  expect(send).toHaveBeenCalledTimes(1);
  expect(screen.getByRole("button", { name: "Voice chat" })).toBeVisible();
});

it("requires a manual retry after speech errors or silence", async () => {
  start();
  await event(0, "error", "Check microphone access.");
  expect(screen.getByRole("alert")).toHaveTextContent(
    "Check microphone access.",
  );
  click("Retry");
  await event(1, "final", " ");
  expect(screen.getByRole("alert")).toHaveTextContent("No speech");
  expect(send).not.toHaveBeenCalled();
  expect(starts()).toHaveLength(2);
});

it.each(["failed", "interrupted", "refused", "ended", "commentary"])(
  "leaves audio off after a %s turn",
  async (outcome) => {
    if (outcome === "refused") send.mockResolvedValueOnce(false);
    const page = start();
    await event(0, "final", "Question");
    if (outcome === "ended") click("End voice chat");
    const state = ["failed", "interrupted"].includes(outcome)
      ? outcome
      : "completed";
    page.rerender(
      view(send.mock.calls[0][1], false, state, [
        message("Note", outcome === "commentary" ? "commentary" : undefined),
      ]),
    );
    expect(
      screen.getByRole("button", { name: "Voice chat" }),
    ).toBeInTheDocument();
    expect(starts()).toHaveLength(1);
    expect(send).toHaveBeenCalledTimes(1);
  },
);
