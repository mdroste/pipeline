import { act, fireEvent, render, screen } from "@testing-library/react";
import { FileNavigationContext } from "./file-workspace/FileNavigation";
import { useContext, createRef } from "react";
import { preloadTranscript } from "./transcriptPreload";
import { beforeAll, afterEach, expect, it, vi } from "vitest";
import {
  conversationView,
  type ConversationViewOptions,
} from "../test/conversationView";
import { createStreamStore } from "../hooks/workspace/streamStore";
import type { TranscriptItem } from "../lib/workbench/sessionTypes";
import { appEvents } from "../lib/appEvents";

beforeAll(preloadTranscript);

const readers = vi.hoisted(() => ({ chat: vi.fn(), inline: vi.fn() }));
vi.mock("../lib/fileWorkspaceClient", () => ({
  workspaceFileAdapter: () => ({ readInline: readers.inline }),
}));
const markdown = vi.hoisted(() => ({ rendered: [] as string[] }));
// Called once per message each time the conversation renders.
const conversationRenders = vi.hoisted(() => ({ count: 0 }));
vi.mock("../lib/workspaceTranscript", async (importOriginal) => {
  const actual =
    await importOriginal<typeof import("../lib/workspaceTranscript")>();
  return {
    ...actual,
    payloadText: (...args: Parameters<typeof actual.payloadText>) => {
      conversationRenders.count += 1;
      return actual.payloadText(...args);
    },
  };
});
vi.mock("react-markdown", () => ({
  default: function Markdown({ children }: { children: string }) {
    const files = useContext(FileNavigationContext);
    if (children === "![Chart](chart.png)")
      return (
        <button onClick={() => void files!.image("chart.png")}>
          Load chat image
        </button>
      );
    markdown.rendered.push(children);
    return <div>{children}</div>;
  },
}));

vi.mock("../lib/workbench/workspaceClient", () => ({ workspaceClient: {} }));
vi.mock("../lib/workbench/conversationClient", () => ({
  conversationClient: { readConversationFile: readers.chat },
}));
vi.mock("../lib/workbench/harnessClient", () => ({ harnessClient: {} }));
vi.mock("../lib/workbench/researchClient", () => ({ researchClient: {} }));
vi.mock("../lib/workbench/executionClient", () => ({ executionClient: {} }));
vi.mock("../lib/workbench/recipeClient", () => ({ recipeClient: {} }));
vi.mock("../lib/workbench/releaseClient", () => ({ releaseClient: {} }));
vi.mock("../lib/workbench/runtimeClient", () => ({ runtimeClient: {} }));

const onSend = vi.fn();
const onStop = vi.fn();
const view = (options: ConversationViewOptions = {}) =>
  conversationView({
    composerMenu: <button>Attach</button>,
    onSend,
    onStop,
    totalItems: 0,
    transcriptEnd: 0,
    ...options,
  });

it("uses one control for Send and Stop so the composer row never shifts", () => {
  const page = render(view());
  const control = screen.getByRole("button", { name: "Send" });
  expect(control).toBeDisabled();
  page.rerender(view({ draft: "A question" }));
  expect(control).toBeEnabled();
  fireEvent.click(control);
  expect(onSend).toHaveBeenCalledOnce();
  // While a response runs the same element stops it, even with an empty draft.
  page.rerender(view({ active: true, disabled: true }));
  expect(control).toHaveAccessibleName("Stop response");
  expect(control).toBeEnabled();
  fireEvent.click(control);
  expect(onStop).toHaveBeenCalledOnce();
  expect(onSend).toHaveBeenCalledOnce();
  page.rerender(view({ submitting: true, disabled: true, draft: "Sent" }));
  expect(control).toHaveAccessibleName("Sending…");
  expect(control).toBeDisabled();
});

