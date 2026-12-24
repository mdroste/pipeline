/** The shared detail-pane order (Stop asks first, Results, Technical
 * details), Active's grouped rows, and the review screen's Edit setup. */
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import TasksPage from "../TasksPage";
import { taskResults } from "./Results";
import { template } from "../../lib/taskTemplates";
import { type TaskRun } from "../../lib/taskTypes";
const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  confirmDialog: vi.fn(),
  listeners: new Map<string, (event: { payload: unknown }) => void>(),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.invoke }));
vi.mock("../DialogService", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../DialogService")>()),
  confirmDialog: mocks.confirmDialog,
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(
    async (name: string, callback: (event: { payload: unknown }) => void) => {
      mocks.listeners.set(name, callback);
      return () => mocks.listeners.delete(name);
    },
  ),
}));
const run: TaskRun = {
  id: "test-run",
  revision: 0,
  name: "Follow-up",
  state: "draft",
  reason: null,
  createdAt: 10,
  updatedAt: 10,
  dueAt: 100,
  deadlineAt: 600,
  sessionId: "session",
  scheduleId: null,
  scope: {
    sessionId: "session",
    workspaceId: null,
    runtimeRoot: "/research/task",
    profiles: {},
    checks: {},
  },
  chain: template("prompt", "Continue the idea", ""),
  inputs: {},
  progress: { actions: 0, receipts: {}, outputs: {}, limitReached: false },
};
beforeEach(() => {
  mocks.invoke.mockReset();
  mocks.confirmDialog.mockReset();
  mocks.listeners.clear();
  localStorage.clear();
  mocks.invoke.mockImplementation(
    async (command: string, args: Record<string, unknown> = {}) => {
      switch (command) {
        case "task_storage_issues":
        case "automation_list":
        case "task_schedules":
        case "task_saved_chains":
        case "task_events":
        case "mission_list":
        case "mission_methods":
        case "discovery_list":
          return [];
        case "task_background":
          return false;
        case "list_profiles":
          return [{ id: "auto", name: "Automatic Paper Review" }];
        case "task_sessions":
          return [
            { id: "session", title: "Research idea", workspaceName: null },
          ];
        case "task_preview_times":
          return [];
        case "task_validate_chain":
          return JSON.parse(String(args.json));
        case "task_prepare":
        case "task_get":
          return run;
        case "task_control":
          return { ...run, state: "queued", revision: 1 };
        default:
          throw new Error(`Unexpected command ${command}`);
      }
    },
  );
});
const showing = (detail: TaskRun) => {
  mocks.invoke.mockImplementation(
    async (command: string, args: Record<string, unknown> = {}) => {
      switch (command) {
        case "task_get":
          return detail;
        case "task_input":
          return { ...detail, state: "queued", args };
        case "task_background":
          return false;
        default:
          return [];
      }
    },
  );
  render(<TasksPage initialTaskId={detail.id} />);
};

it("asks before Stop, names the automation, and stops only when confirmed", async () => {
  showing({ ...run, state: "running" });
  mocks.confirmDialog.mockResolvedValueOnce(false);
  fireEvent.click(await screen.findByRole("button", { name: "Stop" }));
  await waitFor(() =>
    expect(mocks.confirmDialog).toHaveBeenCalledWith(
      expect.stringContaining("can't be resumed"),
      expect.objectContaining({
        title: "Stop Follow-up?",
        confirmLabel: "Stop automation",
        destructive: true,
      }),
    ),
  );
  expect(mocks.invoke).not.toHaveBeenCalledWith(
    "task_control",
    expect.anything(),
  );
  mocks.confirmDialog.mockResolvedValueOnce(true);
  fireEvent.click(screen.getByRole("button", { name: "Stop" }));
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith(
      "task_control",
      expect.objectContaining({ action: "stop" }),
    ),
  );
});

it("groups Active by what each automation needs and shows when it last changed", async () => {
  const now = Math.floor(Date.now() / 1000);
  const row = (id: string, state: string, extra = {}) => ({
    kind: "task",
    id,
    name: `Automation ${id}`,
    state,
    reason: null,
    updatedAt: now - 120,
    dueAt: null,
    projectName: "Port Harlan",
    template: "followUp",
    ...extra,
  });
  const implementation = mocks.invoke.getMockImplementation()!;
  mocks.invoke.mockImplementation((command, args) =>
    command === "automation_list"
      ? Promise.resolve([
          row("a", "running"),
          row("b", "draft"),
          row("c", "attention", { reason: "Waiting for your answer" }),
          row("d", "queued", { dueAt: now + 3600 }),
        ])
      : implementation(command, args),
  );
  render(<TasksPage />);
  const needs = await screen.findByRole("group", { name: "Needs you · 1" });
  expect(needs).toHaveTextContent("Automation c");
  expect(needs).toHaveTextContent("Waiting for your answer");
  expect(screen.getByRole("group", { name: "Running · 1" })).toHaveTextContent(
    "Automation a",
  );
  const waiting = screen.getByRole("group", {
    name: "Waiting and scheduled · 1",
  });
  expect(waiting).toHaveTextContent(/Starts /);
  const ready = screen.getByRole("group", { name: "Ready to start · 1" });
  expect(ready).toHaveTextContent("Automation b");
  expect(ready).toHaveTextContent("2 min ago");
  // Rows never invent a reason.
  expect(screen.queryByText("Ready for the next step")).toBeNull();
  const order = screen
    .getAllByRole("group")
    .map((group) => group.getAttribute("aria-label"));
  expect(order).toEqual([
    "Needs you · 1",
    "Running · 1",
    "Waiting and scheduled · 1",
    "Ready to start · 1",
  ]);
});

