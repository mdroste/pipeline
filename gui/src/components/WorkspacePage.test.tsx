import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { listen } from "@tauri-apps/api/event";
import { appEvents } from "../lib/appEvents";
import * as platform from "../lib/platform";
import * as voice from "../lib/workbench/voiceClient";
import WorkspacePage from "./WorkspacePage";
import { NavRailSlotProvider, useNavRailSlot } from "./nav-rail/navRailSlot";
import type {
  ConversationSnapshot,
  WorkbenchSession,
  Workspace,
} from "../lib/workbench/sessionTypes";

const mocks = vi.hoisted(() => ({
  modelCatalog: vi.fn(),
  harnessCatalog: vi.fn(),
  listWorkspaces: vi.fn(),
  pendingRequests: vi.fn(),
  connectCodex: vi.fn(),
  accountState: vi.fn(),
  listSessions: vi.fn(),
  conversationSnapshot: vi.fn(),
  sessionSnapshot: vi.fn(),
  createSession: vi.fn(),
  openConversationFile: vi.fn(),
  readConversationFile: vi.fn(),
  previewConversationFile: vi.fn(),
  listConversationFiles: vi.fn(),
  reconcileSession: vi.fn(),
  updateSession: vi.fn(),
  moveSession: vi.fn(),
  deleteSession: vi.fn(),
  generateSessionTitle: vi.fn(),
  sendTurn: vi.fn(),
  interruptTurn: vi.fn(),
  exportConversation: vi.fn(),
  save: vi.fn(),
  listPapers: vi.fn(),
  effectiveHarness: vi.fn(),
  importPaper: vi.fn(),
  open: vi.fn(),
  confirmDialog: vi.fn(),
  promptDialog: vi.fn(),
}));
vi.mock("./DialogService", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./DialogService")>()),
  confirmDialog: mocks.confirmDialog,
  promptDialog: mocks.promptDialog,
}));
vi.mock("./WorkspaceProjectSurface", () => ({
  default: () => (
    <section aria-label="Project working area">Project content</section>
  ),
}));
vi.mock("../lib/programClient", () => ({
  programClient: { queue: vi.fn().mockResolvedValue([]) },
}));
vi.mock("../lib/workbench/workspaceClient", () => ({ workspaceClient: mocks }));
vi.mock("../lib/workbench/conversationClient", () => ({
  conversationClient: mocks,
}));
vi.mock("../lib/workbench/harnessClient", () => ({ harnessClient: mocks }));
vi.mock("../lib/workbench/researchClient", () => ({ researchClient: mocks }));
vi.mock("../lib/workbench/runtimeClient", () => ({ runtimeClient: mocks }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn().mockResolvedValue(() => {}),
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({
  open: mocks.open,
  save: mocks.save,
}));
const workspace: Workspace = {
  id: "project",
  name: "Monetary policy",
  root: null,
  rootIdentity: null,
  settingsRevision: 1,
  revision: 1,
  archivedAt: null,
  missingRootAt: null,
  createdAt: "now",
  updatedAt: "now",
};
let snapshot: ConversationSnapshot;
const scrollIntoView = vi.fn();
beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  const session: WorkbenchSession = {
    id: "conversation",
    title: "Policy discussion",
    workspaceId: null,
    paperId: null,
    presetId: null,
    overrides: {},
    draft: "",
    revision: 1,
    archivedAt: null,
    createdAt: "now",
    updatedAt: "now",
  };
  snapshot = {
    workspace: null,
    session,
    sequence: 1,
    activeBinding: null,
    turns: [],
    items: [],
  };
  mocks.listWorkspaces.mockResolvedValue({ workspaces: [workspace] });
  mocks.pendingRequests.mockResolvedValue([]);
  mocks.modelCatalog.mockResolvedValue({
    models: [
      {
        id: "test-model",
        model: "test-model",
        displayName: "Test model",
        supportedReasoningEfforts: [
          { reasoningEffort: "high", description: "High" },
        ],
      },
    ],
  });
  mocks.connectCodex.mockResolvedValue({});
  mocks.accountState.mockResolvedValue({ status: "signedOut" });
  mocks.listSessions.mockImplementation(async () => ({
    sessions: [snapshot.session],
  }));
  mocks.conversationSnapshot.mockImplementation(async () => snapshot);
  mocks.sessionSnapshot.mockImplementation(async (id: string) =>
    mocks.conversationSnapshot(id),
  );
  mocks.openConversationFile.mockResolvedValue(undefined);
  mocks.readConversationFile.mockResolvedValue({
    path: "figure.png",
    hash: "figure-hash",
    bytes: 1,
    text: null,
    base64: "AA==",
    mime: "image/png",
    editable: false,
    truncated: false,
    externalPath: null,
  });
  mocks.reconcileSession.mockResolvedValue(false);
  mocks.updateSession.mockImplementation(async (request) => {
    snapshot = {
      ...snapshot,
      session: {
        ...snapshot.session,
        ...request,
        revision: snapshot.session.revision + 1,
      },
    };
    return { record: snapshot.session, sequence: 2 };
  });
  Object.defineProperty(HTMLElement.prototype, "scrollIntoView", {
    configurable: true,
    value: scrollIntoView,
  });
});
/** The app shell's sidebar slot, so the page's navigation has somewhere to go. */
function RailSlot() {
  return <div ref={useNavRailSlot()?.setSlot} aria-label="Sidebar" />;
}
function RailHost({ children }: { children: ReactNode }) {
  return (
    <NavRailSlotProvider>
      <RailSlot />
      {children}
    </NavRailSlotProvider>
  );
}
const mount = async () => {
  const view = render(<WorkspacePage />, { wrapper: RailHost });
  await screen.findByRole("heading", { name: "Policy discussion" });
  return view;
};

