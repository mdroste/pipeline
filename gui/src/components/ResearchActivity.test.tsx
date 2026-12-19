import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  within,
} from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import ResearchActivity from "./ResearchActivity";
const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  list: vi.fn(),
  stop: vi.fn(),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.invoke }));
vi.mock("../lib/automationClient", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../lib/automationClient")>()),
  automationClient: { list: mocks.list },
}));
const navigate = vi.hoisted(() => vi.fn());
vi.mock("../lib/router", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../lib/router")>();
  return { ...actual, router: { ...actual.router, navigate } };
});
vi.mock("../lib/workbench/runtimeClient", () => ({
  runtimeClient: { interruptTurn: mocks.stop },
}));
afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});
it("titles the Activity destination with the standard page header", async () => {
  mocks.list.mockResolvedValue([]);
  mocks.invoke.mockImplementation(async (command) =>
    command === "list_runs"
      ? []
      : { turns: [], jobs: [], pendingRequests: [], researchAttention: 0 },
  );
  render(
    <ResearchActivity
      onSession={vi.fn()}
      onProject={vi.fn()}
      onTasks={vi.fn()}
      onReview={vi.fn()}
    />,
  );
  expect(
    screen.getByRole("heading", { level: 1, name: "Activity" }),
  ).toBeInTheDocument();
  expect(await screen.findByText("No activity yet.")).toBeInTheDocument();
});
it("keeps other runtime owners visible when one adapter fails and targets exact owners", async () => {
  mocks.list.mockRejectedValue(new Error("Automation store unavailable"));
  mocks.invoke.mockImplementation(async (command) =>
    command === "list_runs"
      ? [
          {
            run_id: "review-old",
            title: "Interrupted review",
            status: "interrupted",
          },
        ]
      : {
          turns: [
            {
              sessionId: "session",
              title: "Working conversation",
              threadId: "thread",
              turnId: "turn",
              state: "running",
            },
          ],
          jobs: [],
          pendingRequests: [],
          researchAttention: 0,
        },
  );
  mocks.stop.mockResolvedValue(undefined);
  const props = {
    onSession: vi.fn(),
    onProject: vi.fn(),
    onTasks: vi.fn(),
    onReview: vi.fn(),
  };
  render(<ResearchActivity {...props} />);
  expect(await screen.findByText("Working conversation")).toBeVisible();
  expect(screen.getByRole("alert")).toHaveTextContent(
    "Couldn’t load automations. Automation store unavailable",
  );
  fireEvent.click(
    screen.getByRole("button", { name: "Open Interrupted review" }),
  );
  expect(props.onReview).toHaveBeenCalledWith("review-old");
  fireEvent.click(
    screen.getByRole("button", { name: "Open Working conversation" }),
  );
  expect(props.onSession).toHaveBeenCalledWith("session");
  fireEvent.click(
    screen.getByRole("button", { name: "Actions for Working conversation" }),
  );
  fireEvent.click(screen.getByRole("menuitem", { name: "Stop response" }));
  expect(mocks.stop).toHaveBeenCalledWith("thread", "turn");
});

