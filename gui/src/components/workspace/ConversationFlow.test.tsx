import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { createRef } from "react";
import { saveAppPreferences } from "../../lib/appPreferences";
import { afterEach, beforeAll, beforeEach, expect, it, vi } from "vitest";
import { conversationView as view } from "../../test/conversationView";
import { preloadTranscript } from "../transcriptPreload";
import WorkspaceComposerMenu from "../WorkspaceComposerMenu";
import { createStreamStore } from "../../hooks/workspace/streamStore";
import type {
  ConversationSnapshot,
  ConversationTurn,
  TranscriptItem,
} from "../../lib/workbench/sessionTypes";

const queue = vi.hoisted(() => vi.fn());
vi.mock("../../lib/programClient", () => ({ programClient: { queue } }));
vi.mock("react-markdown", () => ({
  default: ({ children }: { children: string }) => <div>{children}</div>,
}));
vi.mock("../../lib/fileWorkspaceClient", () => ({
  workspaceFileAdapter: () => ({ readInline: vi.fn() }),
}));
vi.mock("../../lib/workbench/conversationClient", () => ({
  conversationClient: {},
}));
const copied = vi.hoisted(() => vi.fn());
vi.mock("../../lib/clipboard", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../lib/clipboard")>()),
  copyText: copied,
}));

beforeAll(preloadTranscript);
beforeEach(() => {
  queue.mockReset().mockResolvedValue([]);
  copied.mockReset().mockResolvedValue(true);
});
afterEach(() => vi.unstubAllGlobals());

const item = (
  id: string,
  kind: "userMessage" | "agentMessage",
  text: string,
  turnId: string | null = null,
  payload: Record<string, unknown> = {},
): TranscriptItem => ({
  id,
  turnId,
  providerItemId: id,
  itemKind: kind,
  payload: { text, ...payload },
  isFinal: true,
  createdAt: "2026-12-18T10:00:00Z",
  updatedAt: "2026-12-18T10:00:00Z",
});
const turn = (over: Partial<ConversationTurn> = {}): ConversationTurn => ({
  id: "t1",
  bindingId: "b",
  clientSubmissionId: "submission-1",
  providerTurnId: "p1",
  state: "completed",
  error: null,
  createdAt: "2026-12-18T10:00:00Z",
  updatedAt: "2026-12-18T10:00:00Z",
  terminalAt: "2026-12-18T10:00:05Z",
  ...over,
});
const snapshot = (
  turns: ConversationTurn[] = [],
  items: TranscriptItem[] = [],
  workspace: { id: string; name: string; root: null } | null = null,
) =>
  ({
    workspace,
    session: { id: "s", workspaceId: workspace?.id ?? null, overrides: {} },
    sequence: 1,
    activeBinding: null,
    turns,
    items,
  }) as unknown as ConversationSnapshot;

it("offers Retry for the newest failed response and a shortcut for a usage limit", () => {
  const onRetry = vi.fn();
  const asked = item("q", "userMessage", "Rerun table 2", "t1");
  const failed = turn({
    state: "failed",
    error: { message: "You’ve hit your usage limit. Try again at 3:04 PM." },
  });
  render(
    view({
      snapshot: snapshot([failed], [asked]),
      renderedItems: [asked],
      onRetry,
    }),
  );
  const row = screen.getByRole("group", { name: "Answer failed" });
  expect(row).toHaveTextContent(
    "The answer failed: You’ve hit your usage limit.",
  );
  expect(
    within(row).getByRole("button", { name: "Change model" }),
  ).toBeVisible();
  // A known cause is not framed as a possible bug.
  expect(within(row).queryByText(/Report this/)).toBeNull();
  fireEvent.click(within(row).getByRole("button", { name: "Retry" }));
  expect(onRetry).toHaveBeenCalledExactlyOnceWith("Rerun table 2");
  fireEvent.click(
    within(row).getByRole("button", { name: "Copy error details" }),
  );
  expect(copied).toHaveBeenCalledWith(
    expect.stringContaining("usage limit"),
    "error details",
  );
});