it("routes a voice question through the selected conversation and leaves Stop available", async ({
  onTestFinished,
}) => {
  const mac = vi.spyOn(platform, "isMac", "get").mockReturnValue(true);
  const audio = vi.spyOn(voice, "startVoice").mockReturnValue(vi.fn());
  onTestFinished(() => {
    mac.mockRestore();
    audio.mockRestore();
  });
  snapshot.session.overrides = { runtime: "codex", model: "test-model" };
  mocks.sendTurn.mockResolvedValueOnce({
    epoch: 1,
    threadId: "thread",
    turnId: "turn",
  });
  await mount();
  const field = screen.getByLabelText("Message");
  fireEvent.change(field, { target: { value: "My draft" } });
  expect(screen.queryByLabelText("Voice chat")).toBeNull();
  fireEvent.change(field, { target: { value: "" } });
  fireEvent.click(screen.getByRole("button", { name: "Voice chat" }));
  expect(audio).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Start talking" }));
  await act(async () => {
    audio.mock.calls[0][1]({ kind: "final", text: "What is the sample?" });
  });
  expect(mocks.sendTurn).toHaveBeenCalledExactlyOnceWith(
    expect.objectContaining({
      sessionId: "conversation",
      text: "What is the sample?",
      model: "test-model",
      expectedPrimary: { runtime: "codex", revision: 1 },
    }),
  );
  expect(screen.getByText("Waiting for ChatGPT…")).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "End voice chat" }));
  expect(screen.getByRole("button", { name: "Stop response" })).toBeEnabled();
  expect(mocks.interruptTurn).not.toHaveBeenCalled();
});

it("keeps the active tab and draft when closing cannot save", async () => {
  localStorage.setItem("pipeline.workspace.sessionId", "conversation");
  await mount();
  const field = screen.getByRole("textbox", { name: "Message" });
  fireEvent.change(field, { target: { value: "Do not lose this" } });
  mocks.updateSession.mockRejectedValue(new Error("Cannot save draft"));
  fireEvent.click(
    screen.getByRole("button", { name: "Close Policy discussion" }),
  );
  await waitFor(() => expect(mocks.updateSession).toHaveBeenCalled());
  expect(
    screen.getByRole("tab", { name: "Policy discussion" }),
  ).toHaveAttribute("aria-selected", "true");
  expect(field).toHaveValue("Do not lose this");
  expect(
    localStorage.getItem("pipeline.workspace.openConversations.unfiled"),
  ).toContain("conversation");
});

it.each(["chat", "project"])(
  "reports a failed Stop from the %s view and allows retry without claiming cancellation",
  async (surface) => {
    snapshot.activeBinding = {
      id: "binding",
      sessionId: "conversation",
      runtimeNamespace: "test",
      providerThreadId: "thread",
      incarnation: 1,
      createdAt: "now",
      retiredAt: null,
      retirementReason: null,
      harnessFingerprint: null,
      instructionSources: [],
    };
    snapshot.turns = [
      {
        id: "turn-record",
        bindingId: "binding",
        clientSubmissionId: "submission",
        providerTurnId: "turn",
        state: "running",
        error: null,
        createdAt: "now",
        updatedAt: "now",
        terminalAt: null,
      },
    ];
    if (surface === "project") {
      localStorage.setItem("pipeline.workspace.workspaceId", workspace.id);
      localStorage.setItem(
        `pipeline.workspace.view.${workspace.id}`,
        "project",
      );
      snapshot.workspace = workspace;
      snapshot.session.workspaceId = workspace.id;
    }
    localStorage.setItem("pipeline.workspace.sessionId", "conversation");
    mocks.interruptTurn.mockRejectedValueOnce(
      new Error("Runtime disconnected"),
    );
    let finish!: () => void;
    mocks.interruptTurn.mockImplementationOnce(
      () =>
        new Promise<void>((resolve) => {
          finish = resolve;
        }),
    );
    render(<WorkspacePage />);
    fireEvent.click(
      await screen.findByRole("button", { name: "Stop response" }),
    );
    expect(await screen.findByText(/Runtime disconnected/)).toBeVisible();
    expect(mocks.reconcileSession).toHaveBeenCalledWith("conversation");
    expect(mocks.interruptTurn).toHaveBeenCalledWith("thread", "turn");
    fireEvent.click(screen.getByRole("button", { name: "Stop response" }));
    expect(screen.getByRole("button", { name: "Stopping…" })).toBeDisabled();
    await act(async () => finish());
    expect(screen.getByRole("button", { name: "Stop response" })).toBeEnabled();
    expect(screen.queryByText(/Runtime disconnected/)).toBeNull();
    expect(mocks.interruptTurn).toHaveBeenCalledTimes(2);
  },
);

