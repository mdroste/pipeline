// Leaving the project page with text typed into one of its own views, through
// the app's router and through the project's own sidebar.
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import {
  useAppNavigation,
  useAppRouteCommits,
  type AppNavigation,
} from "../hooks/app/useAppNavigation";
import { router, type AppRoute } from "../lib/router";
import { createWorkspacePageFixture } from "../test/workspacePageFixture";
import type {
  ConversationSnapshot,
  WorkbenchSession,
  Workspace,
} from "../lib/workbench/sessionTypes";
import WorkspacePage from "./WorkspacePage";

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
  createSession: vi.fn(),
  reconcileSession: vi.fn(),
  updateSession: vi.fn(),
  listPapers: vi.fn(),
  confirmDialog: vi.fn(),
}));
vi.mock("./DialogService", async (original) => ({
  ...(await original<typeof import("./DialogService")>()),
  confirmDialog: mocks.confirmDialog,
}));
// A project view with text that only its own Save button would keep.
vi.mock("./WorkspaceProjectSurface", async () => {
  const { useState } = await import("react");
  const { useUnsavedText } = await import("../lib/unsavedText");
  return {
    default: function Surface({ workspaceId }: { workspaceId: string }) {
      const [text, setText] = useState("");
      useUnsavedText("referee response", text !== "");
      return (
        <textarea
          aria-label={`Draft response in ${workspaceId}`}
          value={text}
          onChange={(event) => setText(event.target.value)}
        />
      );
    },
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

const project = (id: string, name: string) =>
  ({ id, name, root: `/${id}`, revision: 1 }) as Workspace;
const trade = project("trade", "Trade");
const wages = project("wages", "Wages");
const fixture = createWorkspacePageFixture(mocks);
const { RailHost } = fixture;
/** `listed` is in the open project's list; the others are only looked up. */
const conversations: Record<string, WorkbenchSession> = Object.fromEntries(
  (
    [
      ["listed", "trade"],
      ["archived", "trade"],
      ["elsewhere", "wages"],
      ["unfiled", null],
    ] as const
  ).map(([id, workspaceId]) => [
    id,
    fixture.session({ id, title: `About ${id}`, workspaceId }),
  ]),
);
const snapshotOf = (id: string): ConversationSnapshot =>
  fixture.snapshot({ session: conversations[id] });

let navigation: AppNavigation;
function Shell() {
  navigation = useAppNavigation();
  useAppRouteCommits(navigation, async () => null, vi.fn());
  const { target, request, surface } = navigation.workspaceEntry;
  return navigation.page === "workspace" ? (
    <WorkspacePage
      onSaveHandlerChange={navigation.registerWorkspaceSave}
      entryTarget={target}
      entryRequest={request}
      entrySurface={surface}
    />
  ) : (
    <p>{navigation.page} page</p>
  );
}

beforeEach(() => {
  fixture.reset(() => snapshotOf("listed"));
  mocks.confirmDialog.mockReset();
  mocks.modelCatalog.mockResolvedValue({ models: [] });
  mocks.listWorkspaces.mockResolvedValue({ workspaces: [trade, wages] });
  mocks.listSessions.mockImplementation(async (workspace: string | null) => ({
    sessions: workspace === "trade" ? [conversations.listed] : [],
  }));
  const snapshot = async (id: string) => snapshotOf(id);
  mocks.conversationSnapshot.mockImplementation(snapshot);
  mocks.sessionSnapshot.mockImplementation(snapshot);
  HTMLElement.prototype.scrollIntoView = vi.fn();
});

const draft = () => screen.queryByLabelText("Draft response in trade");
/** Opens Trade and types a response that is not saved. */
async function write() {
  router.init({ page: "home" });
  render(<Shell />, { wrapper: RailHost });
  await go({ page: "workspace", projectId: "trade", surface: "project" });
  const field = await screen.findByLabelText("Draft response in trade");
  fireEvent.change(field, { target: { value: "We thank the referee" } });
}
/** Whether the router opened the route. */
const go = async (route: AppRoute) => {
  let opened = false;
  await act(async () => {
    opened = await router.navigate(route);
  });
  return opened;
};
const asked = () => mocks.confirmDialog.mock.calls.length;

it("asks before another page closes the project, and stays when declined", async () => {
  await write();
  mocks.confirmDialog.mockResolvedValueOnce(false);
  expect(await go({ page: "home" })).toBe(false);
  expect(mocks.confirmDialog).toHaveBeenCalledExactlyOnceWith(
    "Your changes to this referee response haven't been saved and will be lost.",
    expect.objectContaining({ title: "Discard unsaved changes?" }),
  );
  expect(router.route.page).toBe("workspace");
  expect(draft()).toHaveValue("We thank the referee");

  mocks.confirmDialog.mockResolvedValueOnce(true);
  expect(await go({ page: "home" })).toBe(true);
  expect(screen.getByText("home page")).toBeVisible();
  // The text went with its view, so nothing is asked about it later.
  expect(await go({ page: "settings" })).toBe(true);
  expect(asked()).toBe(2);
});

it.each<[string, AppRoute]>([
  [
    "another section",
    {
      page: "workspace",
      projectId: "trade",
      surface: "project",
      destination: "memory",
    },
  ],
  ["the project as it was left", { page: "workspace", surface: "project" }],
  [
    "a conversation in its list",
    { page: "workspace", sessionId: "listed", surface: "chat" },
  ],
  [
    "a conversation its list leaves out",
    { page: "workspace", sessionId: "archived", surface: "chat" },
  ],
])("keeps the text and asks nothing for %s", async (_place, route) => {
  await write();
  expect(await go(route)).toBe(true);
  await act(async () => {});
  expect(asked()).toBe(0);
  expect(draft()).toHaveValue("We thank the referee");
});

it.each<[string, AppRoute]>([
  [
    "another project",
    { page: "workspace", projectId: "wages", surface: "project" },
  ],
  [
    "a conversation in another project",
    { page: "workspace", sessionId: "elsewhere", surface: "chat" },
  ],
  [
    "a conversation outside any project",
    { page: "workspace", sessionId: "unfiled", surface: "chat" },
  ],
])("asks before opening %s", async (_place, route) => {
  await write();
  mocks.confirmDialog.mockResolvedValueOnce(false);
  expect(await go(route)).toBe(false);
  await act(async () => {});
  expect(draft()).toHaveValue("We thank the referee");

  mocks.confirmDialog.mockResolvedValueOnce(true);
  expect(await go(route)).toBe(true);
  await waitFor(() => expect(draft()).toBeNull());
  expect(asked()).toBe(2);
});

it("creates no conversation outside the project when declined", async () => {
  await write();
  mocks.confirmDialog.mockResolvedValueOnce(false);
  await act(() => navigation.startConversation());
  expect(asked()).toBe(1);
  expect(mocks.createSession).not.toHaveBeenCalled();
  expect(draft()).toHaveValue("We thank the referee");
});

it("asks before the sidebar switches to another project", async () => {
  await write();
  const sidebar = within(screen.getByLabelText("Sidebar"));
  const choose = async (from: string, to: string) => {
    fireEvent.click(
      await sidebar.findByRole("button", { name: `Switch project: ${from}` }),
    );
    await act(async () =>
      fireEvent.click(screen.getByRole("menuitemradio", { name: to })),
    );
  };
  mocks.confirmDialog.mockResolvedValueOnce(false);
  await choose("Trade", "Wages");
  expect(asked()).toBe(1);
  expect(draft()).toHaveValue("We thank the referee");

  mocks.confirmDialog.mockResolvedValueOnce(true);
  await choose("Trade", "Wages");
  expect(
    await screen.findByLabelText("Draft response in wages"),
  ).toBeInTheDocument();
  expect(draft()).toBeNull();
  // Nothing is unsaved any more.
  await choose("Wages", "Trade");
  expect(asked()).toBe(2);
});