it("lists the final paper once, first, with its one review", async () => {
  const paper = (hash: string) => ({
    kind: "artifact",
    filename: "paper.md",
    hash,
  });
  // Each step's address, as the engine writes it, and what it left.
  const done: [string, TaskRun["progress"]["outputs"][string]][] = [
    ["draft", { answer: "The draft" }],
    ["initialPaper", paper("one")],
    ["reviewCycle/0/review", { runId: "r1", reviewedArtifact: paper("one") }],
    ["reviewCycle/1/needsRevision/revise", { answer: "The second draft" }],
    ["reviewCycle/1/needsRevision/revisedPaper", paper("two")],
    ["reviewCycle/1/review", { runId: "r2", reviewedArtifact: paper("two") }],
    ["result", { result: { runId: "r2", reviewedArtifact: paper("two") } }],
  ];
  const finished: TaskRun = {
    ...run,
    state: "finished",
    scope: { ...run.scope, workspaceId: "project" },
    chain: template("review", "Study X", "auto", 3),
    progress: {
      ...run.progress,
      receipts: Object.fromEntries(
        done.map(([address, output], at) => [
          address,
          {
            sequence: at + 1,
            address,
            stepId: address.split("/").pop()!,
            label: address,
            state: "completed",
            operation: `operation-${at}`,
            startedAt: 10 + at,
            finishedAt: 11 + at,
            wakeAt: null,
            output,
            error: null,
          },
        ]),
      ),
    },
  };
  showing(finished);
  const results = await screen.findByRole("region", { name: "Results" });
  const rows = within(results).getAllByRole("listitem");
  expect(rows).toHaveLength(2);
  expect(rows[0]).toHaveTextContent("paper.md");
  expect(rows[1]).toHaveTextContent("Review · reviewCycle/1/review");
  fireEvent.click(within(rows[0]).getByRole("button", { name: "Save as…" }));
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith(
      "task_export_artifact",
      expect.objectContaining({ address: "result" }),
    ),
  );
  expect(
    within(rows[0]).getByRole("button", { name: "Show in project" }),
  ).toBeInTheDocument();
  // Identifiers stay in Technical details.
  expect(screen.getByText("Technical details")).toBeInTheDocument();
  expect(screen.queryByText(/^Operation:/)).toBeNull();
});

it("returns from review to setup and reuses the prepared draft when nothing changed", async () => {
  render(<TasksPage initialSessionId="session" />);
  await screen.findByText("Research idea");
  fireEvent.change(screen.getByLabelText("Idea or instructions"), {
    target: { value: "An idea" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Review automation →" }));
  fireEvent.click(await screen.findByRole("button", { name: "Edit setup" }));
  expect(screen.getByLabelText("Idea or instructions")).toHaveValue("An idea");
  fireEvent.click(screen.getByRole("button", { name: "Review automation →" }));
  await screen.findByRole("button", { name: "Start automation" });
  expect(
    mocks.invoke.mock.calls.filter(([command]) => command === "task_prepare"),
  ).toHaveLength(1);
});

it("keeps the result of every item in a For each item", () => {
  const each: TaskRun = {
    ...run,
    state: "finished",
    chain: {
      ...run.chain,
      steps: [
        {
          id: "each",
          label: "Each paper",
          kind: "forEach",
          input: { kind: "input", key: "papers" },
          maxItems: 8,
          steps: [
            { id: "read", label: "Read", kind: "workspace", prompt: "Read" },
          ],
        },
      ],
    },
    progress: {
      ...run.progress,
      receipts: Object.fromEntries(
        [0, 1].map((at) => [
          `each/${at}/read`,
          {
            sequence: at + 1,
            address: `each/${at}/read`,
            stepId: "read",
            label: "Read",
            state: "completed",
            operation: `operation-${at}`,
            startedAt: 10,
            finishedAt: 11,
            wakeAt: null,
            output: { answer: `Notes ${at + 1}` },
            error: null,
          },
        ]),
      ),
    },
  };
  expect(
    taskResults(each, vi.fn()).map(({ name, detail }) => [name, detail]),
  ).toEqual([
    ["Read · item 1", "Notes 1"],
    ["Read · item 2", "Notes 2"],
  ]);
});

it("clears away the draft that an edited setup replaced", async () => {
  let prepared = 0;
  const base = mocks.invoke.getMockImplementation()!;
  mocks.invoke.mockImplementation(async (command: string, args) => {
    if (command === "task_prepare") return { ...run, id: `run-${++prepared}` };
    if (command === "task_get") return { ...run, id: "run-1" };
    if (command === "automation_delete") return undefined;
    return base(command, args);
  });
  render(<TasksPage initialSessionId="session" />);
  await screen.findByText("Research idea");
  const idea = () => screen.getByLabelText("Idea or instructions");
  fireEvent.change(idea(), { target: { value: "An idea" } });
  fireEvent.click(screen.getByRole("button", { name: "Review automation →" }));
  fireEvent.click(await screen.findByRole("button", { name: "Edit setup" }));
  fireEvent.change(idea(), { target: { value: "A better idea" } });
  fireEvent.click(screen.getByRole("button", { name: "Review automation →" }));
  await screen.findByRole("button", { name: "Start automation" });
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith("automation_delete", {
      kind: "task",
      id: "run-1",
    }),
  );
  expect(mocks.invoke).toHaveBeenCalledWith(
    "task_control",
    expect.objectContaining({ id: "run-1", action: "stop" }),
  );
});
