import type { ActiveTurn } from "../lib/workbench/runtimeTypes";

export const conversation = (id: string, draft = "", binding = true) => ({
  workspace: null,
  session: {
    id,
    title: `Conversation ${id}`,
    workspaceId: null,
    paperId: null,
    presetId: null,
    overrides: {},
    draft,
    revision: 1,
    archivedAt: null,
    createdAt: "now",
    updatedAt: "now",
  },
  sequence: 1,
  activeBinding: binding
    ? { id: `binding-${id}`, providerThreadId: `thread-${id}` }
    : null,
  turns: [],
  items: [],
});
export const hostTurn = (overrides: Partial<ActiveTurn> = {}): ActiveTurn => ({
  sessionId: "A",
  title: "Conversation A",
  threadId: "thread-A",
  turnId: "turn-1",
  epoch: 1,
  setup: false,
  runtime: "codex",
  automated: false,
  composer: true,
  ...overrides,
});
