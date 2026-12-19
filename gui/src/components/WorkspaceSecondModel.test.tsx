import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { createRef, type ComponentProps } from "react";
import { beforeAll, beforeEach, expect, it, vi } from "vitest";
import WorkspaceConversationView from "./WorkspaceConversationView";
import { preloadTranscript } from "./transcriptPreload";
import WorkspaceComposerControls from "./WorkspaceComposerControls";
import type { SecondModelView } from "./workspace/SecondModelControls";
import { createStreamStore } from "../hooks/workspace/streamStore";
import type {
  ConversationSnapshot,
  TranscriptItem,
} from "../lib/workbench/sessionTypes";

vi.mock("react-markdown", () => ({
  default: ({ children }: { children: string }) => <div>{children}</div>,
}));
vi.mock("../lib/fileWorkspaceClient", () => ({
  workspaceFileAdapter: () => ({ readInline: vi.fn() }),
}));
vi.mock("../lib/workbench/workspaceClient", () => ({ workspaceClient: {} }));
vi.mock("../lib/workbench/conversationClient", () => ({
  conversationClient: {},
}));
vi.mock("../lib/workbench/harnessClient", () => ({ harnessClient: {} }));
vi.mock("../lib/workbench/researchClient", () => ({ researchClient: {} }));
vi.mock("../lib/workbench/executionClient", () => ({ executionClient: {} }));
vi.mock("../lib/workbench/recipeClient", () => ({ recipeClient: {} }));
vi.mock("../lib/workbench/releaseClient", () => ({ releaseClient: {} }));
vi.mock("../lib/workbench/runtimeClient", () => ({
  runtimeClient: {
    claudeModelCatalog: vi.fn(async () => ({
      models: [
        {
          id: "opus",
          model: "opus",
          displayName: "Opus",
          description: "",
          isDefault: true,
          defaultReasoningEffort: "medium",
          supportedReasoningEfforts: [
            { reasoningEffort: "medium", description: "Medium" },
            { reasoningEffort: "high", description: "High" },
          ],
        },
      ],
    })),
  },
}));

const item = (
  id: string,
  kind: string,
  turnId: string,
  text: string,
  runtime?: string,
): TranscriptItem => ({
  id,
  turnId,
  providerItemId: id,
  itemKind: kind,
  payload: { text, ...(runtime ? { runtime } : {}) },
  isFinal: true,
  createdAt: id,
  updatedAt: id,
});
const question = item("q1", "userMessage", "t1", "Cluster by firm?");
const answer = item("a1", "agentMessage", "t1", "Yes, by firm.");
const later = item("q2", "userMessage", "t2", "And Table 4?");
const latest = item("a2", "agentMessage", "t2", "Two-way there.");
const opinion = item("o1", "agentMessage", "t3", "Holds.", "claude");
const snapshot = (turns: [string, string][]) =>
  ({
    session: { id: "s", workspaceId: null, overrides: {} },
    workspace: null,
    turns: turns.map(([id, clientSubmissionId]) => ({
      id,
      clientSubmissionId,
      terminalAt: "done",
      state: "completed",
      error: null,
    })),
    items: [],
  }) as unknown as ConversationSnapshot;

const second = (overrides: Partial<SecondModelView> = {}): SecondModelView => ({
  name: "Claude",
  first: "ChatGPT",
  choices: [
    { value: "claude", label: "Claude" },
    { value: "anthropic-api", label: "Anthropic API" },
  ],
  choose: vi.fn(),
  recipient: null,
  setRecipient: vi.fn(),
  askOpinion: vi.fn(),
  respond: vi.fn(),
  live: null,
  ...overrides,
});
const onDraft = vi.fn();
const onSend = vi.fn();
const view = (
  props: Partial<ComponentProps<typeof WorkspaceConversationView>> = {},
) => {
  const items = props.renderedItems ?? [];
  return (
    <WorkspaceConversationView
      header={null}
      requests={null}
      composerMenu={null}
      contextTray={null}
      snapshot={snapshot([["t1", "submission-1"]])}
      totalItems={items.length}
      pendingUser={null}
      streamStore={createStreamStore()}
      selectedMessage={null}
      transcriptStart={0}
      transcriptEnd={items.length}
      transcriptRef={createRef()}
      messageRef={createRef()}
      error={null}
      draft=""
      disabled={false}
      active={false}
      submitting={false}
      contextBusy={false}
      onDraft={onDraft}
      onSend={onSend}
      onStop={vi.fn()}
      onLatest={vi.fn()}
      onEarlier={vi.fn()}
      onNewer={vi.fn()}
      followLatestRef={{ current: true }}
      {...props}
      renderedItems={items}
    />
  );
};
beforeEach(() => vi.clearAllMocks());