it("handles export cancellation, dialog/write failure and a successful retry visibly", async () => {
  await mount();
  const exportConversation = () => {
    fireEvent.click(screen.getByRole("button", { name: "Conversation menu" }));
    fireEvent.click(
      screen.getByRole("menuitem", { name: "Export conversation" }),
    );
  };
  mocks.save.mockResolvedValueOnce(null);
  exportConversation();
  await waitFor(() => expect(mocks.save).toHaveBeenCalledTimes(1));
  expect(mocks.exportConversation).not.toHaveBeenCalled();
  expect(screen.queryByRole("alert")).toBeNull();
  mocks.save.mockRejectedValueOnce(new Error("Dialog unavailable"));
  exportConversation();
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Dialog unavailable",
  );
  mocks.save.mockResolvedValueOnce("/exports/conversation.md");
  mocks.exportConversation.mockRejectedValueOnce(
    new Error("Permission denied"),
  );
  exportConversation();
  await waitFor(() =>
    expect(screen.getByRole("alert")).toHaveTextContent("Permission denied"),
  );
  expect(
    screen.getByRole("heading", { name: "Policy discussion" }),
  ).toBeVisible();
  mocks.save.mockResolvedValueOnce("/exports/retry.md");
  mocks.exportConversation.mockResolvedValueOnce(undefined);
  exportConversation();
  expect(
    await screen.findByText("Conversation exported to /exports/retry.md"),
  ).toBeVisible();
  expect(mocks.exportConversation).toHaveBeenLastCalledWith(
    "conversation",
    "/exports/retry.md",
  );
  expect(screen.queryByRole("alert")).toBeNull();
});

it("offers a way out when no conversation exists to type into", async () => {
  mocks.listSessions.mockResolvedValue({ sessions: [] });
  mocks.createSession.mockImplementation(async () => {
    mocks.listSessions.mockResolvedValue({ sessions: [snapshot.session] });
    return { record: snapshot.session };
  });
  render(<WorkspacePage />);
  const start = await screen.findByRole("button", {
    name: "New conversation",
  });
  expect(screen.getByLabelText("Message")).toBeDisabled();

  fireEvent.click(start);

  await waitFor(() => expect(screen.getByLabelText("Message")).toBeEnabled());
  expect(mocks.createSession).toHaveBeenCalledOnce();
  expect(
    screen.queryByRole("button", { name: "New conversation" }),
  ).not.toBeInTheDocument();
});

it("opens the project view picker while leaving a message draft untouched", async () => {
  localStorage.setItem("pipeline.workspace.workspaceId", workspace.id);
  localStorage.setItem("pipeline.workspace.sessionId", "conversation");
  localStorage.setItem(`pipeline.workspace.view.${workspace.id}`, "assistant");
  snapshot = {
    ...snapshot,
    workspace,
    session: { ...snapshot.session, workspaceId: workspace.id },
  };
  await mount();
  const draft = screen.getByLabelText("Message");
  fireEvent.change(draft, { target: { value: "Keep my assumptions" } });
  fireEvent.click(screen.getByRole("button", { name: "Find a project view" }));
  const search = await screen.findByRole("combobox", {
    name: "Find a project view",
  });
  fireEvent.change(search, { target: { value: "execution settings" } });
  fireEvent.keyDown(search, { key: "Enter" });
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  expect(
    screen.getByRole("button", { name: "Find a project view" }),
  ).toHaveTextContent("Command settings");
  expect(draft).toHaveValue("Keep my assumptions");
  expect(mocks.sendTurn).not.toHaveBeenCalled();
});

it("explicit project entry reveals the project even when the saved view is conversation-only", async () => {
  localStorage.setItem("pipeline.workspace.workspaceId", workspace.id);
  localStorage.setItem("pipeline.workspace.sessionId", "conversation");
  localStorage.setItem(`pipeline.workspace.view.${workspace.id}`, "assistant");
  snapshot = {
    ...snapshot,
    workspace,
    session: { ...snapshot.session, workspaceId: workspace.id },
  };
  render(<WorkspacePage entrySurface="project" entryRequest={1} />);
  await waitFor(() =>
    expect(
      screen.getByRole("region", { name: "Project working area" }),
    ).toBeVisible(),
  );
  expect(mocks.sendTurn).not.toHaveBeenCalled();
});

