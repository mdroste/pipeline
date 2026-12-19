import { render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import WorkspacePage from "./WorkspacePage";
import type {
  ConversationSnapshot,
  TranscriptItem,
  WorkbenchSession,
} from "../lib/workbench/sessionTypes";

const mocks = vi.hoisted(() => ({
  listWorkspaces: vi.fn(),
  pendingRequests: vi.fn(),
  connectCodex: vi.fn(),
  accountState: vi.fn(),
  activeTurn: vi.fn(),
  listSessions: vi.fn(),
  conversationSnapshot: vi.fn(),
  sessionSnapshot: vi.fn(),
  transcriptPage: vi.fn(),
  reconcileSession: vi.fn(),
  updateSession: vi.fn(),
}));
vi.mock("./WorkspaceProjectSurface", () => ({
  default: () => <section aria-label="Project working area" />,
}));
vi.mock("../lib/programClient", () => ({
  programClient: { queue: vi.fn().mockResolvedValue([]) },
}));
vi.mock("../lib/workbench/workspaceClient", () => ({ workspaceClient: mocks }));
vi.mock("../lib/workbench/conversationClient", () => ({
  conversationClient: mocks,
}));
vi.mock("../lib/workbench/runtimeClient", () => ({ runtimeClient: mocks }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn().mockResolvedValue(() => {}),
}));

const item = (id: string, itemKind: string, text: string): TranscriptItem => ({
  id,
  providerItemId: id,
  turnId: null,
  itemKind,
  payload: { text, runtime: "claude" },
  isFinal: true,
  createdAt: "2026-03-01T09:00:00Z",
  updatedAt: "2026-03-01",
});
const older = { createdAt: "2026-03-02", id: "latest" };
let snapshot: ConversationSnapshot;
const scrolled = vi.fn();
beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  Element.prototype.scrollIntoView = scrolled;
  const session = {
    id: "talk",
    title: "Standard errors",
    workspaceId: null,
    overrides: {},
    draft: "",
    revision: 1,
    archivedAt: null,
  } as unknown as WorkbenchSession;
  snapshot = {
    workspace: null,
    session,
    sequence: 1,
    activeBinding: null,
    turns: [],
    items: [item("latest", "agentMessage", "The tables are rebuilt.")],
    olderCursor: older,
  };
  mocks.listWorkspaces.mockResolvedValue({ workspaces: [] });
  mocks.pendingRequests.mockResolvedValue([]);
  mocks.connectCodex.mockResolvedValue({});
  mocks.accountState.mockResolvedValue({ status: "signedOut" });
  mocks.activeTurn.mockResolvedValue(null);
  mocks.listSessions.mockImplementation(async () => ({
    sessions: [snapshot.session],
  }));
  mocks.conversationSnapshot.mockImplementation(async () => snapshot);
  mocks.sessionSnapshot.mockImplementation(async () => snapshot);
  mocks.transcriptPage.mockResolvedValue({
    items: [
      item("asked", "userMessage", "Where did we settle clustering?"),
      item("settled", "agentMessage", "Cluster by firm."),
    ],
    nextCursor: null,
  });
  mocks.reconcileSession.mockResolvedValue(false);
  mocks.updateSession.mockImplementation(async () => ({
    record: snapshot.session,
    sequence: 2,
  }));
});
afterEach(() => {
  Reflect.deleteProperty(Element.prototype, "scrollIntoView");
});

const open = (messageId: string) =>
  render(
    <WorkspacePage
      entryRequest={1}
      entrySurface="chat"
      entryTarget={{
        page: "workspace",
        sessionId: "talk",
        messageId,
        surface: "chat",
      }}
    />,
  );

it("opens a search result's conversation at its message, reading older messages first", async () => {
  open("settled");
  const message = await screen.findByText("Cluster by firm.");
  const article = message.closest("article")!;
  expect(article).toHaveAttribute("id", "workspace-message-settled");
  expect(mocks.transcriptPage).toHaveBeenCalledWith("talk", older);
  await waitFor(() => expect(article).toHaveAttribute("data-selected", "true"));
  await waitFor(() =>
    expect(scrolled.mock.contexts).toContain(
      document.getElementById("workspace-message-settled"),
    ),
  );
  expect(screen.getByText("The tables are rebuilt.")).toBeInTheDocument();
});

it("says so when the conversation no longer holds the message", async () => {
  open("removed");
  expect(
    await screen.findByText("That message is no longer in this conversation."),
  ).toBeVisible();
  expect(mocks.transcriptPage).toHaveBeenCalledTimes(1);
  expect(
    screen.getByText("Cluster by firm.").closest("article"),
  ).not.toHaveAttribute("data-selected");
});