it("keeps key hints out of the placeholder and shows the line key while typing", () => {
  const page = render(view());
  const field = screen.getByRole("textbox", { name: "Message" });
  expect(field).toHaveAttribute("placeholder", "Ask ChatGPT…");
  expect(field).toHaveAttribute("rows", "1");
  expect(field).toHaveClass("workspace-composer-input");
  const hint = () => document.querySelector(".workspace-composer-hint");
  expect(hint()).toBeNull();
  page.rerender(view({ draft: "A question" }));
  expect(hint()).toHaveTextContent(/new line$/);
  page.rerender(
    view({
      snapshot: {
        workspace: { id: "project", name: "Project" },
        session: { id: "s", workspaceId: "project" },
        sequence: 1,
        activeBinding: null,
        turns: [],
        items: [],
      } as never,
    }),
  );
  expect(field).toHaveAttribute(
    "placeholder",
    "Ask ChatGPT about this project…",
  );
});

it("offers to start a conversation only while none is selected", () => {
  const onNewConversation = vi.fn();
  const page = render(view({ disabled: true, onNewConversation }));
  fireEvent.click(screen.getByRole("button", { name: "New conversation" }));
  expect(onNewConversation).toHaveBeenCalledOnce();
  page.rerender(view({ disabled: true }));
  expect(
    screen.queryByRole("button", { name: "New conversation" }),
  ).not.toBeInTheDocument();
});

it("shows where dropped files will go and when they are being added", () => {
  const page = render(view({ dropState: "over" }));
  const drop = () => document.querySelector(".workspace-composer-drop");
  expect(drop()).toHaveAttribute("role", "status");
  expect(drop()).toHaveTextContent(
    "Drop to add these files to the conversation",
  );
  page.rerender(view({ dropState: "importing" }));
  expect(drop()).toHaveTextContent("Adding files…");
  page.rerender(view());
  expect(drop()).toBeNull();
});

const message = (index: number): TranscriptItem => ({
  id: `m${index}`,
  turnId: null,
  providerItemId: `p${index}`,
  itemKind: index % 2 ? "agentMessage" : "userMessage",
  payload: { text: `Message ${index}` },
  isFinal: true,
  createdAt: "now",
  updatedAt: "now",
});
const snapshot = {
  workspace: null,
  session: { id: "s" },
  sequence: 1,
  activeBinding: null,
  turns: [],
  items: [],
} as never;

it("opens Assistant edits for an automatically prepared copy", () => {
  const destination = vi.fn();
  const off = appEvents.on("workspace-destination", destination);
  render(
    view({
      snapshot: {
        workspace: { id: "project", root: "/research" },
        session: {
          id: "chat",
          overrides: {
            automaticWorkingCopy: true,
            projectCheckpointId: "copy",
          },
        },
        sequence: 1,
        activeBinding: null,
        turns: [],
        items: [],
      } as never,
    }),
  );
  fireEvent.click(screen.getByRole("button", { name: "Assistant edits" }));
  expect(destination).toHaveBeenCalledWith({
    workspaceId: "project",
    tab: "edits",
  });
  off();
});
/** jsdom has no layout: give the transcript fixed scroll metrics. */
function metrics(node: HTMLElement, size: { height: number; client: number }) {
  Object.defineProperty(node, "scrollHeight", {
    configurable: true,
    get: () => size.height,
  });
  Object.defineProperty(node, "clientHeight", {
    configurable: true,
    get: () => size.client,
  });
  let top = 0;
  Object.defineProperty(node, "scrollTop", {
    configurable: true,
    get: () => top,
    set: (value: number) => {
      top = Math.max(0, Math.min(value, size.height - size.client));
    },
  });
}
let observers: Array<() => void> = [];
afterEach(() => {
  observers = [];
  vi.unstubAllGlobals();
});
function stubResizeObserver() {
  vi.stubGlobal(
    "ResizeObserver",
    class {
      callback: (entries: ResizeObserverEntry[]) => void;
      constructor(callback: (entries: ResizeObserverEntry[]) => void) {
        this.callback = callback;
        observers.push(() => callback([]));
      }
      observe() {}
      disconnect() {}
    },
  );
}

