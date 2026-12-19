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
import WorkspacePage from "./WorkspacePage";
import { NavRailSlotProvider, useNavRailSlot } from "./nav-rail/navRailSlot";
import type {
  ConversationSnapshot,
  Workspace,
} from "../lib/workbench/sessionTypes";

const mocks = vi.hoisted(() => ({
  modelCatalog: vi.fn(),
  harnessCatalog: vi.fn(),
  effectiveHarness: vi.fn(),
  listWorkspaces: vi.fn(),
  pendingRequests: vi.fn(),
  connectCodex: vi.fn(),
  accountState: vi.fn(),
  listSessions: vi.fn(),
  conversationSnapshot: vi.fn(),
  sessionSnapshot: vi.fn(),
  reconcileSession: vi.fn(),
  updateSession: vi.fn(),
  listPapers: vi.fn(),
  surfaceRender: vi.fn(),
  chatList: vi.fn(),
}));
// Memoized like the real surface, so the tests below catch unstable props.
vi.mock("./WorkspaceProjectSurface", async () => {
  const { memo, useContext } = await import("react");
  const { ProjectChatsContext } = await import("./WorkspaceChatList");
  // Draws the Conversations list the page hands over, as the real outlet does.
  function ChatList() {
    const list = useContext(ProjectChatsContext);
    mocks.chatList(list);
    return list;
  }
  return {
    default: memo(function Surface() {
      mocks.surfaceRender();
      return (
        <section aria-label="Project working area">
          Project content
          <ChatList />
        </section>
      );
    }),
  };
});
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
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

const workspace = {
  id: "project",
  name: "Monetary policy",
  root: "/research",
  revision: 1,
} as Workspace;
let snapshot: ConversationSnapshot;

beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  snapshot = {
    workspace,
    sequence: 1,
    turns: [],
    items: [],
    session: {
      id: "conversation",
      title: "Policy discussion",
      workspaceId: workspace.id,
      paperId: null,
      presetId: null,
      overrides: {},
      draft: "",
      revision: 1,
      archivedAt: null,
      createdAt: "now",
      updatedAt: "now",
    },
    activeBinding: {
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
    },
  };
  mocks.listWorkspaces.mockResolvedValue({ workspaces: [workspace] });
  mocks.pendingRequests.mockResolvedValue([]);
  mocks.modelCatalog.mockResolvedValue({ models: [] });
  mocks.connectCodex.mockResolvedValue({});
  mocks.accountState.mockResolvedValue({ status: "signedOut" });
  mocks.listSessions.mockImplementation(async () => ({
    sessions: [snapshot.session],
  }));
  mocks.conversationSnapshot.mockImplementation(async () => snapshot);
  mocks.sessionSnapshot.mockImplementation(async () => snapshot);
  mocks.reconcileSession.mockResolvedValue(false);
  mocks.updateSession.mockImplementation(async () => ({
    record: snapshot.session,
    sequence: 2,
  }));
  HTMLElement.prototype.scrollIntoView = vi.fn();
});

function RailHost({ children }: { children: ReactNode }) {
  const Slot = () => (
    <div ref={useNavRailSlot()?.setSlot} aria-label="Sidebar" />
  );
  return (
    <NavRailSlotProvider>
      <Slot />
      {children}
    </NavRailSlotProvider>
  );
}

describe("entering a project at a named destination", () => {
  const object = { kind: "source", id: "s", revision: "r" };
  const layoutKey = `pipeline.desk.${workspace.id}`;
  const saved = () => JSON.parse(localStorage.getItem(layoutKey)!);
  const target = {
    page: "workspace",
    projectId: workspace.id,
    surface: "project",
    destination: "tasks",
  } as const;
  beforeEach(() =>
    localStorage.setItem(
      layoutKey,
      JSON.stringify({ tab: "overview", object, comparison: object }),
    ),
  );

  it("clears a saved research item so it can't cover the destination", async () => {
    const heard = vi.fn();
    const off = appEvents.on("workspace-destination", heard);
    render(<WorkspacePage entryRequest={1} entryTarget={target} />);
    await waitFor(() => expect(saved().object).toBeNull());
    expect(saved().comparison).toBeNull();
    // A project already on screen hears about it instead.
    expect(heard).toHaveBeenCalledWith({
      workspaceId: workspace.id,
      tab: "tasks",
    });
    off();
  });

  it("restores the saved research item on a relaunch", async () => {
    render(<WorkspacePage entryRequest={0} entryTarget={target} />);
    await screen.findByRole("region", { name: "Project working area" });
    await act(async () => {});
    expect(saved().object).toEqual(object);
  });
});

it("switches to Overview even when the next project last showed only chat", async () => {
  const next = { ...workspace, id: "trade", name: "Trade" };
  mocks.listWorkspaces.mockResolvedValue({ workspaces: [workspace, next] });
  mocks.listSessions.mockResolvedValue({ sessions: [] });
  localStorage.setItem("pipeline.workspace.workspaceId", workspace.id);
  localStorage.setItem("pipeline.workspace.view.trade", "assistant");
  localStorage.setItem(
    "pipeline.desk.trade",
    JSON.stringify({
      tab: "files",
      object: { kind: "source", id: "s", revision: "r" },
    }),
  );
  render(<WorkspacePage />, { wrapper: RailHost });
  const sidebar = await screen.findByLabelText("Sidebar");
  fireEvent.click(
    await within(sidebar).findByRole("button", {
      name: "Switch project: Monetary policy",
    }),
  );
  fireEvent.click(screen.getByRole("menuitemradio", { name: "Trade" }));
  await within(sidebar).findByRole("button", { name: "Switch project: Trade" });
  expect(
    within(sidebar).getByRole("button", { name: "Overview" }),
  ).toHaveAttribute("aria-current", "page");
  expect(
    await screen.findByRole("region", { name: "Project working area" }),
  ).toBeVisible();
  expect(
    JSON.parse(localStorage.getItem("pipeline.desk.trade")!).object,
  ).toBeNull();
  act(() =>
    appEvents.emit("projects-changed", {
      updated: { ...next, name: "Trade flows", revision: 2 },
    }),
  );
  expect(
    screen.getAllByRole("button", { name: "Switch project: Trade flows" }),
  ).toHaveLength(2);
});

