import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { createRef, type ComponentProps } from "react";
import { afterEach, beforeAll, beforeEach, expect, it, vi } from "vitest";
import WorkspaceConversationView from "../WorkspaceConversationView";
import { preloadTranscript } from "../transcriptPreload";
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

const view = (
  props: Partial<ComponentProps<typeof WorkspaceConversationView>> = {},
) => (
  <WorkspaceConversationView
    header={null}
    requests={null}
    composerMenu={null}
    contextTray={null}
    snapshot={null}
    renderedItems={[]}
    totalItems={props.renderedItems?.length ?? 0}
    transcriptEnd={props.renderedItems?.length ?? 0}
    pendingUser={null}
    streamStore={createStreamStore()}
    selectedMessage={null}
    transcriptStart={0}
    transcriptRef={createRef()}
    messageRef={createRef()}
    error={null}
    draft=""
    disabled={false}
    active={false}
    submitting={false}
    contextBusy={false}
    onDraft={vi.fn()}
    onSend={vi.fn()}
    onStop={vi.fn()}
    onLatest={vi.fn()}
    onEarlier={vi.fn()}
    onNewer={vi.fn()}
    followLatestRef={{ current: true }}
    {...props}
  />
);

it("offers Retry for the newest failed response and a shortcut for a usage limit", () => {
  const onRetry = vi.fn();
  const asked = item("q", "userMessage", "Rerun table 2", "t1");
  const failed = turn({
    state: "failed",
    error: { message: "You've hit your usage limit. Try again at 3:04 PM." },
  });
  render(
    view({
      snapshot: snapshot([failed], [asked]),
      renderedItems: [asked],
      onRetry,
    }),
  );
  const row = screen.getByRole("group", { name: "Response failed" });
  expect(row).toHaveTextContent(
    "The response failed: You've hit your usage limit.",
  );
  expect(
    within(row).getByRole("button", { name: "Change model" }),
  ).toBeVisible();
  // A known cause is not framed as a possible bug.
  expect(within(row).queryByText(/GitHub Issues/)).toBeNull();
  fireEvent.click(within(row).getByRole("button", { name: "Retry" }));
  expect(onRetry).toHaveBeenCalledExactlyOnceWith("Rerun table 2");
  fireEvent.click(within(row).getByRole("button", { name: "Copy details" }));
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
          turn({ id: "new", state: "completed" }),
          turn({
            id: "old",
            state: "failed",
            error: "Context window exceeded",
          }),
        ],
        [first, second],
      ),
      renderedItems: [first, second],
      onRetry: vi.fn(),
    }),
  );
  const row = screen.getByRole("group", { name: "Response failed" });
  expect(within(row).queryByRole("button", { name: "Retry" })).toBeNull();
  expect(row).toHaveTextContent(/GitHub Issues/);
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

it("announces when a reply starts and ends, with the start of what it says", async () => {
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
      screen.getByText("ChatGPT replied: The coefficient falls to 0.31."),
    ).toHaveAttribute("role", "status");
  } finally {
    vi.useRealTimers();
  }
});

it("queues the draft on Enter while a response runs and sends it when the response completes", async () => {
  const queued = {
    id: "f1",
    position: 1,
    revision: 1,
    request: { text: "Then cluster by state" },
    state: "queued",
    fingerprint: "hash",
    result: null,
  };
  queue.mockImplementation(
    async (_session: string, action: { action: string }) =>
      action.action === "enqueue"
        ? [queued]
        : action.action === "run"
          ? []
          : [],
  );
  const onDraft = vi.fn();
  const options = {
    model: "",
    effort: "",
    onDispatch: vi.fn(),
    onRefresh: vi.fn().mockResolvedValue(undefined),
    onError: vi.fn(),
  };
  const running = turn({ state: "inProgress", terminalAt: null });
  const props = {
    snapshot: snapshot([running]),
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
    }),
  );
  const list = screen.getByRole("list", { name: "Queued messages" });
  expect(list).toHaveTextContent("Queued, sends when ChatGPT finishes");
  // The response completes: the queued message goes out once, by itself.
  page.rerender(
    view({
      ...props,
      active: false,
      disabled: false,
      draft: "",
      snapshot: snapshot([turn()]),
    }),
  );
  await waitFor(() =>
    expect(queue).toHaveBeenCalledWith("s", {
      action: "run",
      id: "f1",
      fingerprint: "hash",
    }),
  );
  expect(options.onDispatch).toHaveBeenCalledWith(true);
  await waitFor(() => expect(options.onRefresh).toHaveBeenCalled());
});