it("offers a second opinion on the latest answer only, named for no provider", async () => {
  const model = second();
  render(
    view({
      second: model,
      renderedItems: [question, answer, later, latest],
      snapshot: snapshot([
        ["t1", "submission-1"],
        ["t2", "submission-2"],
      ]),
    }),
  );
  const buttons = screen.getAllByRole("button", { name: "Second opinion" });
  expect(buttons).toHaveLength(1);
  const newest = screen.getByText("Two-way there.").closest("article")!;
  expect(newest).toContainElement(buttons[0]);
  fireEvent.mouseEnter(buttons[0]);
  expect(await screen.findByRole("tooltip")).toHaveTextContent(
    "Ask Claude to check this answer",
  );
  fireEvent.click(buttons[0]);
  expect(model.askOpinion).toHaveBeenCalledExactlyOnceWith();
  // An earlier answer is asked about from its menu.
  fireEvent.contextMenu(screen.getByText("Yes, by firm.").closest("article")!);
  fireEvent.click(
    screen.getByRole("menuitem", { name: "Second opinion on this answer" }),
  );
  expect(model.askOpinion).toHaveBeenLastCalledWith("a1");
});

it("does not offer a second opinion while a response is running", () => {
  render(
    view({
      second: second(),
      renderedItems: [question, answer],
      active: true,
      disabled: true,
    }),
  );
  expect(screen.getByRole("button", { name: "Second opinion" })).toBeDisabled();
  fireEvent.contextMenu(screen.getByText("Yes, by firm.").closest("article")!);
  expect(
    screen.queryByRole("menuitem", { name: "Second opinion on this answer" }),
  ).toBeNull();
});

it("chooses the second model from the same button before one is set", () => {
  const model = second({ name: null });
  render(view({ second: model, renderedItems: [question, answer] }));
  fireEvent.click(screen.getByRole("button", { name: "Second opinion" }));
  expect(model.askOpinion).not.toHaveBeenCalled();
  const menu = screen.getByRole("menu", { name: "Second opinion from" });
  expect(menu).toHaveTextContent("It cannot change them.");
  fireEvent.click(within(menu).getByRole("menuitem", { name: "Claude" }));
  expect(model.choose).toHaveBeenCalledExactlyOnceWith("claude");
  expect(model.askOpinion).toHaveBeenCalledOnce();
});

it("shows a second opinion as a message with its own author line and next steps", () => {
  const model = second();
  const messageRef = createRef<HTMLTextAreaElement>();
  render(
    view({
      second: model,
      messageRef,
      renderedItems: [question, answer, opinion],
      snapshot: snapshot([
        ["t1", "submission-1"],
        ["t3", "second-opinion-1"],
      ]),
    }),
  );
  const message = screen.getByRole("article", {
    name: "Claude message, second opinion",
  });
  expect(message).toHaveAttribute("data-second", "true");
  expect(message).toHaveTextContent("Claude· second opinion");
  // The answer it is about no longer offers another opinion.
  expect(screen.queryByRole("button", { name: "Second opinion" })).toBeNull();
  fireEvent.click(
    within(message).getByRole("button", { name: "Have ChatGPT respond" }),
  );
  expect(model.respond).toHaveBeenCalledOnce();
  fireEvent.click(
    within(message).getByRole("button", { name: "Reply to Claude" }),
  );
  expect(model.setRecipient).toHaveBeenCalledExactlyOnceWith("second");
  expect(messageRef.current).toHaveFocus();
});

it("names the second model above its answer as it arrives", () => {
  const stream = createStreamStore();
  stream.set("Checking Table 3");
  render(
    view({
      second: second({ live: "opinion" }),
      streamStore: stream,
      active: true,
      disabled: true,
      renderedItems: [question, answer],
    }),
  );
  const live = screen.getByText("Checking Table 3").closest("article")!;
  expect(live).toHaveTextContent("Claude· second opinion");
  expect(live).toHaveAttribute("data-second", "true");
});