it("streams a reply without rendering the project pane again", async () => {
  localStorage.setItem("pipeline.workspace.workspaceId", workspace.id);
  localStorage.setItem("pipeline.workspace.sessionId", "conversation");
  localStorage.setItem(`pipeline.workspace.view.${workspace.id}`, "assistant");
  render(<WorkspacePage />, { wrapper: RailHost });
  await screen.findByRole("heading", { name: "Policy discussion" });
  await act(async () => {});
  const handler = vi
    .mocked(listen)
    .mock.calls.filter(([name]) => name === "workbench:event")
    .at(-1)?.[1] as (event: { payload: Record<string, unknown> }) => void;
  const renders = mocks.surfaceRender.mock.calls.length;
  expect(renders).toBeGreaterThan(0);
  for (const delta of ["Streamed ", "reply ", "text"]) {
    await act(async () => {
      handler({
        payload: {
          kind: "agentMessageDelta",
          epoch: 1,
          threadId: "thread",
          turnId: "turn",
          itemId: "item",
          delta,
        },
      });
    });
    await act(() => new Promise((done) => setTimeout(done, 80)));
  }
  await screen.findByText(/Streamed reply text/);
  expect(mocks.surfaceRender).toHaveBeenCalledTimes(renders);
});

it("types in the composer without rendering the project pane again", async () => {
  localStorage.setItem("pipeline.workspace.workspaceId", workspace.id);
  localStorage.setItem("pipeline.workspace.sessionId", "conversation");
  localStorage.setItem(`pipeline.workspace.view.${workspace.id}`, "assistant");
  render(<WorkspacePage />, { wrapper: RailHost });
  await screen.findByRole("heading", { name: "Policy discussion" });
  await act(async () => {});
  const composer = screen.getAllByRole("textbox").at(-1)!;
  const renders = mocks.surfaceRender.mock.calls.length;
  expect(renders).toBeGreaterThan(0);
  for (const value of ["W", "Wh", "Why"]) {
    fireEvent.change(composer, { target: { value } });
    await act(async () => {});
  }
  expect(composer).toHaveValue("Why");
  expect(mocks.surfaceRender).toHaveBeenCalledTimes(renders);
});

it("types in the composer without drawing the project's Conversations list again", async () => {
  localStorage.setItem("pipeline.workspace.workspaceId", workspace.id);
  localStorage.setItem("pipeline.workspace.sessionId", "conversation");
  render(
    <WorkspacePage
      entryRequest={1}
      entryTarget={{
        page: "workspace",
        projectId: workspace.id,
        surface: "project",
        destination: "conversations",
      }}
    />,
    { wrapper: RailHost },
  );
  await screen.findByRole("region", { name: "Project working area" });
  await act(async () => {});
  await waitFor(() => expect(mocks.chatList.mock.lastCall?.[0]).toBeTruthy());
  // The assistant pane stays mounted beside the project, out of view here.
  const composer = screen.getByRole("textbox", {
    name: "Message",
    hidden: true,
  });
  const lists = mocks.chatList.mock.calls.length;
  for (const value of ["W", "Wh", "Why"]) {
    fireEvent.change(composer, { target: { value } });
    await act(async () => {});
  }
  expect(composer).toHaveValue("Why");
  expect(mocks.chatList).toHaveBeenCalledTimes(lists);
});

it("marks a deleted project opened from a link and keeps sending off until it is restored", async () => {
  const deleted = { ...workspace, archivedAt: "2026-12-16T09:00:00Z" };
  mocks.listWorkspaces.mockResolvedValue({ workspaces: [deleted] });
  snapshot.session.draft = "Next step";
  const updateWorkspace = vi.fn().mockResolvedValue({
    record: { ...workspace, archivedAt: null, revision: 2 },
  });
  Object.assign(mocks, { updateWorkspace });
  localStorage.setItem(`pipeline.workspace.view.${workspace.id}`, "assistant");
  render(
    <WorkspacePage
      entryRequest={1}
      entryTarget={{
        page: "workspace",
        projectId: workspace.id,
        sessionId: "conversation",
        surface: "chat",
      }}
    />,
    { wrapper: RailHost },
  );
  await screen.findByRole("heading", { name: "Policy discussion" });
  expect(
    await screen.findByText(
      "This project is deleted. Restore it to continue its conversations.",
    ),
  ).toBeVisible();
  expect(screen.getByRole("button", { name: "Send" })).toBeDisabled();

  fireEvent.click(screen.getByRole("button", { name: "Restore" }));
  await waitFor(() =>
    expect(
      screen.queryByText(/This project is deleted/),
    ).not.toBeInTheDocument(),
  );
  expect(updateWorkspace).toHaveBeenCalledWith(
    expect.objectContaining({ workspaceId: workspace.id, archived: false }),
  );
  expect(screen.getByRole("button", { name: "Send" })).toBeEnabled();
});