it("holds a queued message when the response is stopped", async () => {
  const queued = {
    id: "f1",
    position: 1,
    revision: 1,
    request: { text: "Next" },
    state: "queued",
    fingerprint: "hash",
    result: null,
  };
  queue.mockImplementation(async (_s: string, action: { action: string }) =>
    action.action === "list" ? [] : [queued],
  );
  const options = {
    model: "",
    effort: "",
    onDispatch: vi.fn(),
    onRefresh: vi.fn(),
    onError: vi.fn(),
  };
  const props = {
    snapshot: snapshot([turn({ state: "inProgress", terminalAt: null })]),
    active: true,
    disabled: true,
    canEditDraft: true,
    draft: "Next",
    queue: options,
  };
  const page = render(view(props));
  fireEvent.keyDown(screen.getByRole("textbox", { name: "Message" }), {
    key: "Enter",
  });
  await screen.findByRole("list", { name: "Queued messages" });
  page.rerender(
    view({
      ...props,
      active: false,
      disabled: false,
      snapshot: snapshot([turn({ state: "interrupted" })]),
    }),
  );
  expect(
    await screen.findByText("Queued. Not sent because the response stopped."),
  ).toBeVisible();
  expect(queue).not.toHaveBeenCalledWith(
    "s",
    expect.objectContaining({ action: "run" }),
  );
  fireEvent.click(screen.getByRole("button", { name: "Send now" }));
  await waitFor(() =>
    expect(queue).toHaveBeenCalledWith(
      "s",
      expect.objectContaining({ action: "run", id: "f1" }),
    ),
  );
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
    onDispatch: vi.fn(),
    onRefresh: vi.fn(),
    onError: vi.fn(),
  };
  const running = {
    snapshot: snapshot([turn({ state: "inProgress", terminalAt: null })]),
    active: true,
    disabled: true,
    canEditDraft: true,
  };
  // A direct API request is already sent, so its queue only waits.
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
  expect(options.onDispatch).not.toHaveBeenCalled();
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
        onDispatch: vi.fn(),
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

it("opens an empty conversation with its project, sources, access and starting points", () => {
  const onDraft = vi.fn();
  render(
    view({
      snapshot: snapshot([], [], {
        id: "w",
        name: "Minimum wage",
        root: null,
      }),
      sources: [
        { name: "main.pdf", role: "main" },
        { name: "Codebook", role: "data_dictionary" },
      ],
      accessLabel: "Ask before changes",
      onDraft,
    }),
  );
  expect(screen.getByText("Minimum wage")).toBeVisible();
  expect(
    screen.getByText("Using main.pdf and Codebook · Ask before changes."),
  ).toBeVisible();
  const starters = screen.getByRole("group", { name: "Starting points" });
  fireEvent.click(
    within(starters).getByRole("button", { name: "Summarize the main paper" }),
  );
  expect(onDraft).toHaveBeenCalledWith("Summarize the main paper");
});

it("orders message actions, keeps the latest answer's in view, and edits the last prompt", () => {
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
    name: "Response actions",
  });
  expect(
    within(actions)
      .getAllByRole("button")
      .map((button) => button.getAttribute("aria-label")),
  ).toEqual(["Copy response", "Quote in reply", "More response actions"]);
  fireEvent.click(
    within(actions).getByRole("button", { name: "Quote in reply" }),
  );
  expect(onDraft).toHaveBeenLastCalledWith("> Table 2 changed.\n\n");
  fireEvent.click(
    within(actions).getByRole("button", { name: "More response actions" }),
  );
  expect(
    screen.getAllByRole("menuitem").map((entry) => entry.textContent),
  ).toEqual(["Copy as Markdown", "Copy as plain text"]);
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

it("reads the message queue only once a response runs", () => {
  const options = {
    model: "",
    effort: "",
    onDispatch: vi.fn(),
    onRefresh: vi.fn(),
    onError: vi.fn(),
  };
  const page = render(view({ snapshot: snapshot(), queue: options }));
  expect(queue).not.toHaveBeenCalled();
  page.rerender(
    view({
      snapshot: snapshot(),
      queue: options,
      active: true,
      disabled: true,
    }),
  );
  return waitFor(() =>
    expect(queue).toHaveBeenCalledWith("s", {
      action: "list",
      historyOffset: 0,
    }),
  );
});