it("addresses a message by typing @ and choosing from the list", () => {
  const model = second();
  const page = render(view({ second: model, draft: "" }));
  const field = screen.getByRole("textbox", { name: "Message" });
  expect(field).toHaveAttribute("placeholder", "Ask ChatGPT… @ for Claude");
  expect(screen.queryByRole("listbox")).toBeNull();
  // A saved draft that starts with @ does not open the list on its own.
  page.rerender(view({ second: model, draft: "@" }));
  expect(screen.queryByRole("listbox")).toBeNull();
  fireEvent.focus(field);
  const options = within(
    screen.getByRole("listbox", { name: "Address this message to" }),
  ).getAllByRole("option");
  expect(options.map((option) => option.textContent)).toEqual([
    "Claude",
    "BothEach answers without seeing the other",
  ]);
  expect(options[0]).toHaveAttribute("aria-selected", "true");
  // Enter chooses; it does not send "@".
  fireEvent.keyDown(field, { key: "ArrowDown" });
  fireEvent.keyDown(field, { key: "Enter" });
  expect(onSend).not.toHaveBeenCalled();
  expect(model.setRecipient).toHaveBeenCalledExactlyOnceWith("both");
  expect(onDraft).toHaveBeenLastCalledWith("");
  // The typed name narrows the list.
  page.rerender(view({ second: model, draft: "@cl" }));
  expect(screen.getAllByRole("option")).toHaveLength(1);
  // Escape leaves the text as typed.
  fireEvent.keyDown(field, { key: "Escape" });
  expect(screen.queryByRole("listbox")).toBeNull();
});

it("takes a typed name followed by the message without the list", () => {
  const model = second();
  render(view({ second: model, draft: "" }));
  fireEvent.change(screen.getByRole("textbox", { name: "Message" }), {
    target: { value: "@claude is this right?" },
  });
  expect(model.setRecipient).toHaveBeenCalledExactlyOnceWith("second");
  expect(onDraft).toHaveBeenLastCalledWith("is this right?");
});

it("never chooses a second model from typed text alone", () => {
  const model = second({ name: null });
  render(view({ second: model, draft: "" }));
  fireEvent.change(screen.getByRole("textbox", { name: "Message" }), {
    target: { value: "@claude is this right?" },
  });
  expect(model.choose).not.toHaveBeenCalled();
  expect(onDraft).toHaveBeenLastCalledWith("@claude is this right?");
});

it("shows who the message is for and returns to the first model on request", () => {
  const model = second({ recipient: "second" });
  const page = render(view({ second: model, draft: "Do you agree?" }));
  const field = screen.getByRole("textbox", {
    name: "Message",
  }) as HTMLTextAreaElement;
  expect(screen.getByText("To Claude")).toBeVisible();
  expect(field.placeholder).toBe("Ask Claude…");
  fireEvent.click(screen.getByRole("button", { name: "Send to ChatGPT only" }));
  expect(model.setRecipient).toHaveBeenLastCalledWith(null);
  // Backspace at the very start removes it too, like a token.
  field.setSelectionRange(0, 0);
  fireEvent.keyDown(field, { key: "Backspace" });
  expect(model.setRecipient).toHaveBeenCalledTimes(2);
  // An @ typed once the message is addressed is ordinary text.
  page.rerender(view({ second: model, draft: "@" }));
  expect(screen.queryByRole("listbox")).toBeNull();
  page.rerender(view({ second: second({ recipient: "both" }), draft: "" }));
  expect(screen.getByText("To ChatGPT and Claude")).toBeVisible();
});

it("offers the same choice from a button for the pointer", () => {
  const model = second();
  render(view({ second: model }));
  fireEvent.click(screen.getByRole("button", { name: "Address this message" }));
  const menu = screen.getByRole("menu", { name: "Address this message" });
  expect(
    within(menu).getByRole("menuitemradio", { name: "ChatGPT" }),
  ).toHaveAttribute("aria-checked", "true");
  fireEvent.click(within(menu).getByRole("menuitemradio", { name: /^Both/ }));
  expect(model.setRecipient).toHaveBeenCalledExactlyOnceWith("both");
});

it("has no second-model controls where the conversation cannot use one", () => {
  render(view({ renderedItems: [question, answer], draft: "@" }));
  expect(screen.queryByRole("button", { name: "Second opinion" })).toBeNull();
  expect(
    screen.queryByRole("button", { name: "Address this message" }),
  ).toBeNull();
  expect(screen.queryByRole("listbox")).toBeNull();
});

