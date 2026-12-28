import { render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import WorkspacePage from "./WorkspacePage";
import { createWorkspacePageFixture } from "../test/workspacePageFixture";
import type {
  ConversationSnapshot,
  TranscriptItem,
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
  messageWindow: vi.fn(),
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
const fixture = createWorkspacePageFixture(mocks);
let snapshot: ConversationSnapshot;
const scrolled = vi.fn();
beforeEach(() => {
  Element.prototype.scrollIntoView = scrolled;
  snapshot = fixture.snapshot({
    session: fixture.session({ id: "talk", title: "Standard errors" }),
    items: [item("latest", "agentMessage", "The tables are rebuilt.")],
    olderCursor: older,
  });
  fixture.reset(() => snapshot);
  mocks.activeTurn.mockResolvedValue(null);
  mocks.messageWindow.mockResolvedValue({
    items: [
      item("asked", "userMessage", "Where did we settle clustering?"),
      item("settled", "agentMessage", "Cluster by firm."),
    ],
    nextCursor: null,
  });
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

it("opens a search result's conversation at its message, seeking directly to that page", async () => {
  open("settled");
  const message = await screen.findByText("Cluster by firm.");
  const article = message.closest("article")!;
  expect(article).toHaveAttribute("id", "workspace-message-settled");
  expect(mocks.messageWindow).toHaveBeenCalledWith("talk", {
    target: "settled",
  });
  await waitFor(() => expect(article).toHaveAttribute("data-selected", "true"));
  await waitFor(() =>
    expect(scrolled.mock.contexts).toContain(
      document.getElementById("workspace-message-settled"),
    ),
  );
  expect(mocks.messageWindow).toHaveBeenCalledTimes(1);
});

it("says so when the conversation no longer holds the message", async () => {
  mocks.messageWindow.mockResolvedValueOnce({ items: [], nextCursor: null });
  open("removed");
  expect(
    await screen.findByText("That message is no longer in this conversation."),
  ).toBeVisible();
  expect(mocks.messageWindow).toHaveBeenCalledTimes(1);
  expect(
    screen.getByText("The tables are rebuilt.").closest("article"),
  ).not.toHaveAttribute("data-selected");
});