it("keeps Retry to the newest response and the report link to unknown causes", () => {
  const first = item("q1", "userMessage", "First", "old");
  const second = item("q2", "userMessage", "Second", "new");
  render(
    view({
      snapshot: snapshot(
        [
          turn({
            id: "old",
            state: "failed",
            error: "Context window exceeded",
          }),
          turn({ id: "new", state: "completed" }),
        ],
        [first, second],
      ),
      renderedItems: [first, second],
      onRetry: vi.fn(),
    }),
  );
  const row = screen.getByRole("group", { name: "Answer failed" });
  expect(within(row).queryByRole("button", { name: "Retry" })).toBeNull();
  expect(row).toHaveTextContent(/Report this/);
});

it("shows approvals at the end of the transcript and brings them back from the pill", () => {
  const followLatestRef = { current: false };
  const transcriptRef = createRef<HTMLDivElement>();
  const answer = item("a", "agentMessage", "I will rerun the script.");
  const scrolled = vi.fn();
  Element.prototype.scrollIntoView = scrolled;
  render(
    view({
      snapshot: snapshot([], [answer]),
      renderedItems: [answer],
      active: true,
      followLatestRef,
      transcriptRef,
      requestCount: 1,
      waitingFor: "Run a command?",
      requests: (
        <div role="group" tabIndex={-1} aria-label="Run a command?">
          <button>Allow once</button>
        </div>
      ),
    }),
  );
  const log = screen.getByRole("log", { name: "Messages" });
  const card = within(log).getByRole("group", { name: "Run a command?" });
  expect(
    answer &&
      screen
        .getByText("I will rerun the script.")
        .compareDocumentPosition(card) & Node.DOCUMENT_POSITION_FOLLOWING,
  ).toBeTruthy();
  expect(
    document.querySelector(".workspace-conversation-notices"),
  ).not.toContainElement(card);
  // The response is waiting on the researcher, and a screen reader hears it.
  expect(
    screen.getByText("ChatGPT is waiting for your approval: Run a command?"),
  ).toHaveAttribute("role", "status");
  // Scrolled away (the transcript does not follow), the pill brings it back.
  fireEvent.wheel(transcriptRef.current!, { deltaY: -10 });
  Object.defineProperty(transcriptRef.current!, "scrollTop", {
    configurable: true,
    value: 10,
  });
  fireEvent.wheel(transcriptRef.current!, { deltaY: -10 });
  fireEvent.click(
    screen.getByRole("button", { name: "1 approval waiting. Review" }),
  );
  expect(card).toHaveFocus();
  expect(scrolled).toHaveBeenCalled();
});

it("announces when an answer starts and ends, with the start of what it says", async () => {
  vi.useFakeTimers();
  try {
    const streamStore = createStreamStore();
    const page = render(
      view({ snapshot: snapshot(), active: true, streamStore }),
    );
    expect(screen.getByText("ChatGPT is responding…")).toHaveAttribute(
      "role",
      "status",
    );
    act(() => streamStore.set("The **coefficient** falls to 0.31."));
    page.rerender(view({ snapshot: snapshot(), streamStore }));
    await act(async () => void vi.advanceTimersByTime(300));
    expect(
      screen.getByText("ChatGPT answered: The coefficient falls to 0.31."),
    ).toHaveAttribute("role", "status");
  } finally {
    vi.useRealTimers();
  }
});

/** A waiting message as the host lists it. */
const waiting = (over: Record<string, unknown> = {}) => ({
  id: "f1",
  position: 1,
  revision: 1,
  request: { text: "Then cluster by state" },
  state: "queued",
  fingerprint: "hash",
  result: null,
  submissionId: "followup-1",
  automatic: false,
  held: false,
  ...over,
});
const queueOptions = () => ({
  model: "",
  effort: "",
  revision: 0,
  onRefresh: vi.fn().mockResolvedValue(undefined),
  onError: vi.fn(),
});