it("stops following on a small upward scroll and resumes only at the end", () => {
  const transcriptRef = createRef<HTMLDivElement>();
  const followLatestRef = { current: true };
  const items = [message(0), message(1)];
  const streamStore = createStreamStore();
  const props = {
    snapshot,
    transcriptRef,
    followLatestRef,
    streamStore,
    renderedItems: items,
    totalItems: 2,
    transcriptEnd: 2,
  };
  stubResizeObserver();
  streamStore.set("a");
  render(view(props));
  const node = transcriptRef.current!;
  const size = { height: 1000, client: 400 };
  metrics(node, size);
  // Streamed text grows the content, which the transcript's observer sees.
  const stream = (text: string) =>
    act(() => {
      streamStore.set(text);
      observers.forEach((notify) => notify());
    });
  stream("ab");
  expect(node.scrollTop).toBe(600);
  fireEvent.scroll(node);
  // A slow trackpad gesture: two pixels up, then more text streams in.
  node.scrollTop = 598;
  fireEvent.scroll(node);
  expect(followLatestRef.current).toBe(false);
  size.height = 1100;
  stream("abc");
  expect(node.scrollTop).toBe(598);
  // Jump to latest floats outside the scrollable, selectable messages, and
  // says that new text arrived while the researcher was scrolled up.
  const latest = screen.getByRole("button", {
    name: "Jump to latest (new text)",
  });
  expect(node.firstElementChild).toHaveClass("workspace-transcript-content");
  expect(node).not.toContainElement(latest);
  expect(node.scrollTop).toBe(598);
  expect(latest.parentElement).toHaveClass("workspace-latest-control");
  // A wheel turn upward stops following before any scroll event arrives.
  node.scrollTop = 700;
  fireEvent.scroll(node);
  node.scrollTop = 1100;
  fireEvent.scroll(node);
  expect(followLatestRef.current).toBe(true);
  fireEvent.wheel(node, { deltaY: -4 });
  expect(followLatestRef.current).toBe(false);
  node.scrollTop = 700;
  fireEvent.scroll(node);
  fireEvent.keyDown(node, { key: "End" });
  node.scrollTop = 1100;
  fireEvent.scroll(node);
  expect(followLatestRef.current).toBe(true);
  fireEvent.keyDown(node, { key: "PageUp" });
  expect(followLatestRef.current).toBe(false);
});

it("re-pins after the transcript resizes while following, including after it was hidden", () => {
  stubResizeObserver();
  const transcriptRef = createRef<HTMLDivElement>();
  const followLatestRef = { current: true };
  render(
    view({
      snapshot,
      transcriptRef,
      followLatestRef,
      renderedItems: [message(0)],
      totalItems: 1,
      transcriptEnd: 1,
    }),
  );
  const node = transcriptRef.current!;
  const size = { height: 1000, client: 400 };
  metrics(node, size);
  // The composer grew: the transcript shrank without any scroll event.
  size.client = 300;
  act(() => observers.forEach((notify) => notify()));
  expect(node.scrollTop).toBe(700);
  // Content finished loading while an inspector hid the transcript.
  size.client = 0;
  act(() => observers.forEach((notify) => notify()));
  size.height = 1500;
  size.client = 300;
  act(() => observers.forEach((notify) => notify()));
  expect(node.scrollTop).toBe(1200);
  expect(followLatestRef.current).toBe(true);
});