it("saves the exact composer draft before allowing navigation back to the index", async () => {
  localStorage.setItem("pipeline.workspace.sessionId", "conversation");
  let save: (() => Promise<boolean>) | null = null;
  render(
    <WorkspacePage
      onSaveHandlerChange={(handler) => {
        save = handler;
      }}
    />,
  );
  const message = await screen.findByLabelText("Message");
  await waitFor(() => expect(message).toBeEnabled());
  fireEvent.change(message, {
    target: { value: "Preserve this unfinished argument" },
  });
  const refuse = (event: Event) => event.preventDefault();
  window.addEventListener("pipeline:flush-drafts", refuse);
  try {
    await act(async () => {
      expect(await save!()).toBe(false);
    });
  } finally {
    window.removeEventListener("pipeline:flush-drafts", refuse);
  }
  let allowed = false;
  await act(async () => {
    allowed = await save!();
  });
  expect(allowed).toBe(true);
  expect(mocks.updateSession).toHaveBeenCalledWith(
    expect.objectContaining({
      sessionId: "conversation",
      draft: "Preserve this unfinished argument",
    }),
  );
  expect(mocks.sendTurn).not.toHaveBeenCalled();
});

it("renders generated images in an unfiled conversation", async () => {
  snapshot = {
    ...snapshot,
    items: [
      {
        id: "generated-image",
        turnId: null,
        providerItemId: "generated-image",
        itemKind: "agentMessage",
        payload: { text: "![Generated chart](figure.png)" },
        isFinal: true,
        createdAt: "now",
        updatedAt: "now",
      },
    ],
  };
  await mount();
  expect(
    await screen.findByRole("img", { name: "Generated chart" }),
  ).toHaveAttribute("src", "data:image/png;base64,AA==");
  expect(mocks.readConversationFile).toHaveBeenCalledWith(
    "conversation",
    "figure.png",
  );
});

it("flushes and clears the old conversation when a sidebar entry switches projects", async () => {
  const view = await mount();
  fireEvent.change(screen.getByLabelText("Message"), {
    target: { value: "Keep this draft before switching" },
  });

  view.rerender(
    <WorkspacePage
      entryRequest={1}
      entryTarget={{
        page: "workspace",
        projectId: workspace.id,
        surface: "project",
      }}
    />,
  );

  await waitFor(() =>
    expect(mocks.updateSession).toHaveBeenCalledWith(
      expect.objectContaining({
        sessionId: "conversation",
        draft: "Keep this draft before switching",
      }),
    ),
  );
  await waitFor(() =>
    expect(localStorage.getItem("pipeline.workspace.workspaceId")).toBe(
      workspace.id,
    ),
  );
  expect(
    screen.getByRole("region", { name: "Project working area" }),
  ).toBeVisible();
  expect(
    screen.queryByRole("heading", { name: "Policy discussion" }),
  ).not.toBeInTheDocument();
});

it("opens a linked file beside the chat in a collapsible, resizable pane", async () => {
  Range.prototype.getClientRects = () => [] as unknown as DOMRectList;
  Range.prototype.getBoundingClientRect = () => new DOMRect(0, 0, 10, 10);
  const root = "/private/conversation";
  mocks.listConversationFiles.mockResolvedValue({
    scopeRoot: root,
    listing: null,
  });
  mocks.previewConversationFile.mockResolvedValue({
    path: "analysis.py",
    text: "# Results\nprint(1)",
    mime: "text/plain",
    editable: false,
  });
  snapshot.items = [
    {
      id: "scratch-files",
      turnId: null,
      providerItemId: "native-scratch-files",
      itemKind: "agentMessage",
      payload: { text: `[Python](${root}/analysis.py#L2)` },
      isFinal: true,
      createdAt: "now",
      updatedAt: "now",
    },
  ];
  await mount();
  const toggle = screen.getByRole("button", { name: "Conversation files" });
  expect(toggle).toHaveAttribute("aria-expanded", "false");
  expect(
    screen.queryByRole("region", { name: "Conversation files" }),
  ).toBeNull();
  expect(mocks.listConversationFiles).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("link", { name: "Python" }));
  const panel = await screen.findByRole("region", {
    name: "Conversation files",
  });
  expect(toggle).toHaveAttribute("aria-expanded", "true");
  expect(screen.getByRole("textbox", { name: "Message" })).toBeVisible();
  // Opening the first source file also loads the editor and its language.
  expect(
    await within(panel).findByText("Ln 2, Col 1", {}, { timeout: 5000 }),
  ).toBeVisible();
  expect(within(panel).getByLabelText("Source language")).toHaveValue("python");
  expect(
    within(panel).getByRole("button", { name: "Show file list" }),
  ).toBeVisible();
  expect(within(panel).queryByRole("tree")).toBeNull();
  const divider = within(panel).getByRole("separator", {
    name: "Resize conversation files",
  });
  fireEvent.keyDown(divider, { key: "ArrowLeft", shiftKey: true });
  expect(panel).toHaveStyle({ width: "552px" });
  fireEvent.click(
    within(panel).getByRole("button", { name: "Close conversation files" }),
  );
  expect(toggle).toHaveAttribute("aria-expanded", "false");
  expect(panel).not.toBeInTheDocument();
  fireEvent.click(toggle);
  const reopened = screen.getByRole("region", { name: "Conversation files" });
  expect(reopened).toHaveStyle({ width: "552px" });
  expect(
    await within(reopened).findByRole("treeitem", { name: "analysis.py" }),
  ).toBeVisible();
  fireEvent.click(toggle);
  expect(reopened).not.toBeInTheDocument();
  expect(mocks.openConversationFile).not.toHaveBeenCalled();
});