it("queues by button while an approval waits, then edits or removes without stopping", async () => {
  const props = {
    active: true,
    snapshot: snapshot([turn({ state: "inProgress", terminalAt: null })]),
    requestCount: 1,
    waitingFor: "Run a command?",
    queue: queueOptions(),
    onStop: vi.fn(),
    onDraft: vi.fn(),
  };
  queue.mockImplementation(
    async (_session: string, action: { action: string }) =>
      action.action === "enqueue" ? [waiting({ automatic: true })] : [],
  );
  const page = render(view({ ...props, draft: "  " }));
  const stop = screen.getByRole("button", { name: "Stop answer" });
  expect(screen.queryByRole("button", { name: "Queue" })).toBeNull();
  for (const action of ["Edit", "Remove"]) {
    page.rerender(view({ ...props, draft: "Then cluster by state" }));
    fireEvent.click(screen.getByRole("button", { name: "Queue" }));
    expect(screen.getByRole("textbox", { name: "Message" })).toHaveFocus();
    await screen.findByText("Queued, sends when ChatGPT finishes");
    expect(props.onDraft).toHaveBeenLastCalledWith("");
    page.rerender(view(props));
    fireEvent.click(screen.getByRole("button", { name: action }));
    await waitFor(() =>
      expect(
        screen.queryByRole("list", { name: "Queued messages" }),
      ).toBeNull(),
    );
    expect(queue).toHaveBeenLastCalledWith(
      "s",
      expect.objectContaining({ action: "control", control: "cancel" }),
    );
    expect(props.onDraft).toHaveBeenLastCalledWith(
      action === "Edit" ? "Then cluster by state" : "",
    );
  }
  expect(props.onStop).not.toHaveBeenCalled();
  fireEvent.click(stop);
  expect(props.onStop).toHaveBeenCalledOnce();
});

it("keeps a failed enqueue in the draft when the response ends during the click", async () => {
  let fail!: (reason: Error) => void;
  const pending = new Promise<never>((_, reject) => {
    fail = reject;
  });
  queue.mockImplementation((_session: string, action: { action: string }) =>
    action.action === "enqueue" ? pending : Promise.resolve([]),
  );
  const props = {
    draft: "Check Table 2",
    snapshot: snapshot(),
    onSend: vi.fn(),
    onDraft: vi.fn(),
    queue: queueOptions(),
  };
  const page = render(view({ ...props, active: true }));
  fireEvent.click(screen.getByRole("button", { name: "Queue" }));
  page.rerender(view(props));
  expect(screen.getByRole("button", { name: "Send" })).toBeDisabled();
  fireEvent.keyDown(screen.getByRole("textbox"), { key: "Enter" });
  expect(props.onSend).not.toHaveBeenCalled();
  await act(async () => fail(new Error("Queue unavailable")));
  expect(props.queue.onError).toHaveBeenCalledWith("Queue unavailable");
  expect(props.onDraft).not.toHaveBeenCalled();
  expect(screen.getByRole("textbox")).toHaveValue(props.draft);
  expect(screen.getByRole("button", { name: "Send" })).toBeEnabled();
});

it("uses the modified shortcut to queue once and excludes second recipients", async () => {
  saveAppPreferences({ sendShortcut: "mod-enter" });
  try {
    const props = {
      active: true,
      draft: "Then cluster by state",
      snapshot: snapshot(),
      onDraft: vi.fn(),
      queue: queueOptions(),
    };
    const second = {
      name: "Claude",
      first: "ChatGPT",
      live: null,
      choices: [],
      choose: vi.fn(),
      setRecipient: vi.fn(),
      askOpinion: vi.fn(),
      respond: vi.fn(),
    };
    queue.mockImplementation(
      async (_session: string, action: { action: string }) =>
        action.action === "enqueue" ? [waiting({ automatic: true })] : [],
    );
    const page = render(view(props));
    const field = screen.getByRole("textbox");
    for (const recipient of ["both", "second"] as const) {
      page.rerender(view({ ...props, second: { ...second, recipient } }));
      expect(screen.queryByRole("button", { name: "Queue" })).toBeNull();
      fireEvent.keyDown(field, { key: "Enter", metaKey: true });
    }
    page.rerender(view(props));
    expect(screen.getByRole("button", { name: "Queue" })).toBeEnabled();
    fireEvent.keyDown(field, { key: "Enter" });
    fireEvent.keyDown(field, { key: "Enter", metaKey: true });
    await waitFor(() =>
      expect(props.onDraft).toHaveBeenCalledExactlyOnceWith(""),
    );
    expect(
      queue.mock.calls.filter(([, action]) => action.action === "enqueue"),
    ).toHaveLength(1);
  } finally {
    act(() => saveAppPreferences({ sendShortcut: "enter" }));
  }
});