it("keeps following while the composer measures its height on each keystroke", () => {
  const transcriptRef = createRef<HTMLDivElement>();
  const followLatestRef = { current: true };
  const props = {
    snapshot,
    transcriptRef,
    followLatestRef,
    renderedItems: [message(0)],
    totalItems: 1,
    transcriptEnd: 1,
  };
  stubResizeObserver();
  const streamStore = createStreamStore();
  streamStore.set("a");
  const page = render(view({ ...props, streamStore }));
  const node = transcriptRef.current!;
  const field = screen.getByRole("textbox", { name: "Message" });
  // While the field is collapsed to "auto" the transcript is taller.
  const size = {
    height: 1000,
    get client() {
      return field.style.height === "auto" ? 440 : 400;
    },
  };
  metrics(node, size);
  act(() => {
    streamStore.set("ab");
    observers.forEach((notify) => notify());
  });
  expect(node.scrollTop).toBe(600);
  // Measuring the field lays the page out, which clamps the transcript.
  Object.defineProperty(field, "scrollHeight", {
    configurable: true,
    get: () => {
      node.scrollTop = node.scrollTop;
      return 40;
    },
  });
  page.rerender(view({ ...props, streamStore, draft: "A longer question" }));
  expect(field.style.height).toBe("40px");
  expect(node.scrollTop).toBe(600);
  fireEvent.scroll(node);
  expect(followLatestRef.current).toBe(true);
  expect(screen.queryByRole("button", { name: /Jump to latest/ })).toBeNull();
});

it("keeps the message in view in place as the window grows at either end", () => {
  const transcriptRef = createRef<HTMLDivElement>();
  const followLatestRef = { current: false };
  const onNewer = vi.fn();
  const onEarlier = vi.fn();
  const props = {
    snapshot,
    transcriptRef,
    followLatestRef,
    onNewer,
    onEarlier,
  };
  // Each message is 100px tall, stacked from the top of the content.
  const box = vi
    .spyOn(HTMLElement.prototype, "getBoundingClientRect")
    .mockImplementation(function (this: HTMLElement) {
      const node = transcriptRef.current!;
      if (this === node) return { top: 0, bottom: 400 } as DOMRect;
      const messages = [
        ...node.querySelectorAll<HTMLElement>('[id^="workspace-message-"]'),
      ];
      const index = messages.indexOf(this);
      return {
        top: index * 100 - node.scrollTop,
        bottom: (index + 1) * 100 - node.scrollTop,
      } as DOMRect;
    });
  const page = render(
    view({
      ...props,
      renderedItems: [message(2), message(3)],
      transcriptStart: 2,
      transcriptEnd: 4,
      totalItems: 6,
    }),
  );
  const node = transcriptRef.current!;
  const size = { height: 1000, client: 400 };
  metrics(node, size);
  node.scrollTop = 0;
  fireEvent.click(
    screen.getByRole("button", { name: "Show earlier messages" }),
  );
  expect(onEarlier).toHaveBeenCalledOnce();
  page.rerender(
    view({
      ...props,
      renderedItems: [message(0), message(1), message(2), message(3)],
      transcriptStart: 0,
      transcriptEnd: 4,
      totalItems: 6,
    }),
  );
  // Message 2 was at the top; two earlier messages now sit above it.
  expect(node.scrollTop).toBe(200);
  fireEvent.click(screen.getByRole("button", { name: "Show newer messages" }));
  expect(onNewer).toHaveBeenCalledOnce();
  page.rerender(
    view({
      ...props,
      renderedItems: [
        message(1),
        message(2),
        message(3),
        message(4),
        message(5),
      ],
      transcriptStart: 1,
      transcriptEnd: 6,
      totalItems: 6,
    }),
  );
  // Message 0 was trimmed above; message 2 stays where the reader left it.
  expect(node.scrollTop).toBe(100);
  expect(followLatestRef.current).toBe(false);
  box.mockRestore();
});

it("does not send the Enter that confirms an input-method candidate", () => {
  onSend.mockClear();
  render(view({ draft: "研究" }));
  const field = screen.getByRole("textbox", { name: "Message" });
  // WebKit: compositionend first, then Enter with keyCode 229.
  fireEvent.keyDown(field, { key: "Enter", keyCode: 229 });
  fireEvent.compositionStart(field);
  fireEvent.compositionEnd(field);
  fireEvent.keyDown(field, { key: "Enter" });
  expect(onSend).not.toHaveBeenCalled();
});