it("keeps initial loading distinct from empty and separates paused, running and blocked work", async () => {
  let resolve!: (value: unknown) => void;
  mocks.list.mockReturnValue(
    new Promise((done) => {
      resolve = done;
    }),
  );
  mocks.invoke.mockImplementation(async (command) =>
    command === "list_runs"
      ? []
      : command === "workbench_list_workspaces"
        ? { workspaces: [] }
        : { turns: [], jobs: [], pendingRequests: [], researchAttention: 0 },
  );
  render(
    <ResearchActivity
      onSession={vi.fn()}
      onProject={vi.fn()}
      onTasks={vi.fn()}
      onReview={vi.fn()}
    />,
  );
  expect(
    screen.getByRole("status", { name: "Loading activity…" }),
  ).toBeVisible();
  expect(screen.queryByText("No activity yet.")).toBeNull();
  await act(async () =>
    resolve([
      { kind: "task", id: "a", name: "Waiting task", state: "paused" },
      { kind: "task", id: "b", name: "Active task", state: "running" },
      {
        kind: "task",
        id: "c",
        name: "Blocked task",
        state: "attention",
        reason: "Approve access",
      },
    ]),
  );
  expect(
    screen.queryByRole("status", { name: "Loading activity…" }),
  ).toBeNull();
  expect(
    within(screen.getByRole("region", { name: "Waiting or paused" })).getByText(
      "Waiting task",
    ),
  ).toBeVisible();
  expect(
    within(screen.getByRole("region", { name: "Running" })).getByText(
      "Active task",
    ),
  ).toBeVisible();
  expect(
    within(screen.getByRole("region", { name: "Needs attention" })).getByText(
      "Approve access",
    ),
  ).toBeVisible();
});
it("offers retry without treating a failed source as empty", async () => {
  mocks.list.mockRejectedValueOnce(new Error("Offline")).mockResolvedValue([]);
  mocks.invoke.mockImplementation(async (command) =>
    command === "list_runs"
      ? []
      : command === "workbench_list_workspaces"
        ? { workspaces: [] }
        : { turns: [], jobs: [], pendingRequests: [], researchAttention: 0 },
  );
  render(
    <ResearchActivity
      onSession={vi.fn()}
      onProject={vi.fn()}
      onTasks={vi.fn()}
      onReview={vi.fn()}
    />,
  );
  expect(await screen.findByRole("alert")).toHaveTextContent("Offline");
  expect(screen.queryByText("No activity yet.")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Retry" }));
  expect(await screen.findByText("No activity yet.")).toBeVisible();
  expect(screen.queryByRole("alert")).toBeNull();
});

it("asks about an unknown job outcome by name and lets the researcher dismiss it", async () => {
  mocks.list.mockResolvedValue([]);
  let jobs = [
    {
      id: "exec-1",
      workspaceId: "ws",
      title: "Main tables",
      adapter: "stata",
      state: "outcome_unknown",
      owner: "detached",
    },
  ];
  mocks.invoke.mockImplementation(async (command, args) => {
    if (command === "list_runs") return [];
    if (command === "workbench_list_workspaces")
      return { workspaces: [{ id: "ws", name: "Labor paper" }] };
    if (command === "workbench_dismiss_job") {
      expect(args).toEqual({ workspaceId: "ws", executionId: "exec-1" });
      jobs = [];
      return {};
    }
    return { turns: [], jobs, pendingRequests: [], researchAttention: 0 };
  });
  render(
    <ResearchActivity
      onSession={vi.fn()}
      onProject={vi.fn()}
      onTasks={vi.fn()}
      onReview={vi.fn()}
    />,
  );
  const attention = await screen.findByRole("region", {
    name: "Needs attention",
  });
  expect(within(attention).getByText("Main tables")).toBeVisible();
  expect(within(attention).getByText(/Local job · Labor paper/)).toBeVisible();
  expect(within(attention).getByText(/its result is unknown/)).toBeVisible();
  fireEvent.click(
    screen.getByRole("button", { name: "Actions for Main tables" }),
  );
  fireEvent.click(screen.getByRole("menuitem", { name: "Dismiss" }));
  expect(await screen.findByText("No activity yet.")).toBeVisible();
});

it("shows what a pending approval asks in words, never as raw data", async () => {
  mocks.list.mockResolvedValue([]);
  mocks.invoke.mockImplementation(async (command) =>
    command === "list_runs"
      ? []
      : command === "workbench_list_workspaces"
        ? { workspaces: [] }
        : {
            turns: [
              {
                sessionId: "session",
                title: "Cleaning data",
                threadId: "thread",
                turnId: "turn",
                state: "running",
              },
            ],
            jobs: [],
            pendingRequests: [
              {
                kind: "serverRequest",
                epoch: 1,
                requestId: 7,
                method: "item/commandExecution/requestApproval",
                params: { threadId: "thread", turnId: "turn" },
                details: {
                  type: "command",
                  reason: "Install the survey package",
                  command: "pip install survey",
                  cwd: "/study",
                  network: null,
                  extraPermissions: null,
                  suggestedRule: [],
                  suggestedNetworkRules: [],
                  grantRoot: null,
                  unknownGrant: false,
                  allowOffered: true,
                  declineDecision: "decline",
                },
              },
            ],
            researchAttention: 0,
          },
  );
  render(
    <ResearchActivity
      onSession={vi.fn()}
      onProject={vi.fn()}
      onTasks={vi.fn()}
      onReview={vi.fn()}
    />,
  );
  const attention = await screen.findByRole("region", {
    name: "Needs attention",
  });
  expect(within(attention).getByText("Run a command?")).toBeInTheDocument();
  expect(within(attention).getByText("pip install survey")).toBeInTheDocument();
  expect(
    within(attention).getByText("Install the survey package"),
  ).toBeInTheDocument();
  expect(attention).not.toHaveTextContent("threadId");
  expect(attention.textContent).not.toMatch(/[{}]/);
});

it("lists investigations and discoveries as rows and opens each where it lives", async () => {
  mocks.list.mockResolvedValue([
    {
      kind: "research",
      id: "inv-1",
      name: "Wage elasticity",
      state: "awaitingApproval",
      reason: null,
      updatedAt: 1_765_000_000,
      dueAt: null,
      projectName: "Labor paper",
    },
    {
      kind: "discovery",
      id: "disc-1",
      name: "New directions",
      state: "running",
      reason: null,
      updatedAt: 1_765_000_000,
      dueAt: null,
    },
    {
      kind: "task",
      id: "task-1",
      name: "Weekly review",
      state: "scheduled",
      reason: null,
      updatedAt: 1_765_000_000,
      dueAt: null,
      template: "review",
    },
  ]);
  mocks.invoke.mockImplementation(async (command) =>
    command === "list_runs"
      ? []
      : command === "workbench_list_workspaces"
        ? { workspaces: [] }
        : { turns: [], jobs: [], pendingRequests: [], researchAttention: 2 },
  );
  const onTasks = vi.fn();
  render(
    <ResearchActivity
      onSession={vi.fn()}
      onProject={vi.fn()}
      onTasks={onTasks}
      onReview={vi.fn()}
    />,
  );
  expect(mocks.list).toHaveBeenCalledWith("active");
  const attention = await screen.findByRole("region", {
    name: "Needs attention",
  });
  expect(within(attention).getByText("Wage elasticity")).toBeVisible();
  expect(
    within(attention).getByText(/Automation · Investigation · Labor paper/),
  ).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Open Wage elasticity" }));
  expect(navigate).toHaveBeenCalledWith({
    page: "tasks",
    investigationId: "inv-1",
  });
  fireEvent.click(screen.getByRole("button", { name: "Open New directions" }));
  expect(navigate).toHaveBeenCalledWith({
    page: "tasks",
    discoveryId: "disc-1",
  });
  fireEvent.click(screen.getByRole("button", { name: "Open Weekly review" }));
  expect(onTasks).toHaveBeenCalledWith("task-1");

  // The research attention count leads somewhere.
  expect(screen.getByText("2 research items need attention.")).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Open Automations" }));
  expect(navigate).toHaveBeenCalledWith({ page: "tasks" });
});