it("queues the draft on Enter and leaves sending it to the host", async () => {
  let rows: unknown[] = [];
  queue.mockImplementation(async (_s: string, action: { action: string }) => {
    if (action.action === "enqueue") rows = [waiting({ automatic: true })];
    return rows;
  });
  const onDraft = vi.fn();
  const options = queueOptions();
  const first = item("q1", "userMessage", "First", "t1");
  const props = {
    snapshot: snapshot([turn({ state: "inProgress", terminalAt: null })]),
    active: true,
    disabled: true,
    canEditDraft: true,
    draft: "Then cluster by state",
    onDraft,
    queue: options,
  };
  const page = render(view(props));
  const field = screen.getByRole("textbox", { name: "Message" });
  expect(field).toHaveAttribute(
    "placeholder",
    "Write your next message. It sends when ChatGPT finishes.",
  );
  fireEvent.keyDown(field, { key: "Enter" });
  await waitFor(() => expect(onDraft).toHaveBeenCalledWith(""));
  expect(queue).toHaveBeenCalledWith(
    "s",
    expect.objectContaining({
      action: "enqueue",
      text: "Then cluster by state",
      whenDone: true,
    }),
  );
  const list = screen.getByRole("list", { name: "Queued messages" });
  expect(list).toHaveTextContent("Queued, sends when ChatGPT finishes");

  // The host sent it. It stays in view until the transcript has it.
  rows = [waiting({ state: "running" })];
  const next = turn({
    id: "t2",
    clientSubmissionId: "followup-1",
    state: "inProgress",
    terminalAt: null,
  });
  const sending = {
    ...props,
    draft: "",
    snapshot: snapshot([turn(), next], [first]),
    queue: { ...options, revision: 1 },
  };
  page.rerender(view(sending));
  expect(await screen.findByText("Sent to ChatGPT")).toBeVisible();
  const asked = item("q2", "userMessage", "Then cluster by state", "t2");
  page.rerender(
    view({ ...sending, snapshot: snapshot([turn(), next], [first, asked]) }),
  );
  expect(screen.queryByRole("list", { name: "Queued messages" })).toBeNull();
  // The page never sends one by itself, so nothing goes out twice.
  expect(queue).not.toHaveBeenCalledWith(
    "s",
    expect.objectContaining({ action: "run" }),
  );
});

it("queues a draft without sending it while nothing runs", async () => {
  let rows: unknown[] = [];
  queue.mockImplementation(async (_s: string, action: { action: string }) => {
    if (action.action === "enqueue") rows = [waiting()];
    return rows;
  });
  const onDraft = vi.fn();
  const onSend = vi.fn();
  const shown = snapshot([turn()]);
  const props = {
    snapshot: shown,
    canEditDraft: true,
    onDraft,
    onSend,
    queue: queueOptions(),
    composerMenu: (onQueueDraft?: () => void) => (
      <WorkspaceComposerMenu
        snapshot={shown}
        disabled={false}
        onSnapshot={vi.fn()}
        onBusy={vi.fn()}
        onMoveToProject={vi.fn(async () => true)}
        onProjectCreated={vi.fn()}
        onQueueDraft={onQueueDraft}
      />
    ),
  };
  const page = render(view({ ...props, draft: "" }));
  const open = () => {
    fireEvent.click(screen.getByRole("button", { name: "Add to message" }));
    return screen.getByRole("menuitem", { name: "Queue without sending" });
  };
  expect(open()).toBeDisabled();
  fireEvent.click(screen.getByRole("button", { name: "Add to message" }));
  page.rerender(view({ ...props, draft: "Then cluster by state" }));
  fireEvent.click(open());
  await waitFor(() => expect(onDraft).toHaveBeenCalledWith(""));
  expect(queue).toHaveBeenCalledWith(
    "s",
    expect.objectContaining({
      action: "enqueue",
      text: "Then cluster by state",
      whenDone: false,
    }),
  );
  expect(screen.getByRole("button", { name: "Send now" })).toBeEnabled();
  expect(onSend).not.toHaveBeenCalled();
  expect(queue).not.toHaveBeenCalledWith(
    "s",
    expect.objectContaining({ action: "run" }),
  );
});