it("does not parse saved messages again while the researcher types or a response streams", () => {
  const items = Array.from({ length: 20 }, (_, index) => ({
    ...message(index),
    payload: { text: `Message **${index}**` },
  }));
  const streamStore = createStreamStore();
  const props = {
    snapshot,
    streamStore,
    renderedItems: items,
    totalItems: 20,
    transcriptEnd: 20,
  };
  markdown.rendered = [];
  const page = render(view(props));
  expect(markdown.rendered).toHaveLength(20);
  markdown.rendered = [];
  page.rerender(view({ ...props, draft: "a" }));
  act(() => streamStore.set("Partial"));
  expect(screen.getByText("Partial")).toBeVisible();
  expect(markdown.rendered).toEqual([]);
  act(() => streamStore.set("Partial *answer*"));
  page.rerender(view({ ...props, draft: "ab" }));
  // Only the streaming bubble renders Markdown again.
  expect(
    markdown.rendered.filter((text) => text.startsWith("Message")),
  ).toEqual([]);
  expect(markdown.rendered).toContain("Partial *answer*");
  expect(screen.getAllByRole("article")).toHaveLength(21);
});

it("shows a neutral notice apart from errors", () => {
  render(view({ notice: "Response stopped." }));
  expect(
    screen.getByText("Response stopped.").closest('[role="status"]'),
  ).toHaveClass("ui-notice--info");
  expect(screen.queryByRole("alert")).toBeNull();
});

it("shows every notice on the shared notice style and lets the error be dismissed", () => {
  const onDismissError = vi.fn();
  render(
    view({
      notice: "Response stopped.",
      warnings: ["Check the copy."],
      error: "Couldn't save the draft.",
      onDismissError,
    }),
  );
  const strip = document.querySelector(".workspace-conversation-notices")!;
  expect(strip.querySelectorAll(".ui-notice")).toHaveLength(3);
  expect(screen.getByRole("alert")).toHaveClass("ui-notice--error");
  fireEvent.click(screen.getByRole("button", { name: "Dismiss error" }));
  expect(onDismissError).toHaveBeenCalledOnce();
});

it("streams into its own message without re-rendering the conversation", () => {
  const streamStore = createStreamStore();
  render(
    view({
      snapshot,
      streamStore,
      renderedItems: [message(0)],
      totalItems: 1,
      transcriptEnd: 1,
    }),
  );
  act(() => streamStore.set("First"));
  conversationRenders.count = 0;
  act(() => streamStore.set("First words"));
  expect(screen.getByText("First words")).toBeInTheDocument();
  expect(conversationRenders.count).toBe(0);
});

it("times each render of new streamed text so slow answers flush less often", () => {
  const streamStore = createStreamStore();
  render(
    view({
      snapshot,
      streamStore,
      renderedItems: [message(0)],
      totalItems: 1,
      transcriptEnd: 1,
    }),
  );
  act(() => streamStore.set("First"));
  let clock = 0;
  const now = vi.spyOn(performance, "now").mockImplementation(() => {
    clock += 200;
    return clock;
  });
  try {
    act(() => streamStore.set("First words"));
  } finally {
    now.mockRestore();
  }
  expect(streamStore.renderMs()).toBeGreaterThanOrEqual(200);
  act(() => streamStore.set(""));
  expect(streamStore.renderMs()).toBe(0);
});

it("falls back to shared small buttons where the ends cannot be watched", () => {
  render(view({ transcriptStart: 5, transcriptEnd: 10, totalItems: 20 }));
  for (const name of ["Show earlier messages", "Show newer messages"])
    expect(screen.getByRole("button", { name })).toHaveClass("ui-button--sm");
});