it("opens the attach menu lazily and offers only things added to a message", async () => {
  await mount();
  expect(mocks.listPapers).not.toHaveBeenCalled();
  expect(mocks.effectiveHarness).not.toHaveBeenCalled();
  const attach = screen.getByRole("button", { name: "Add to message" });
  fireEvent.click(attach);
  expect(screen.getByRole("menuitem", { name: /^Add files/ })).toHaveFocus();
  expect(
    screen.getByRole("menuitem", { name: /^Add a project document/ }),
  ).toBeInTheDocument();
  // Navigation, settings, and unavailable features are not attachments.
  for (const name of [/Voice input/, /^Projects/, /Assistant settings/])
    expect(screen.queryByRole("menuitem", { name })).not.toBeInTheDocument();
  expect(mocks.listPapers).not.toHaveBeenCalled();
  fireEvent.keyDown(document.activeElement!, { key: "Escape" });
  expect(screen.queryByRole("menu")).not.toBeInTheDocument();
  expect(attach).toHaveFocus();
  expect(mocks.sendTurn).not.toHaveBeenCalled();
});

it("jumps to an older response through search while keeping at most 50 transcript messages mounted", async () => {
  snapshot.items = Array.from({ length: 405 }, (_, index) => ({
    id: `message-${index}`,
    turnId: null,
    providerItemId: `native-${index}`,
    itemKind: index % 2 ? "agentMessage" : "userMessage",
    payload: {
      text:
        index === 1
          ? "The early identification argument"
          : `Message body ${index}`,
    },
    isFinal: true,
    createdAt: "now",
    updatedAt: "now",
  }));
  await mount();
  expect(screen.getAllByRole("article")).toHaveLength(50);
  expect(document.getElementById("workspace-message-message-1")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Conversation menu" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Outline" }));
  fireEvent.change(screen.getByLabelText("Search prompts and responses"), {
    target: { value: "identification" },
  });
  const outline = within(
    screen.getByRole("complementary", { name: "Conversation outline" }),
  );
  fireEvent.click(
    outline.getByRole("button", {
      name: /Response.*The early identification argument/,
    }),
  );
  await waitFor(() =>
    expect(
      document.getElementById("workspace-message-message-1"),
    ).toHaveFocus(),
  );
  expect(screen.getAllByRole("article").length).toBeLessThanOrEqual(50);
  expect(scrollIntoView).toHaveBeenCalled();
  expect(
    screen.queryByRole("button", { name: "Return to conversation" }),
  ).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "↓ Latest" }));
  expect(
    document.getElementById("workspace-message-message-404"),
  ).toBeInTheDocument();
});

it("does not send Enter while an input method is composing", async () => {
  await mount();
  const input = screen.getByLabelText("Message");
  fireEvent.change(input, { target: { value: "研究" } });
  fireEvent.keyDown(input, { key: "Enter", isComposing: true });
  expect(mocks.sendTurn).not.toHaveBeenCalled();
});

it("imports several files, reports failed extraction, and explicitly selects readable context", async () => {
  snapshot = {
    ...snapshot,
    workspace,
    session: {
      ...snapshot.session,
      workspaceId: workspace.id,
      draft: "My unsaved question",
    },
  };
  mocks.listPapers.mockResolvedValue([]);
  mocks.effectiveHarness.mockResolvedValue({ enabledModules: [] });
  mocks.open.mockResolvedValue(["/tmp/paper.md", "/tmp/scanned.pdf"]);
  mocks.importPaper.mockImplementation(async (request) => ({
    paper: { id: request.title, title: request.title },
    revision: {
      extraction: {
        status: request.title === "paper.md" ? "complete" : "failed",
        error: "No readable text",
      },
    },
  }));
  await mount();
  fireEvent.click(screen.getByRole("button", { name: "Add to message" }));
  fireEvent.click(screen.getByRole("menuitem", { name: /^Add files/ }));
  fireEvent.click(await screen.findByRole("button", { name: "Choose files…" }));
  await screen.findByText("paper.md");
  await screen.findByText("Text unavailable: No readable text");
  expect(mocks.importPaper).toHaveBeenCalledTimes(2);
  const buttons = screen.getAllByRole("button", {
    name: "Use in conversation",
  });
  expect(buttons[0]).toBeDisabled();
  fireEvent.click(buttons[1]);
  await waitFor(() =>
    expect(mocks.updateSession).toHaveBeenCalledWith(
      expect.objectContaining({ paperId: "paper.md" }),
    ),
  );
  // Attaching a paper brings its context without changing the profile.
  expect(
    mocks.updateSession.mock.calls.some(
      (call) => (call[0] as { presetId?: string }).presetId !== undefined,
    ),
  ).toBe(false);
  expect(screen.getByLabelText("Message")).toHaveValue("My unsaved question");
  expect(mocks.sendTurn).not.toHaveBeenCalled();
});

