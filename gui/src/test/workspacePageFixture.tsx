// What every test of the conversation page starts from: one conversation, the
// nine client calls the page makes on opening, and the sidebar it draws into.
// Each test file keeps its own `vi.mock` lines, which Vitest hoists per file.
import type { ReactNode } from "react";
import { vi, type Mock } from "vitest";
import {
  NavRailSlotProvider,
  useNavRailSlot,
} from "../components/nav-rail/navRailSlot";
import type {
  ConversationSnapshot,
  WorkbenchSession,
} from "../lib/workbench/sessionTypes";

export interface WorkspacePageMocks {
  listWorkspaces: Mock;
  pendingRequests: Mock;
  connectCodex: Mock;
  accountState: Mock;
  listSessions: Mock;
  conversationSnapshot: Mock;
  sessionSnapshot: Mock;
  reconcileSession: Mock;
  updateSession: Mock;
}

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

export function createWorkspacePageFixture(mocks: WorkspacePageMocks) {
  const session = (
    overrides: Partial<WorkbenchSession> = {},
  ): WorkbenchSession => ({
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
    ...overrides,
  });
  const snapshot = (
    overrides: Partial<ConversationSnapshot> = {},
  ): ConversationSnapshot => ({
    workspace: null,
    session: session(),
    sequence: 1,
    activeBinding: null,
    turns: [],
    items: [],
    ...overrides,
  });

  /** Clears the mocks' calls and the stored layout, then answers every call the
   *  page makes on opening with what `current` returns at that moment. A test
   *  that needs another answer sets it afterwards. */
  const reset = (current: () => Pick<ConversationSnapshot, "session">) => {
    vi.clearAllMocks();
    localStorage.clear();
    mocks.listWorkspaces.mockResolvedValue({ workspaces: [] });
    mocks.pendingRequests.mockResolvedValue([]);
    mocks.connectCodex.mockResolvedValue({});
    mocks.accountState.mockResolvedValue({ status: "signedOut" });
    mocks.listSessions.mockImplementation(async () => ({
      sessions: [current().session],
    }));
    mocks.conversationSnapshot.mockImplementation(async () => current());
    mocks.sessionSnapshot.mockImplementation(async () => current());
    mocks.reconcileSession.mockResolvedValue(false);
    mocks.updateSession.mockImplementation(async () => ({
      record: current().session,
      sequence: 2,
    }));
  };
  return { session, snapshot, reset, RailHost };
}