it("holds a queued message when the response is stopped", async () => {
  queue.mockResolvedValue([waiting({ automatic: true })]);
  const options = queueOptions();
  const props = {
    snapshot: snapshot([turn({ state: "inProgress", terminalAt: null })]),
    active: true,
    disabled: true,
    canEditDraft: true,
    queue: options,
  };
  const page = render(view(props));
  await screen.findByText("Queued, sends when ChatGPT finishes");
  queue.mockResolvedValue([waiting({ held: true })]);
  page.rerender(
    view({
      ...props,
      active: false,
      disabled: false,
      snapshot: snapshot([turn({ state: "interrupted" })]),
      queue: { ...options, revision: 1 },
    }),
  );
  expect(
    await screen.findByText("Queued. Not sent because the answer stopped."),
  ).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Send now" }));
  await waitFor(() =>
    expect(queue).toHaveBeenCalledWith("s", {
      action: "run",
      id: "f1",
      fingerprint: "hash",
    }),
  );
  await waitFor(() => expect(options.onRefresh).toHaveBeenCalled());
});

it("shows waiting messages whenever their conversation opens, with why one was refused", async () => {
  queue.mockImplementation(async (session: string) =>
    session === "s"
      ? [
          waiting({
            result: {
              lastAttempt: {
                notSent: true,
                error: { message: "The folder Code isn’t set up here." },
              },
            },
          }),
        ]
      : [],
  );
  const props = { snapshot: snapshot([turn()]), queue: queueOptions() };
  const page = render(view(props));
  expect(
    await screen.findByText(
      "Queued. Not sent: The folder Code isn’t set up here.",
    ),
  ).toBeVisible();
  const other = {
    ...snapshot([turn()]),
    session: { id: "other", workspaceId: null, overrides: {} },
  } as unknown as ConversationSnapshot;
  page.rerender(view({ ...props, snapshot: other }));
  await waitFor(() =>
    expect(screen.queryByRole("list", { name: "Queued messages" })).toBeNull(),
  );
  page.rerender(view(props));
  expect(
    await screen.findByRole("list", { name: "Queued messages" }),
  ).toHaveTextContent("Then cluster by state");
});

