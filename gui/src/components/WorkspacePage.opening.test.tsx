import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import WorkspacePage from "./WorkspacePage";
import { createWorkspacePageFixture } from "../test/workspacePageFixture";
import type {
  ConversationSnapshot,
  Workspace,
} from "../lib/workbench/sessionTypes";

const mocks = vi.hoisted(() => ({
  listWorkspaces: vi.fn(),
  pendingRequests: vi.fn(),
  connectCodex: vi.fn(),
  accountState: vi.fn(),
  activeTurns: vi.fn(),
  listSessions: vi.fn(),
  conversationSnapshot: vi.fn(),
  sessionSnapshot: vi.fn(),
  reconcileSession: vi.fn(),
  updateSession: vi.fn(),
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
vi.mock("../lib/workbench/runtimeClient", () => ({ runtimeClient: mocks }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn().mockResolvedValue(() => {}),
}));

const workspace = { id: "project", name: "Monetary policy" } as Workspace;
const fixture = createWorkspacePageFixture(mocks);
const { RailHost } = fixture;
let snapshot: ConversationSnapshot;
beforeEach(() => {
  snapshot = fixture.snapshot();
  fixture.reset(() => snapshot);
  mocks.listWorkspaces.mockResolvedValue({ workspaces: [workspace] });
  mocks.activeTurns.mockResolvedValue([]);
  mocks.sessionSnapshot.mockImplementation(async (id: string) =>
    mocks.conversationSnapshot(id),
  );
});

it("puts the cursor in the composer when a conversation opens", async () => {
  const second = { ...snapshot.session, id: "second", title: "Second chat" };
  mocks.listSessions.mockResolvedValue({
    sessions: [snapshot.session, second],
  });
  mocks.conversationSnapshot.mockImplementation(async (id: string) =>
    id === second.id ? { ...snapshot, session: second } : snapshot,
  );
  render(
    <WorkspacePage
      entryRequest={1}
      entrySurface="chat"
      entryTarget={{
        page: "workspace",
        sessionId: snapshot.session.id,
        surface: "chat",
      }}
    />,
    { wrapper: RailHost },
  );
  await screen.findByRole("heading", { name: "Policy discussion" });
  // The conversation and the sidebar page can arrive in either order.
  fireEvent.click(await screen.findByRole("button", { name: "Second chat" }));
  await screen.findByRole("heading", { name: "Second chat" });
  await waitFor(() => expect(screen.getByLabelText("Message")).toHaveFocus());
});

it("reveals a conversation in the project it opens, not the project left", async () => {
  const other = { ...workspace, id: "other", name: "Other" };
  const inOther = {
    ...snapshot,
    workspace: other,
    session: { ...snapshot.session, workspaceId: other.id },
  };
  mocks.listWorkspaces.mockResolvedValue({ workspaces: [workspace, other] });
  localStorage.setItem(`pipeline.workspace.view.${workspace.id}`, "project");
  localStorage.setItem(`pipeline.workspace.view.${other.id}`, "project");
  const view = render(
    <WorkspacePage
      entryRequest={1}
      entrySurface="project"
      entryTarget={{
        page: "workspace",
        projectId: workspace.id,
        surface: "project",
      }}
    />,
  );
  await screen.findByRole("region", { name: "Project working area" });
  snapshot = inOther;
  view.rerender(
    <WorkspacePage
      entryRequest={2}
      entrySurface="chat"
      entryTarget={{
        page: "workspace",
        projectId: other.id,
        sessionId: "conversation",
        surface: "chat",
      }}
    />,
  );
  await waitFor(() =>
    expect(localStorage.getItem(`pipeline.workspace.view.${other.id}`)).toBe(
      "assistant",
    ),
  );
  expect(localStorage.getItem(`pipeline.workspace.view.${workspace.id}`)).toBe(
    "project",
  );
});