it("loads earlier messages as the top of the window scrolls into view", () => {
  const watched: Array<(entries: { isIntersecting: boolean }[]) => void> = [];
  vi.stubGlobal(
    "IntersectionObserver",
    class {
      constructor(callback: (entries: { isIntersecting: boolean }[]) => void) {
        watched.push(callback);
      }
      observe() {}
      disconnect() {}
    },
  );
  const onEarlier = vi.fn();
  const page = render(
    view({
      snapshot,
      renderedItems: [message(5)],
      transcriptStart: 5,
      transcriptEnd: 6,
      totalItems: 6,
      onEarlier,
    }),
  );
  expect(
    screen.queryByRole("button", { name: "Show earlier messages" }),
  ).toBeNull();
  act(() => watched.at(-1)!([{ isIntersecting: true }]));
  expect(onEarlier).toHaveBeenCalledOnce();
  page.rerender(
    view({
      snapshot,
      renderedItems: [message(5)],
      transcriptStart: 0,
      transcriptEnd: 6,
      totalItems: 6,
      hasEarlier: true,
      loadingEarlier: true,
      onEarlier,
    }),
  );
  expect(
    screen.getByRole("status", { name: "Loading earlier messages" }),
  ).toBeInTheDocument();
});

it("goes on following the latest message while short ones leave room for earlier ones", () => {
  const watched: Array<(entries: { isIntersecting: boolean }[]) => void> = [];
  vi.stubGlobal(
    "IntersectionObserver",
    class {
      constructor(callback: (entries: { isIntersecting: boolean }[]) => void) {
        watched.push(callback);
      }
      observe() {}
      disconnect() {}
    },
  );
  const transcriptRef = createRef<HTMLDivElement>();
  const followLatestRef = { current: true };
  const onEarlier = vi.fn();
  const props = { snapshot, transcriptRef, followLatestRef, onEarlier };
  const size = { height: 300, client: 600 };
  const page = render(
    view({
      ...props,
      renderedItems: [message(5)],
      transcriptStart: 5,
      transcriptEnd: 6,
      totalItems: 6,
    }),
  );
  const node = transcriptRef.current!;
  metrics(node, size);
  act(() => watched.at(-1)!([{ isIntersecting: true }]));
  expect(onEarlier).toHaveBeenCalledOnce();
  size.height = 900;
  page.rerender(
    view({ ...props, renderedItems: [0, 1, 2, 3, 4, 5].map(message) }),
  );
  expect(followLatestRef.current).toBe(true);
  expect(node.scrollTop).toBe(300);
  expect(screen.queryByRole("button", { name: /Jump to latest/ })).toBeNull();
});

it("retries and recalls a prompt that a long answer pushed off the screen", () => {
  const onRetry = vi.fn();
  const onDraft = vi.fn();
  const prompt = {
    ...message(0),
    turnId: "long",
    itemKind: "userMessage",
    payload: { text: "Check every table" },
  };
  const answers = Array.from({ length: 14 }, (_, index) => ({
    ...message(index + 1),
    turnId: "long",
    itemKind: "agentMessage",
  }));
  render(
    view({
      snapshot: {
        ...(snapshot as object),
        turns: [
          {
            id: "long",
            state: "failed",
            error: "The connection closed",
            createdAt: "2026-01-01T00:00:00Z",
            terminalAt: "2026-01-01T00:01:00Z",
          },
        ],
      } as never,
      loadedItems: [prompt, ...answers],
      renderedItems: answers.slice(2),
      transcriptStart: 3,
      transcriptEnd: 15,
      totalItems: 15,
      canEditDraft: true,
      onRetry,
      onDraft,
    }),
  );
  fireEvent.click(screen.getByRole("button", { name: "Retry" }));
  expect(onRetry).toHaveBeenCalledWith("Check every table");
  fireEvent.keyDown(screen.getByRole("textbox", { name: "Message" }), {
    key: "ArrowUp",
  });
  expect(onDraft).toHaveBeenCalledWith("Check every table");
});