it("offers no Stop and no Dismiss while the host sends a waiting message", async () => {
  const waiting = {
    id: "q",
    revision: 2,
    state: "dispatching",
    automatic: true,
    held: false,
    request: { text: "Then cluster" },
    result: null,
  };
  queue.mockResolvedValue([waiting]);
  const onStop = vi.fn();
  const props = {
    onStop,
    snapshot: snapshot([turn()]),
    queue: { model: "", effort: "", onRefresh: vi.fn(), onError: vi.fn() },
  };
  // The claim is a moment ahead of the turn, so nothing looks busy yet.
  const { rerender } = render(view(props));
  expect(await screen.findByText("Sending…")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Dismiss" })).toBeNull();
  rerender(view({ ...props, active: true, starting: true }));
  expect(screen.getByRole("button", { name: "Sending…" })).toBeDisabled();
  expect(screen.queryByRole("button", { name: "Stop answer" })).toBeNull();
  fireEvent.keyDown(screen.getByRole("textbox"), { key: "Escape" });
  expect(onStop).not.toHaveBeenCalled();
});

it("keeps what is typed while a message is being queued", async () => {
  let saved!: (rows: unknown) => void;
  queue.mockImplementation((_session: string, action: { action: string }) =>
    action.action === "enqueue"
      ? new Promise((resolve) => (saved = resolve))
      : Promise.resolve([]),
  );
  const onDraft = vi.fn();
  const props = {
    onDraft,
    active: true,
    snapshot: snapshot([turn({ state: "inProgress", terminalAt: null })]),
    queue: { model: "", effort: "", onRefresh: vi.fn(), onError: vi.fn() },
  };
  const { rerender } = render(view({ ...props, draft: "Cluster by state" }));
  fireEvent.keyDown(screen.getByRole("textbox"), { key: "Enter" });
  await waitFor(() => expect(saved).toBeDefined());
  rerender(view({ ...props, draft: "Cluster by state and by year" }));
  await act(async () =>
    saved([
      { id: "q", revision: 1, state: "queued", request: { text: "Cluster" } },
    ]),
  );
  expect(onDraft).toHaveBeenCalledExactlyOnceWith("and by year");
});

it("lets a message whose sending was cut off be dismissed", async () => {
  queue.mockImplementation(async (_s: string, action: { action: string }) =>
    action.action === "reconcile"
      ? [waiting({ state: "attention", revision: 2 })]
      : action.action === "control"
        ? []
        : [waiting({ state: "dispatching" })],
  );
  render(view({ snapshot: snapshot([turn()]), queue: queueOptions() }));
  await screen.findByText(
    "Not confirmed. Check the conversation before sending it again.",
  );
  fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
  await waitFor(() =>
    expect(queue).toHaveBeenCalledWith("s", {
      action: "control",
      id: "f1",
      revision: 2,
      control: "dismiss",
    }),
  );
});

it("offers Retry on the newest failed response of a longer conversation", () => {
  const onRetry = vi.fn();
  const items = [
    item("q1", "userMessage", "First", "t1"),
    item("a1", "agentMessage", "Answer", "t1"),
    item("q2", "userMessage", "Rerun table 2", "t2"),
  ];
  render(
    view({
      snapshot: snapshot(
        [
          turn(),
          turn({
            id: "t2",
            state: "failed",
            createdAt: "2026-12-18T10:01:00Z",
            error: { message: "You’ve hit your usage limit." },
          }),
        ],
        items,
      ),
      renderedItems: items,
      onRetry,
    }),
  );
  const row = screen.getByRole("group", { name: "Answer failed" });
  fireEvent.click(within(row).getByRole("button", { name: "Retry" }));
  expect(onRetry).toHaveBeenCalledWith("Rerun table 2");
});

it("adds a queued message to the running response, where the connection can take one", async () => {
  const queued = {
    id: "f1",
    position: 1,
    revision: 1,
    request: { text: "Use the 2019 wave" },
    state: "queued",
    fingerprint: "hash",
    result: null,
  };
  let rows = [queued];
  queue.mockImplementation(async (_s: string, action: { action: string }) => {
    if (action.action === "steer") rows = [];
    return rows;
  });
  const options = {
    model: "",
    effort: "",
    onRefresh: vi.fn(),
    onError: vi.fn(),
  };
  const running = {
    snapshot: snapshot([turn({ state: "inProgress", terminalAt: null })]),
    active: true,
    disabled: true,
    canEditDraft: true,
  };
  // While the second model answers, the queue only waits.
  const page = render(view({ ...running, queue: options }));
  const list = await screen.findByRole("list", { name: "Queued messages" });
  expect(within(list).queryByRole("button", { name: "Send now" })).toBeNull();
  page.rerender(view({ ...running, queue: { ...options, joinable: true } }));
  fireEvent.click(within(list).getByRole("button", { name: "Send now" }));
  expect(await screen.findByText("Sent to ChatGPT")).toBeVisible();
  expect(list).toHaveTextContent("Use the 2019 wave");
  expect(within(list).queryByRole("button")).toBeNull();
  expect(queue).toHaveBeenLastCalledWith("s", {
    action: "steer",
    id: "f1",
    fingerprint: "hash",
  });
  // It joined the response: nothing starts, now or when the response ends.
  page.rerender(
    view({
      ...running,
      active: false,
      disabled: false,
      snapshot: snapshot([turn()]),
      queue: { ...options, joinable: true },
    }),
  );
  await waitFor(() =>
    expect(screen.queryByRole("list", { name: "Queued messages" })).toBeNull(),
  );
  expect(queue).not.toHaveBeenCalledWith(
    "s",
    expect.objectContaining({ action: "run" }),
  );
});

it("keeps an added message in the queue when the response had already ended", async () => {
  const queued = {
    id: "f1",
    position: 1,
    revision: 1,
    request: { text: "Use the 2019 wave" },
    state: "queued",
    fingerprint: "hash",
    result: null,
  };
  queue.mockImplementation(async (_s: string, action: { action: string }) => {
    if (action.action === "steer")
      throw new Error("The response has already finished.");
    return [queued];
  });
  const onError = vi.fn();
  render(
    view({
      snapshot: snapshot([turn({ state: "inProgress", terminalAt: null })]),
      active: true,
      disabled: true,
      canEditDraft: true,
      queue: {
        joinable: true,
        model: "",
        effort: "",
        onRefresh: vi.fn(),
        onError,
      },
    }),
  );
  fireEvent.click(await screen.findByRole("button", { name: "Send now" }));
  await waitFor(() =>
    expect(onError).toHaveBeenCalledWith("The response has already finished."),
  );
  expect(screen.getByRole("button", { name: "Send now" })).toBeEnabled();
  expect(screen.queryByText("Sent to ChatGPT")).toBeNull();
});

it("opens an empty conversation with starting points that fit its sources", () => {
  const onDraft = vi.fn();
  render(
    view({
      snapshot: snapshot([], [], {
        id: "w",
        name: "Minimum wage",
        root: null,
      }),
      sourceRoles: ["main", "data_dictionary"],
      onDraft,
    }),
  );
  expect(screen.getByText("What are you working on?")).toBeVisible();
  const starters = screen.getByRole("group", { name: "Starting points" });
  fireEvent.click(
    within(starters).getByRole("button", { name: "Summarize the main paper" }),
  );
  expect(onDraft).toHaveBeenCalledWith("Summarize the main paper");
});

it("orders message actions, keeps the latest answer’s in view, and edits the last prompt", () => {
  const onDraft = vi.fn();
  const asked = item("q", "userMessage", "Which tables changed?");
  const answer = item("a", "agentMessage", "Table 2 changed.", null, {
    runtime: "claude",
    model: "opus",
  });
  render(
    view({
      snapshot: snapshot([], [asked, answer]),
      renderedItems: [asked, answer],
      draft: "",
      onDraft,
      modelName: (id) => (id === "opus" ? "Opus" : id),
    }),
  );
  const reply = screen.getByRole("article", { name: "Claude message, Opus" });
  expect(reply).toHaveAttribute("data-latest", "true");
  expect(reply).toHaveTextContent("Claude· Opus");
  const actions = within(reply).getByRole("group", {
    name: "Answer actions",
  });
  expect(
    within(actions)
      .getAllByRole("button")
      .map((button) => button.getAttribute("aria-label")),
  ).toEqual(["Copy answer", "Quote in reply", "More answer actions"]);
  fireEvent.click(
    within(actions).getByRole("button", { name: "Quote in reply" }),
  );
  expect(onDraft).toHaveBeenLastCalledWith("> Table 2 changed.\n\n");
  fireEvent.click(
    within(actions).getByRole("button", { name: "More answer actions" }),
  );
  expect(
    screen.getAllByRole("menuitem").map((entry) => entry.textContent),
  ).toEqual(["Copy as plain text"]);
  fireEvent.keyDown(document.activeElement!, { key: "Escape" });
  const prompt = screen.getByRole("article", { name: "You message" });
  expect(prompt).not.toHaveAttribute("data-latest");
  fireEvent.click(
    within(prompt).getByRole("button", { name: "Edit and send again" }),
  );
  expect(onDraft).toHaveBeenLastCalledWith("Which tables changed?");
});

it("names a saved ChatGPT answer by the model its turn recorded", () => {
  // App Server items carry no runtime; the store adds the turn's model.
  const answer = item("a", "agentMessage", "Two concerns.", null, {
    model: "gpt-5.5",
  });
  render(
    view({
      snapshot: snapshot([], [answer]),
      renderedItems: [answer],
      modelName: (id) => (id === "gpt-5.5" ? "GPT-5.5" : id),
    }),
  );
  expect(
    screen.getByRole("article", { name: "ChatGPT message, GPT-5.5" }),
  ).toHaveTextContent("ChatGPT· GPT-5.5");
});

it("names the streaming answer by family and model, as the saved one will be", () => {
  const streamStore = createStreamStore();
  streamStore.set("Working on it");
  render(
    view({
      snapshot: snapshot(),
      assistantName: "Claude",
      liveModel: "Opus",
      active: true,
      streamStore,
    }),
  );
  const live = screen.getByText("Working on it").closest("article")!;
  expect(live).toHaveTextContent("Claude· Opus");
});

it("says what to do with a pasted picture, and lets text through", () => {
  render(view({ snapshot: snapshot(), canEditDraft: true }));
  const field = screen.getByRole("textbox", { name: "Message" });
  const files = [new File(["x"], "image.png", { type: "image/png" })];
  // A table copied from a spreadsheet carries a picture of itself.
  fireEvent.paste(field, {
    clipboardData: { files, getData: () => "a\tb" },
  });
  expect(screen.queryByText(/Pictures can’t be pasted/)).toBeNull();
  fireEvent.paste(field, { clipboardData: { files, getData: () => "" } });
  expect(
    screen.getByText(/Pictures can’t be pasted.*Files from this computer/),
  ).toBeVisible();
  fireEvent.change(field, { target: { value: "Look at figure 2" } });
  expect(screen.queryByText(/Pictures can’t be pasted/)).toBeNull();
});