it("chooses the second model in the model picker, never the conversation's own", () => {
  const change = vi.fn();
  render(
    <WorkspaceComposerControls
      models={[]}
      model=""
      effort=""
      disabled={false}
      onChange={vi.fn()}
      runtime="codex"
      second={null}
      onSecondChange={change}
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: /^Model:/ }));
  fireEvent.click(screen.getByRole("combobox", { name: "Second model" }));
  const names = screen
    .getAllByRole("option")
    .map((option) => option.textContent);
  expect(names).toContain("None");
  expect(names).toContain("Claude");
  expect(names).not.toContain("ChatGPT");
  fireEvent.click(screen.getByRole("option", { name: "Claude" }));
  // A new second model starts on its automatic model and default thinking.
  expect(change).toHaveBeenCalledExactlyOnceWith({
    runtime: "claude",
    model: "",
    effort: "",
  });
});

it("chooses the second model's own model and thinking level", async () => {
  const change = vi.fn();
  const controls = (model: string, effort = "") => (
    <WorkspaceComposerControls
      models={[]}
      model=""
      effort=""
      disabled={false}
      onChange={vi.fn()}
      runtime="codex"
      second={{ runtime: "claude", model, effort }}
      onSecondChange={change}
    />
  );
  const { rerender } = render(controls(""));
  fireEvent.click(screen.getByRole("button", { name: /^Model:/ }));
  // Thinking is a level of a chosen model.
  expect(
    screen.getByRole("combobox", { name: "Second model's thinking" }),
  ).toBeDisabled();
  fireEvent.click(
    await screen.findByRole("combobox", { name: "Second model's model" }),
  );
  fireEvent.click(await screen.findByRole("option", { name: "Opus" }));
  expect(change).toHaveBeenLastCalledWith({
    runtime: "claude",
    model: "opus",
    effort: "",
  });
  rerender(controls("opus"));
  const thinking = screen.getByRole("combobox", {
    name: "Second model's thinking",
  });
  expect(thinking).toBeEnabled();
  fireEvent.click(thinking);
  fireEvent.click(screen.getByRole("option", { name: "High" }));
  expect(change).toHaveBeenLastCalledWith({
    runtime: "claude",
    model: "opus",
    effort: "high",
  });
});

it("asks for a second opinion on a passage selected in an answer", async () => {
  const model = second();
  const transcriptRef = createRef<HTMLDivElement>();
  render(
    view({
      second: model,
      transcriptRef,
      renderedItems: [question, answer, later, latest],
      snapshot: snapshot([
        ["t1", "submission-1"],
        ["t2", "submission-2"],
      ]),
    }),
  );
  const rect = { top: 200, bottom: 216, left: 40, right: 180 } as DOMRect;
  Range.prototype.getClientRects = () => [rect] as unknown as DOMRectList;
  Range.prototype.getBoundingClientRect = () => rect;
  const select = (node: Node) => {
    const range = document.createRange();
    range.selectNodeContents(node);
    const selection = document.getSelection()!;
    selection.removeAllRanges();
    selection.addRange(range);
    fireEvent.pointerUp(transcriptRef.current!);
  };
  // The question is the researcher's own words: nothing to check.
  select(screen.getByText("Cluster by firm?"));
  await new Promise((resolve) => requestAnimationFrame(resolve));
  expect(
    screen.getAllByRole("button", { name: "Second opinion" }),
  ).toHaveLength(1);
  select(screen.getByText("Yes, by firm."));
  await waitFor(() =>
    expect(
      screen.getAllByRole("button", { name: "Second opinion" }),
    ).toHaveLength(2),
  );
  const floating = document.querySelector<HTMLElement>(
    ".workspace-passage-opinion button",
  )!;
  fireEvent.mouseEnter(floating);
  expect(await screen.findByRole("tooltip")).toHaveTextContent(
    "Ask Claude to check the selected passage",
  );
  fireEvent.click(floating);
  expect(model.askOpinion).toHaveBeenCalledExactlyOnceWith(
    "a1",
    "Yes, by firm.",
  );
  // Asking ends the selection and the button with it.
  expect(document.getSelection()!.isCollapsed).toBe(true);
  expect(document.querySelector(".workspace-passage-opinion")).toBeNull();
});

beforeAll(preloadTranscript);
