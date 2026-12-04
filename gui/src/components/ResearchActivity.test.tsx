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
vi.mock("../lib/taskClient", () => ({ taskClient: { list: mocks.list } }));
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
      asPage
      onClose={vi.fn()}
      onSession={vi.fn()}
      onProject={vi.fn()}
      onTasks={vi.fn()}
      onReview={vi.fn()}
    />,
  );
  expect(
    screen.getByRole("heading", { level: 1, name: "All activity" }),
  ).toBeInTheDocument();
  expect(await screen.findByText("No activity yet.")).toBeInTheDocument();
});
it("keeps other runtime owners visible when one adapter fails and targets exact owners", async () => {
  mocks.list.mockRejectedValue(new Error("Task adapter unavailable"));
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
    onClose: vi.fn(),
    onSession: vi.fn(),
    onProject: vi.fn(),
    onTasks: vi.fn(),
    onReview: vi.fn(),
  };
  render(<ResearchActivity {...props} />);
  expect(await screen.findByText("Working conversation")).toBeVisible();
  expect(screen.getByRole("alert")).toHaveTextContent(
    "Task adapter unavailable",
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
  fireEvent.click(screen.getByRole("menuitem", { name: "Stop turn" }));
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
      asPage
      onClose={vi.fn()}
      onSession={vi.fn()}
      onProject={vi.fn()}
      onTasks={vi.fn()}
      onReview={vi.fn()}
    />,
  );
  expect(screen.getByText("Loading activity…")).toBeVisible();
  expect(screen.queryByText("No activity yet.")).toBeNull();
  await act(async () =>
    resolve([
      { id: "a", name: "Waiting task", state: "paused" },
      { id: "b", name: "Active task", state: "running" },
      {
        id: "c",
        name: "Blocked task",
        state: "attention",
        reason: "Approve access",
      },
    ]),
  );
  expect(screen.queryByText("Loading activity…")).toBeNull();
  expect(
    within(
      screen.getByRole("region", { name: "Scheduled / paused" }),
    ).getByText("Waiting task"),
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
      asPage
      onClose={vi.fn()}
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
