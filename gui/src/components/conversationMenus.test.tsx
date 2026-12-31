import { fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import type {
  WorkbenchSession,
  Workspace,
} from "../lib/workbench/sessionTypes";
import WorkspaceChatList from "./WorkspaceChatList";
import WorkspaceRailNavigation from "./WorkspaceRailNavigation";
import ConversationTabs from "./workspace/ConversationTabs";
import { ConversationMenuItems } from "./WorkspaceConversationActions";
import NavRail, { NAV_RAIL_WIDTH } from "./NavRail";

const index = vi.hoisted(() => vi.fn());

vi.mock("../lib/workbench/conversationClient", () => ({
  conversationClient: { index },
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn().mockResolvedValue(() => {}),
}));

const actions = {
  onRename: vi.fn(),
  onGenerateTitle: vi.fn(),
  onMove: vi.fn(),
  onArchive: vi.fn(),
  onDelete: vi.fn(),
};
beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  index.mockResolvedValue({ items: [], nextCursor: null });
});

const labels = () =>
  within(screen.getByRole("menu"))
    .getAllByRole("menuitem")
    .map((item) => item.querySelector("span > span")?.textContent);

const session = (id: string, title: string, workspaceId: string | null) =>
  ({ id, title, workspaceId, archivedAt: null }) as unknown as WorkbenchSession;

it("gives a project conversation row the same actions as its ⋯ menu, plus Open", () => {
  const open = vi.fn();
  render(
    <WorkspaceChatList
      sessions={[session("a", "Referee reply", "p")]}
      workspaceId="p"
      onSelectSession={open}
      conversationActions={() => actions}
    />,
  );
  fireEvent.click(
    screen.getByRole("button", {
      name: "Conversation actions for Referee reply",
    }),
  );
  const fromButton = labels();
  fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });

  const row = screen.getByText("Referee reply").closest("li")!;
  expect(fireEvent.contextMenu(row)).toBe(false);
  expect(labels()).toEqual(["Open", ...fromButton]);
  expect(fromButton).toEqual([
    "Files from automations…",
    "Copy title",
    "Rename…",
    "Generate title",
    "Move to project…",
    "Archive",
    "Delete…",
  ]);
  fireEvent.click(screen.getByRole("menuitem", { name: "Rename…" }));
  expect(actions.onRename).toHaveBeenCalledOnce();
  fireEvent.contextMenu(row);
  fireEvent.click(screen.getByRole("menuitem", { name: "Open" }));
  expect(open).toHaveBeenCalledWith("a");
});

it("exports a conversation from its row, one at a time", () => {
  const onExport = vi.fn();
  const list = (exporting: boolean) => (
    <WorkspaceChatList
      sessions={[session("a", "Referee reply", "p")]}
      workspaceId="p"
      onSelectSession={vi.fn()}
      conversationActions={() => ({ ...actions, onExport, exporting })}
    />
  );
  const page = render(list(false));
  fireEvent.contextMenu(screen.getByText("Referee reply"));
  fireEvent.click(screen.getByRole("menuitem", { name: "Export…" }));
  expect(onExport).toHaveBeenCalledOnce();
  page.rerender(list(true));
  fireEvent.contextMenu(screen.getByText("Referee reply"));
  expect(screen.getByRole("menuitem", { name: "Exporting…" })).toBeDisabled();
});

it("leaves the native menu alone while the list is busy", () => {
  render(
    <WorkspaceChatList
      sessions={[session("a", "Referee reply", "p")]}
      workspaceId="p"
      disabled
      onSelectSession={vi.fn()}
      conversationActions={() => actions}
    />,
  );
  fireEvent.contextMenu(screen.getByText("Referee reply").closest("li")!);
  expect(screen.queryByRole("menu")).toBeNull();
});