it("keeps keyboard focus in the composer through a response", () => {
  const page = render(view({ draft: "Sent" }));
  const field = screen.getByRole("textbox", { name: "Message" });
  field.focus();
  page.rerender(view({ active: true, disabled: true }));
  // A disabled field would lose focus to the page.
  expect(field).toBeEnabled();
  expect(field).toHaveAttribute("readonly");
  expect(field).toHaveFocus();
  page.rerender(view());
  expect(field).not.toHaveAttribute("readonly");
  expect(field).toHaveFocus();
});

it("does not call a conversation empty while older pages are still unread", () => {
  const empty = { session: { id: "s", overrides: {} } } as any;
  const page = render(
    view({ snapshot: empty, totalItems: 0, hasEarlier: true }),
  );
  expect(screen.queryByText("What are you working on?")).toBeNull();
  expect(
    screen.getByRole("button", { name: "Show earlier messages" }),
  ).toBeInTheDocument();
  page.rerender(view({ snapshot: empty, totalItems: 0, hasEarlier: false }));
  expect(screen.getByText("What are you working on?")).toBeInTheDocument();
});

it("keeps a failed turn's reason in the transcript, after that turn", () => {
  const item = (id: string, text: string): TranscriptItem => ({
    id,
    turnId: "turn",
    providerItemId: id,
    itemKind: id === "question" ? "userMessage" : "agentMessage",
    payload: { text },
    isFinal: true,
    createdAt: "2026-11-01T10:00:00Z",
    updatedAt: "2026-11-01T10:00:00Z",
  });
  const renderedItems = [item("question", "Question"), item("part", "Part")];
  render(
    view({
      renderedItems,
      totalItems: 2,
      transcriptEnd: 2,
      snapshot: {
        session: { id: "A", overrides: {} },
        items: renderedItems,
        turns: [
          {
            id: "turn",
            bindingId: "binding",
            clientSubmissionId: "submission",
            providerTurnId: "provider-turn",
            state: "failed",
            error: { message: "You have reached your usage limit." },
            createdAt: "2026-11-01T10:00:00Z",
            updatedAt: "2026-11-01T10:00:00Z",
            terminalAt: "2026-11-01T10:00:01Z",
          },
        ],
      } as unknown as ConversationViewOptions["snapshot"],
    }),
  );
  const failure = screen.getByText(
    "The response failed: You have reached your usage limit.",
  );
  expect(
    screen.getByText("Part").compareDocumentPosition(failure) &
      Node.DOCUMENT_POSITION_FOLLOWING,
  ).toBeTruthy();
});

it("shows warnings beside the composer", () => {
  render(view({ warnings: ["Refresh the working copy before accepting."] }));
  expect(
    screen
      .getByText("Refresh the working copy before accepting.")
      .closest('[role="status"]'),
  ).toHaveClass("ui-notice--warning");
});

it.each([
  ["unfiled", null, null],
  ["project without folder", { id: "w", root: null }, null],
  ["attached folder", { id: "w", root: "/project" }, null],
  ["working copy", { id: "w", root: "/project" }, "copy"],
])(
  "reads an inline chart from the right scope: %s",
  async (_label, workspace, checkpoint) => {
    readers.inline
      .mockReset()
      .mockResolvedValue({ mime: "image/png", base64: "image" });
    readers.chat
      .mockReset()
      .mockResolvedValue({ mime: "image/png", base64: "image" });
    const item = { ...message(1), payload: { text: "![Chart](chart.png)" } };
    render(
      view({
        snapshot: {
          session: { id: "s", overrides: { projectCheckpointId: checkpoint } },
          workspace,
          turns: [],
          items: [item],
        } as never,
        renderedItems: [item],
        transcriptEnd: 1,
        totalItems: 1,
      }),
    );
    fireEvent.click(
      await screen.findByRole("button", { name: "Load chat image" }),
    );
    expect(readers.chat).toHaveBeenCalledWith("s", "chart.png");
  },
);