it("blocks sending while files are being imported", async () => {
  snapshot = {
    ...snapshot,
    workspace,
    session: {
      ...snapshot.session,
      workspaceId: workspace.id,
      draft: "Read this",
    },
  };
  mocks.listPapers.mockResolvedValue([]);
  mocks.effectiveHarness.mockResolvedValue({
    enabledModules: ["paper_context"],
  });
  let release!: (value: null) => void;
  mocks.open.mockImplementation(
    () =>
      new Promise((resolve) => {
        release = resolve;
      }),
  );
  await mount();
  fireEvent.click(screen.getByRole("button", { name: "Add to message" }));
  fireEvent.click(screen.getByRole("menuitem", { name: /^Add files/ }));
  fireEvent.click(await screen.findByRole("button", { name: "Choose files…" }));
  expect(screen.getByRole("button", { name: "Send" })).toBeDisabled();
  expect(
    screen.getByRole("button", { name: "New conversation" }),
  ).toBeDisabled();
  await act(async () => release(null));
  expect(screen.getByRole("button", { name: "Send" })).toBeEnabled();
});

it("recovers an immediate mode-exit draft even if its database save fails", async () => {
  const view = render(<WorkspacePage />);
  await screen.findByRole("heading", { name: "Policy discussion" });
  mocks.updateSession.mockRejectedValue({ message: "Temporary store failure" });
  fireEvent.change(screen.getByLabelText("Message"), {
    target: { value: "Exact unsent question αβ" },
  });
  view.unmount();
  await waitFor(() =>
    expect(mocks.updateSession).toHaveBeenCalledWith(
      expect.objectContaining({ draft: "Exact unsent question αβ" }),
    ),
  );
  expect(localStorage.getItem("pipeline.pendingDraft.conversation")).toBe(
    "Exact unsent question αβ",
  );
  render(<WorkspacePage />);
  await screen.findByRole("heading", { name: "Policy discussion" });
  expect(screen.getByLabelText("Message")).toHaveValue(
    "Exact unsent question αβ",
  );
  expect(mocks.sendTurn).not.toHaveBeenCalled();
});

it("sends with the saved model after the bottom model selector fails to save", async () => {
  mocks.accountState.mockResolvedValue({ status: "chatgpt" });
  await mount();
  fireEvent.click(screen.getByRole("button", { name: /^Model:/ }));
  const option = await screen.findByRole("option", { name: /Test model/ });
  fireEvent.change(screen.getByLabelText("Message"), {
    target: { value: "Keep this question" },
  });
  mocks.updateSession.mockRejectedValue(new Error("Store unavailable"));
  fireEvent.click(option);
  await screen.findByText(/Model selection could not be saved/);
  mocks.sendTurn.mockResolvedValueOnce({
    epoch: 1,
    threadId: "thread",
    turnId: "turn",
  });
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  await waitFor(() =>
    expect(mocks.sendTurn).toHaveBeenCalledWith(
      expect.objectContaining({ text: "Keep this question", model: null }),
    ),
  );
});

it("reverts a model that failed to save, so choosing it again retries", async () => {
  mocks.accountState.mockResolvedValue({ status: "chatgpt" });
  await mount();
  const choose = async () => {
    const menu = screen.getByRole("button", { name: /^Model:/ });
    if (menu.getAttribute("aria-expanded") !== "true") fireEvent.click(menu);
    fireEvent.click(await screen.findByRole("option", { name: /Test model/ }));
  };
  mocks.updateSession.mockRejectedValueOnce(new Error("Revision conflict"));
  await choose();
  await screen.findByText(/Select the model again to retry/);
  expect(mocks.updateSession).toHaveBeenCalledTimes(1);
  await choose();
  await waitFor(() => expect(mocks.updateSession).toHaveBeenCalledTimes(2));
  expect(mocks.updateSession).toHaveBeenLastCalledWith(
    expect.objectContaining({
      overrides: expect.objectContaining({ model: "test-model" }),
    }),
  );
});

it("reads approvals and the transcript again after live events were lost", async () => {
  await mount();
  const lagged = vi
    .mocked(listen)
    .mock.calls.find(([name]) => name === "workbench:event-lagged")?.[1] as
    (() => void) | undefined;
  expect(lagged).toBeDefined();
  mocks.pendingRequests.mockClear();
  mocks.conversationSnapshot.mockClear();
  await act(async () => lagged!());
  expect(mocks.pendingRequests).toHaveBeenCalledTimes(1);
  expect(mocks.conversationSnapshot).toHaveBeenCalledWith("conversation");
});

