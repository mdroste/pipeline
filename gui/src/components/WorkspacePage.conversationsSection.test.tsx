// A project's Conversations section: the page hands the project pane its
// conversation list. The setup matches WorkspacePage.projectPane.test.tsx.

import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import type { ReactNode } from "react";
import { beforeEach, expect, it, vi } from "vitest";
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
  index: vi.fn(),
}));
// The real surface renders the outlet in its Conversations view.
vi.mock("./WorkspaceProjectSurface", async () => {
  const { memo } = await import("react");
  const { ProjectChatsOutlet } = await import("./WorkspaceChatList");
  return {
    default: memo(function Surface() {
      return (
        <section aria-label="Project working area">
          <ProjectChatsOutlet fallback={<p>No list</p>} />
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
const session = (
  id: string,
  title: string,
  started: boolean,
): WorkbenchSession => ({
  id,
  title,
  workspaceId: workspace.id,
  paperId: null,
  presetId: null,
  overrides: {},
  draft: "",
  revision: 1,
  archivedAt: null,
  createdAt: "now",
  updatedAt: "2026-12-01T10:00:00Z",
  started,
});
const snapshotOf = (record: WorkbenchSession): ConversationSnapshot => ({
  workspace,
  sequence: 1,
  turns: [],
  items: [],
  session: record,
  activeBinding: null,
});
const sessions = [
  session("conversation", "Policy discussion", true),
  session("blank", "Opened and never used", false),
  session("notes", "Identification notes", true),
];

beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  mocks.listWorkspaces.mockResolvedValue({ workspaces: [workspace] });
  mocks.pendingRequests.mockResolvedValue([]);
  mocks.modelCatalog.mockResolvedValue({ models: [] });
  mocks.connectCodex.mockResolvedValue({});
  mocks.accountState.mockResolvedValue({ status: "signedOut" });
  mocks.listSessions.mockResolvedValue({ sessions });
  mocks.conversationSnapshot.mockImplementation(async (id: string) =>
    snapshotOf(sessions.find((s) => s.id === id)!),
  );
  mocks.sessionSnapshot.mockImplementation(async (id: string) =>
    snapshotOf(sessions.find((s) => s.id === id)!),
  );
  mocks.reconcileSession.mockResolvedValue(false);
  mocks.index.mockResolvedValue({ items: [], nextCursor: null });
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

it("lists the project's used conversations in its Conversations section and opens one", async () => {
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
  const pane = await screen.findByRole("region", {
    name: "Project working area",
  });
  const list = await within(pane).findByRole("region", {
    name: "Conversations",
  });
  await within(list).findByText("Identification notes");
  expect(within(list).getByText("Policy discussion")).toBeVisible();
  // Opened and never used, so it stays out of the list.
  expect(within(list).queryByText("Opened and never used")).toBeNull();

  // The sidebar lists the used conversations below the sections, and its
  // Show all marks the list as the current place.
  const sidebar = screen.getByLabelText("Sidebar");
  const recent = within(sidebar).getByRole("navigation", {
    name: "Conversations",
  });
  await within(recent).findByRole("button", { name: "Identification notes" });
  expect(
    within(recent).queryByRole("button", { name: "Opened and never used" }),
  ).toBeNull();
  expect(
    within(recent).getByRole("button", { name: /^Show all/ }),
  ).toHaveAttribute("aria-current", "page");
  expect(
    within(sidebar).queryByRole("button", { name: "Conversations" }),
  ).toBeNull();

  fireEvent.click(within(list).getByText("Identification notes"));
  await waitFor(() =>
    expect(mocks.conversationSnapshot).toHaveBeenCalledWith("notes"),
  );
});

it("leaves the list out while another project section is open", async () => {
  render(
    <WorkspacePage
      entryRequest={1}
      entryTarget={{
        page: "workspace",
        projectId: workspace.id,
        surface: "project",
        destination: "files",
      }}
    />,
    { wrapper: RailHost },
  );
  const pane = await screen.findByRole("region", {
    name: "Project working area",
  });
  await within(pane).findByText("No list");
});