it("allows a follow-up draft while stopping remains the only dispatch action", () => {
  const onDraft = vi.fn();
  onSend.mockClear();
  onStop.mockClear();
  render(
    view({
      active: true,
      disabled: true,
      canEditDraft: true,
      draft: "Next question",
      onDraft,
    }),
  );
  const field = screen.getByRole("textbox", { name: "Message" });
  expect(field).not.toHaveAttribute("readonly");
  fireEvent.change(field, { target: { value: "Next question revised" } });
  expect(onDraft).toHaveBeenCalledWith("Next question revised");
  fireEvent.keyDown(field, { key: "Enter" });
  expect(onSend).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Stop response" }));
  expect(onStop).toHaveBeenCalledOnce();
});

it("shows the work behind a finished answer and a thinking line while running", () => {
  const turn = {
    id: "t1",
    bindingId: "b",
    clientSubmissionId: "s1",
    providerTurnId: "p1",
    state: "completed",
    error: null,
    createdAt: "2026-12-16T10:00:00Z",
    updatedAt: "2026-12-16T10:00:00Z",
    terminalAt: "2026-12-16T10:00:08Z",
  };
  const asked = { ...message(0), turnId: "t1" };
  const answer = { ...message(1), turnId: "t1" };
  const ran: TranscriptItem = {
    ...message(2),
    id: "tool",
    turnId: "t1",
    itemKind: "commandExecution",
    payload: {
      id: "c",
      command: "ls",
      commandActions: [],
      status: "completed",
    },
  };
  const props = {
    snapshot: {
      workspace: null,
      session: { id: "s" },
      sequence: 1,
      activeBinding: null,
      turns: [turn],
      items: [asked, ran, answer],
    } as never,
    renderedItems: [asked, answer],
    totalItems: 2,
    transcriptEnd: 2,
  };
  const page = render(view(props));
  const work = screen.getByText("Worked for 8s · ran 1 command");
  expect(
    work.compareDocumentPosition(screen.getByText("Message 1")) &
      Node.DOCUMENT_POSITION_FOLLOWING,
  ).toBeTruthy();
  expect(screen.queryByText("Thinking…")).toBeNull();
  page.rerender(view({ ...props, submitting: true, pendingUser: "Next" }));
  expect(screen.getByText("Thinking…")).toBeInTheDocument();
});

it("stops a running response with Escape in the message box", () => {
  onStop.mockClear();
  const page = render(view({ active: true }));
  const field = screen.getByRole("textbox", { name: "Message" });
  expect(screen.getByRole("button", { name: "Stop response" })).toBeEnabled();
  fireEvent.keyDown(field, { key: "Escape" });
  expect(onStop).toHaveBeenCalledOnce();
  // An open inspector takes Escape first, and nothing stops while idle.
  page.rerender(view({ active: true, inspectorOpen: true }));
  fireEvent.keyDown(field, { key: "Escape" });
  page.rerender(view());
  fireEvent.keyDown(field, { key: "Escape" });
  expect(onStop).toHaveBeenCalledOnce();
});

it("brings back the last message with Up in an empty message box", () => {
  const onDraft = vi.fn();
  const items = [message(0), message(1), message(2), message(3)];
  const props = {
    snapshot,
    onDraft,
    renderedItems: items,
    totalItems: 4,
    transcriptEnd: 4,
  };
  const page = render(view({ ...props, draft: "Typed" }));
  const field = screen.getByRole("textbox", { name: "Message" });
  fireEvent.keyDown(field, { key: "ArrowUp" });
  expect(onDraft).not.toHaveBeenCalled();
  page.rerender(view(props));
  fireEvent.keyDown(field, { key: "ArrowUp", shiftKey: true });
  expect(onDraft).not.toHaveBeenCalled();
  fireEvent.keyDown(field, { key: "ArrowUp" });
  expect(onDraft).toHaveBeenCalledWith("Message 2");
});
