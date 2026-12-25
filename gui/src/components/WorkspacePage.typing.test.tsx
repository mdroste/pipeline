import { fireEvent, render, screen } from "@testing-library/react";
import { Profiler, type ComponentType } from "react";
import { beforeEach, expect, it, vi } from "vitest";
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
  listSessions: vi.fn(),
  conversationSnapshot: vi.fn(),
  sessionSnapshot: vi.fn(),
  reconcileSession: vi.fn(),
  updateSession: vi.fn(),
  /** Renders of each part. */
  renders: new Map<string, number>(),
}));
/** Counts a part's renders without changing what it draws. */
const counted = vi.hoisted(
  () => (id: string, load: () => Promise<{ default: unknown }>) => async () => {
    const original = await load();
    const Part = original.default as ComponentType<Record<string, unknown>>;
    return {
      ...original,
      default: (props: Record<string, unknown>) => (
        <Profiler
          id={id}
          onRender={(name) =>
            mocks.renders.set(name, (mocks.renders.get(name) ?? 0) + 1)
          }
        >
          <Part {...props} />
        </Profiler>
      ),
    };
  },
);
// The header is drawn with the page and the reading area holds the messages,
// so each stands for the part of the page around it.
vi.mock("./workspace/ConversationHeader", (original) =>
  counted("page", original as never)(),
);
vi.mock("./workspace/ConversationReadingArea", (original) =>
  counted("transcript", original as never)(),
);
vi.mock("./workspace/WorkspaceComposerToolbar", (original) =>
  counted("model choice", original as never)(),
);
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

const item = (index: number): TranscriptItem => ({
  id: `message-${index}`,
  providerItemId: `message-${index}`,
  turnId: null,
  itemKind: index % 2 ? "agentMessage" : "userMessage",
  payload: { text: `Message ${index}`, runtime: "claude" },
  isFinal: true,
  createdAt: "2026-03-01T09:00:00Z",
  updatedAt: "2026-03-01",
});
let snapshot: ConversationSnapshot;
beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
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
    items: Array.from({ length: 40 }, (_, index) => item(index)),
  };
  mocks.listWorkspaces.mockResolvedValue({ workspaces: [] });
  mocks.pendingRequests.mockResolvedValue([]);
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
});

it("draws only the message box again for each key typed", async () => {
  render(<WorkspacePage />);
  await screen.findByText("Message 39");
  const field = screen.getByLabelText<HTMLTextAreaElement>("Message");
  expect(field.readOnly).toBe(false);
  expect([...mocks.renders.keys()].sort()).toEqual([
    "model choice",
    "page",
    "transcript",
  ]);
  mocks.renders.clear();
  const text = "How large is the effect";
  for (let length = 1; length <= text.length; length += 1)
    fireEvent.change(field, { target: { value: text.slice(0, length) } });
  expect(field).toHaveValue(text);
  expect([...mocks.renders]).toEqual([]);
});