it("clears a sent message the host left saved as the draft", async () => {
  mocks.sendTurn.mockImplementation(async ({ text }) => {
    snapshot = { ...snapshot, session: { ...snapshot.session, draft: text } };
    return {
      epoch: 1,
      threadId: "thread",
      turnId: "turn",
      draftCleared: false,
    };
  });
  await mount();
  fireEvent.change(screen.getByLabelText("Message"), {
    target: { value: "Already sent" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  await waitFor(() => expect(snapshot.session.draft).toBe(""));
});

it("keeps text typed while a message was sending when the host keeps the draft", async () => {
  let acknowledge!: (result: Record<string, unknown>) => void;
  mocks.sendTurn.mockImplementation(
    () => new Promise((resolve) => (acknowledge = resolve)),
  );
  await mount();
  fireEvent.change(screen.getByLabelText("Message"), {
    target: { value: "Already sent" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  await waitFor(() => expect(mocks.sendTurn).toHaveBeenCalled());
  fireEvent.change(screen.getByLabelText("Message"), {
    target: { value: "Typed while sending" },
  });
  mocks.updateSession.mockClear();
  await act(async () =>
    acknowledge({
      epoch: 1,
      threadId: "thread",
      turnId: "turn",
      draftCleared: false,
    }),
  );
  expect(mocks.updateSession).not.toHaveBeenCalledWith(
    expect.objectContaining({ draft: "" }),
  );
});

it("waits for model selection to save before sending with the selected model", async () => {
  mocks.accountState.mockResolvedValue({ status: "chatgpt" });
  let release!: () => void;
  const saved = new Promise<void>((resolve) => {
    release = resolve;
  });
  const update = mocks.updateSession.getMockImplementation()!;
  mocks.updateSession.mockImplementation(async (request) => {
    if (request.overrides) await saved;
    return update(request);
  });
  mocks.sendTurn.mockResolvedValue({ threadId: "thread", turnId: "turn" });
  await mount();
  fireEvent.click(screen.getByRole("button", { name: /^Model:/ }));
  fireEvent.click(await screen.findByRole("option", { name: /Test model/ }));
  fireEvent.change(screen.getByLabelText("Message"), {
    target: { value: "Use the selected model" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  expect(mocks.sendTurn).not.toHaveBeenCalled();
  await act(async () => release());
  await waitFor(() =>
    expect(mocks.sendTurn).toHaveBeenCalledWith(
      expect.objectContaining({
        model: "test-model",
        effort: null,
        text: "Use the selected model",
      }),
    ),
  );
});

it("retains unsaved assistant instructions and the message across inspector switches", async () => {
  const preset = {
    id: "research_assistant",
    name: "Research assistant",
    instructions: "Be precise.",
    modules: [],
    revision: 1,
    builtIn: true,
  };
  mocks.harnessCatalog.mockResolvedValue({ presets: [preset], modules: [] });
  mocks.effectiveHarness.mockResolvedValue({
    preset,
    mode: "inspect",
    contextBudgetBytes: 65536,
    enabledModules: [],
    unavailableModules: [],
    diagnostics: [],
    fingerprint: "test",
    valueSources: {},
  });
  await mount();
  fireEvent.change(screen.getByLabelText("Message"), {
    target: { value: "Draft message" },
  });
  fireEvent.click(
    within(
      screen.getByLabelText("Message").closest(".workspace-composer")!,
    ).getByRole("button", { name: "Assistant settings" }),
  );
  const instructions = await screen.findByLabelText("Additional instructions");
  fireEvent.click(
    screen.getByText("Create a customized profile", { selector: "summary" }),
  );
  fireEvent.change(instructions, {
    target: { value: "Keep these exact assumptions" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Conversation menu" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Outline" }));
  expect(instructions).not.toBeVisible();
  fireEvent.click(
    within(
      screen.getByLabelText("Message").closest(".workspace-composer")!,
    ).getByRole("button", { name: "Assistant settings" }),
  );
  expect(instructions).toBeVisible();
  expect(instructions).toHaveValue("Keep these exact assumptions");
  expect(screen.getByLabelText("Message")).toHaveValue("Draft message");
  expect(
    screen.queryByRole("separator", { name: "Resize research workspace" }),
  ).not.toBeInTheDocument();
});

it("loads an initial conversation deep link without blanking its saved draft", async () => {
  snapshot = {
    ...snapshot,
    workspace,
    session: {
      ...snapshot.session,
      workspaceId: workspace.id,
      draft: "Keep my unsent question",
    },
  };
  render(
    <WorkspacePage
      entryRequest={1}
      entryTarget={{
        page: "workspace",
        sessionId: "conversation",
        surface: "chat",
      }}
    />,
  );
  await waitFor(() =>
    expect(screen.getByLabelText("Message")).toHaveValue(
      "Keep my unsent question",
    ),
  );
  expect(mocks.updateSession).not.toHaveBeenCalledWith(
    expect.objectContaining({ sessionId: "conversation", draft: "" }),
  );
});

describe("while the chat fills the page", () => {
  const filedInProject = () => {
    localStorage.setItem("pipeline.workspace.workspaceId", workspace.id);
    localStorage.setItem("pipeline.workspace.sessionId", "conversation");
    localStorage.setItem(
      `pipeline.workspace.view.${workspace.id}`,
      "assistant",
    );
    snapshot.workspace = { ...workspace, root: "/research" };
    snapshot.session.workspaceId = workspace.id;
  };
  const hiddenProject = async () => {
    render(<WorkspacePage />, { wrapper: RailHost });
    await screen.findByRole("heading", { name: "Policy discussion" });
    const project = await screen.findByLabelText("Project working area");
    expect(project).not.toBeVisible();
    return project;
  };

  it.each([
    ["open-file", { location: { path: "paper.tex" } }],
    ["open-object", { object: { id: "source" } }],
    ["workspace-destination", { tab: "edits" }],
  ] as const)("%s shows the project pane", async (event, detail) => {
    filedInProject();
    const project = await hiddenProject();
    act(() =>
      appEvents.emit(event, { workspaceId: workspace.id, ...detail } as never),
    );
    await waitFor(() => expect(project).toBeVisible());
  });

  it("ignores a request for another project", async () => {
    filedInProject();
    const project = await hiddenProject();
    act(() =>
      appEvents.emit("open-file", {
        workspaceId: "another",
        location: { path: "paper.tex" },
      }),
    );
    expect(project).not.toBeVisible();
  });

  it("Review edits shows the project pane", async () => {
    filedInProject();
    snapshot.session.overrides = { automaticWorkingCopy: true };
    const project = await hiddenProject();
    fireEvent.click(screen.getByRole("button", { name: "Review edits" }));
    await waitFor(() => expect(project).toBeVisible());
  });
});

it("shows open conversations as tabs and switches between them", async () => {
  localStorage.setItem(
    "pipeline.workspace.openConversations.unfiled",
    JSON.stringify([{ id: "earlier", title: "Earlier chat" }]),
  );
  await mount();
  const strip = screen.getByRole("tablist", { name: "Open conversations" });
  await waitFor(() =>
    expect(
      within(strip)
        .getAllByRole("tab")
        .map((tab) => tab.textContent),
    ).toEqual(["Earlier chat", "Policy discussion"]),
  );
  expect(
    within(strip).getByRole("tab", { name: "Policy discussion" }),
  ).toHaveAttribute("aria-selected", "true");
  fireEvent.click(within(strip).getByRole("tab", { name: "Earlier chat" }));
  await waitFor(() =>
    expect(mocks.conversationSnapshot).toHaveBeenCalledWith("earlier"),
  );
});

it("closes the last conversation tab to an empty conversation", async () => {
  await mount();
  fireEvent.click(
    await screen.findByRole("button", { name: "Close Policy discussion" }),
  );
  await screen.findByRole("heading", { name: "New conversation" });
  expect(
    screen.queryByRole("tablist", { name: "Open conversations" }),
  ).toBeNull();
  expect(
    JSON.parse(
      localStorage.getItem("pipeline.workspace.openConversations.unfiled")!,
    ),
  ).toEqual([]);
});

it("persists a follow-up draft during an active response and restores it on return", async () => {
  mocks.sendTurn.mockResolvedValue({
    epoch: 1,
    threadId: "thread",
    turnId: "turn",
    draftCleared: true,
  });
  const page = await mount();
  fireEvent.change(screen.getByLabelText("Message"), {
    target: { value: "First question" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  await screen.findByRole("button", { name: "Stop response" });
  const field = screen.getByLabelText("Message");
  expect(field).not.toHaveAttribute("readonly");
  fireEvent.change(field, { target: { value: "Follow-up while running" } });
  await waitFor(() =>
    expect(snapshot.session.draft).toBe("Follow-up while running"),
  );
  expect(localStorage.getItem("pipeline.pendingDraft.conversation")).toBe(
    "Follow-up while running",
  );
  fireEvent.keyDown(field, { key: "Enter" });
  expect(mocks.sendTurn).toHaveBeenCalledOnce();
  page.unmount();
  await mount();
  expect(screen.getByLabelText("Message")).toHaveValue(
    "Follow-up while running",
  );
});

it.each([2, 20, 200])(
  "keeps stable actions in the same compact menu with %i conversations",
  async (count) => {
    mocks.listSessions.mockResolvedValue({
      sessions: [
        snapshot.session,
        ...Array.from({ length: count - 1 }, (_, i) => ({
          ...snapshot.session,
          id: `older-${i}`,
          title: `Older ${i}`,
        })),
      ],
    });
    await mount();
    fireEvent.click(screen.getByRole("button", { name: "Conversation menu" }));
    expect(
      screen.getAllByRole("menuitem").map((item) => item.textContent),
    ).toEqual([
      "Switch conversation…",
      "Outline",
      "Context",
      "Activity & follow-ups",
      "Export conversation",
      "Archive conversation",
    ]);
    const emit = vi.spyOn(appEvents, "emit");
    fireEvent.click(
      screen.getByRole("menuitem", { name: "Switch conversation…" }),
    );
    expect(emit).toHaveBeenCalledWith("open-search", { kind: "Conversations" });
    emit.mockRestore();
  },
);

it("still takes a new-project request after a render with the same props", async () => {
  const handled = vi.fn();
  const page = (request: number) => (
    <WorkspacePage
      newProjectRequest={request}
      onNewProjectRequestHandled={handled}
    />
  );
  const view = render(page(0), { wrapper: RailHost });
  await screen.findByRole("heading", { name: "Policy discussion" });
  // The memoized page skips this render; the next prop change still lands.
  view.rerender(page(0));
  expect(handled).not.toHaveBeenCalled();
  view.rerender(page(1));
  expect(
    await screen.findByRole("dialog", { name: "New project" }),
  ).toBeVisible();
  expect(handled).toHaveBeenCalledTimes(1);
});