it("gives an unfiled conversation in the sidebar its menu, with its working files", () => {
  const reveal = vi.fn();
  render(
    <WorkspaceRailNavigation
      project={null}
      projects={[] as Workspace[]}
      destination={"overview" as never}
      sessions={[session("u", "Loose ideas", null)]}
      sessionId={null}
      chatOpen={false}
      background={null}
      disabled={false}
      onNavigate={vi.fn()}
      onSelectSession={vi.fn()}
      onCreateSession={vi.fn()}
      onSelectProject={vi.fn()}
      onNewProject={vi.fn()}
      conversationActions={() => ({ ...actions, onRevealFiles: reveal })}
    />,
  );
  fireEvent.contextMenu(screen.getByText("Loose ideas"));
  expect(labels()).toContain("Show working files in folder");
  fireEvent.click(screen.getByRole("menuitem", { name: "Delete…" }));
  expect(actions.onDelete).toHaveBeenCalledOnce();
});

it("lists a tab’s conversation actions after its tab actions", () => {
  render(
    <ConversationTabs
      tabs={[
        { id: "a", title: "First" },
        { id: "b", title: "Second" },
      ]}
      active="a"
      working={false}
      disabled={false}
      onSelect={vi.fn()}
      onClose={vi.fn()}
      onMove={vi.fn()}
      conversationItems={(id) => (
        <ConversationMenuItems
          session={session(id, id === "a" ? "First" : "Second", "p")}
          onShowAutomationFiles={vi.fn()}
          {...actions}
        />
      )}
    />,
  );
  fireEvent.contextMenu(screen.getByRole("tab", { name: /Second/ }));
  expect(labels()).toEqual([
    "Close",
    "Close others",
    "Move tab left",
    "Files from automations…",
    "Copy title",
    "Rename…",
    "Generate title",
    "Move to project…",
    "Archive",
    "Delete…",
  ]);
  fireEvent.click(screen.getByRole("menuitem", { name: "Generate title" }));
  expect(actions.onGenerateTitle).toHaveBeenCalledOnce();
});

it("keeps conversations out of the sidebar’s Projects section and only asks whether unfiled ones exist", async () => {
  const user = userEvent.setup();
  index.mockResolvedValue({
    items: [{ session: session("u", "Loose idea", null), projectName: null }],
    nextCursor: null,
  });
  render(
    <NavRail
      activePage="home"
      dependenciesReady
      dependenciesLoading={false}
      width={NAV_RAIL_WIDTH.default}
      onResize={vi.fn()}
      onNewRun={vi.fn()}
      onNavigate={vi.fn()}
      onDependencies={vi.fn()}
    />,
  );
  await user.click(screen.getByRole("button", { name: "Projects" }));
  const projects = screen.getByRole("group", { name: "Projects" });
  expect(
    await within(projects).findByRole("button", {
      name: "Unfiled conversations",
    }),
  ).toBeVisible();
  expect(within(projects).queryByText("Recent conversations")).toBeNull();
  expect(within(projects).queryByText("Loose idea")).toBeNull();
  // One row is enough to know; titles are never loaded here.
  expect(index).toHaveBeenCalledTimes(1);
  expect(index.mock.calls[0]).toEqual([
    false,
    true,
    "",
    false,
    null,
    undefined,
    1,
  ]);
});

it("gives a recent project in the sidebar the project’s actions", async () => {
  const user = userEvent.setup();
  const openProject = vi.fn();
  render(
    <NavRail
      activePage="home"
      dependenciesReady
      dependenciesLoading={false}
      width={NAV_RAIL_WIDTH.default}
      onResize={vi.fn()}
      onNewRun={vi.fn()}
      onNavigate={vi.fn()}
      onDependencies={vi.fn()}
      onOpenProject={openProject}
      recentProjects={[
        {
          id: "p",
          name: "Monetary policy",
          root: "/papers/monetary",
          missingRootAt: null,
          updatedAt: "2026-12-01",
        },
      ]}
    />,
  );
  await user.click(screen.getByRole("button", { name: "Projects" }));
  fireEvent.contextMenu(
    screen.getByRole("button", { name: "Monetary policy" }),
  );
  const items = labels();
  expect(items[0]).toBe("Open");
  expect(screen.getByRole("menuitem", { name: "Go to" })).toBeVisible();
  expect(items.slice(-4)).toEqual([
    "Pin",
    "Copy path",
    "Rename…",
    "Project settings",
  ]);
  fireEvent.click(screen.getByRole("menuitem", { name: "Open" }));
  expect(openProject).toHaveBeenCalledWith("p");
});
