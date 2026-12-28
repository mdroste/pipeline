import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import TasksPage from "../TasksPage";
import { router } from "../../lib/router";
import { template } from "../../lib/taskTemplates";
import { choose, optionNames } from "./selectTesting";

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  dashboard: vi.fn(),
  listeners: new Map<string, (event: { payload: unknown }) => void>(),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.invoke }));
vi.mock("../dashboard/AddToDashboard", () => ({
  addToDashboard: mocks.dashboard,
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (name: string, callback) => {
    mocks.listeners.set(name, callback);
    return () => mocks.listeners.delete(name);
  }),
}));

const run = {
  id: "sample",
  kind: "task",
  name: "Follow-up",
  state: "draft",
  updatedAt: 10,
  revision: 1,
  dueAt: null,
  reason: null,
  scope: { sessionId: "session", workspaceId: null, profiles: {}, checks: {} },
  chain: template("prompt", "Continue the idea", ""),
  inputs: {},
  progress: { actions: 0, receipts: {}, outputs: {}, limitReached: false },
};
beforeEach(() => {
  localStorage.clear();
  mocks.listeners.clear();
  mocks.dashboard.mockReset();
  mocks.invoke.mockReset().mockImplementation(async (command, args) => {
    switch (command) {
      case "automation_list":
        return args.filters?.query === "coffee" ||
          args.filters?.kind === "discovery"
          ? []
          : [run];
      case "task_schedules":
        return [
          {
            ...run,
            enabled: true,
            trigger: { kind: "interval", seconds: 600, anchor: 0 },
            nextDueAt: 1000,
          },
        ];
      case "task_sessions":
        return [{ id: "session", title: "Research idea", workspaceName: null }];
      case "task_validate_chain":
        return JSON.parse(args.json);
      case "task_prepare":
      case "task_get":
        return run;
      case "task_control":
        return { ...run, state: "queued", revision: 2 };
      case "task_background":
        return false;
      case "workbench_list_workspaces":
        return { sequence: 1, workspaces: [{ id: "p", name: "Wages" }] };
      default:
        return [];
    }
  });
});
async function openFilters() {
  fireEvent.click(await screen.findByRole("button", { name: "Filters" }));
  await screen.findByRole("dialog", { name: /Filter (schedules|automations)/ });
}

it("uses guarded navigation to leave a filtered schedule for its blocking run", async () => {
  const base = mocks.invoke.getMockImplementation()!;
  mocks.invoke.mockImplementation(async (cmd, args) => {
    const result = await base(cmd, args);
    if (cmd !== "task_schedules") return result;
    return [{ ...result[0], blockingRun: { id: run.id, state: "attention" } }];
  });
  const { rerender } = render(<TasksPage initialView="scheduled" />);
  const search = await screen.findByRole("textbox", {
    name: "Search schedules",
  });
  fireEvent.change(search, { target: { value: "Follow" } });
  const guard = vi.fn().mockResolvedValue(false);
  router.setGuard(guard);
  try {
    await act(
      async () =>
        void fireEvent.click(
          screen.getByRole("button", { name: "Open previous run" }),
        ),
    );
    expect(guard).toHaveBeenCalledWith({ page: "tasks", taskId: run.id });
    expect(search).toHaveValue("Follow");
    expect(mocks.invoke).not.toHaveBeenCalledWith("task_get", { id: run.id });
  } finally {
    router.setGuard(null);
  }
  rerender(<TasksPage entryRequest={1} initialTaskId={run.id} />);
  await screen.findByRole("region", { name: "Automation details" });
  expect(
    screen.getByRole("textbox", { name: "Search automations" }),
  ).toHaveValue("");
});

it("keeps the list and retries a failed first read without leaving a loading pane", async () => {
  const base = mocks.invoke.getMockImplementation()!;
  let failed = false;
  mocks.invoke.mockImplementation(async (cmd, args) => {
    if (cmd === "task_get" && !failed) {
      failed = true;
      throw new Error("Could not read this run");
    }
    return base(cmd, args);
  });
  render(<TasksPage initialTaskId={run.id} />);
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Could not read this run",
  );
  expect(
    screen.queryByRole("region", { name: "Opening automation" }),
  ).toBeNull();
  expect(screen.getByRole("button", { name: /Follow-up/ })).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Retry" }));
  await screen.findByRole("region", { name: "Automation details" });
  expect(screen.queryByRole("alert")).toBeNull();
});

it("clears incompatible type and status filters when moving to Schedules", async () => {
  const { rerender } = render(<TasksPage />);
  await openFilters();
  fireEvent.change(
    screen.getByRole("textbox", { name: "Search automations" }),
    { target: { value: "Follow-up" } },
  );
  await choose(
    screen.getByRole("combobox", { name: "Automation type" }),
    "Investigation",
  );
  await choose(
    screen.getByRole("combobox", { name: "Automation status" }),
    "Running",
  );
  // The sidebar's Schedules and All automations rows are new visits.
  rerender(<TasksPage entryRequest={1} initialView="scheduled" />);
  await openFilters();
  await waitFor(() =>
    expect(
      screen.getByRole("combobox", { name: "Automation status" }),
    ).toHaveAttribute("data-value", ""),
  );
  expect(screen.getByRole("textbox", { name: "Search schedules" })).toHaveValue(
    "Follow-up",
  );
  await choose(
    screen.getByRole("combobox", { name: "Automation status" }),
    "Enabled",
  );
  rerender(<TasksPage entryRequest={2} />);
  await openFilters();
  await waitFor(() =>
    expect(
      screen.getByRole("combobox", { name: "Automation type" }),
    ).toHaveAttribute("data-value", ""),
  );
  expect(
    screen.getByRole("combobox", { name: "Automation status" }),
  ).toHaveAttribute("data-value", "");
});

it("returns from schedule setup to All automations", async () => {
  render(<TasksPage initialView="scheduled" initialSessionId="session" />);
  await screen.findByText("Research idea");
  fireEvent.click(screen.getByRole("button", { name: "All automations" }));
  await screen.findByRole("tab", { name: "Active", selected: true });
});

it("clears the schedule status when starting a step automation", async () => {
  render(<TasksPage initialView="scheduled" />);
  await openFilters();
  await choose(
    await screen.findByRole("combobox", { name: "Automation status" }),
    "Enabled",
  );
  fireEvent.click(
    await screen.findByRole("button", { name: "New automation" }),
  );
  fireEvent.click(screen.getByRole("button", { name: "Follow up" }));
  await choose(
    await screen.findByRole("combobox", { name: "Project conversation" }),
    /Research idea/,
  );
  fireEvent.change(await screen.findByLabelText("What should happen next?"), {
    target: { value: "Continue the idea" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Review automation →" }));
  fireEvent.click(
    await screen.findByRole("button", { name: "Start automation" }),
  );
  await waitFor(() =>
    expect(screen.getByRole("tab", { name: "Active" })).toHaveAttribute(
      "aria-selected",
      "true",
    ),
  );
  await openFilters();
  expect(
    screen.getByRole("combobox", { name: "Automation status" }),
  ).toHaveAttribute("data-value", "");
  await waitFor(() => {
    const lists = mocks.invoke.mock.calls.filter(
      ([command]) => command === "automation_list",
    );
    expect(lists.at(-1)?.[1]).toEqual({ view: "active", offset: 0 });
  });
});

it("keeps its event listeners while filters change, and refreshes with them", async () => {
  const { listen } = await import("@tauri-apps/api/event");
  render(<TasksPage />);
  await screen.findByRole("textbox", { name: "Search automations" });
  const lists = () =>
    mocks.invoke.mock.calls.filter(
      ([command]) => command === "automation_list",
    );
  await waitFor(() => expect(lists()).toHaveLength(1));
  const subscribed = vi.mocked(listen).mock.calls.length;
  fireEvent.change(
    screen.getByRole("textbox", { name: "Search automations" }),
    { target: { value: "Follow-up" } },
  );
  await waitFor(() => expect(lists()).toHaveLength(2));
  expect(lists()[1][1]).toMatchObject({
    filters: expect.objectContaining({ query: "Follow-up" }),
  });
  expect(vi.mocked(listen).mock.calls).toHaveLength(subscribed);
  // An event after the change refreshes with the current filter.
  act(() => mocks.listeners.get("tasks:changed")?.({ payload: null }));
  await waitFor(() => expect(lists()).toHaveLength(3));
  expect(lists()[2][1]).toMatchObject({
    filters: expect.objectContaining({ query: "Follow-up" }),
  });
});

it("waits for a pause in typing before it searches, and applies a type filter at once", async () => {
  render(<TasksPage />);
  const search = await screen.findByRole("textbox", {
    name: "Search automations",
  });
  const lists = () =>
    mocks.invoke.mock.calls.filter(
      ([command]) => command === "automation_list",
    );
  await waitFor(() => expect(lists()).toHaveLength(1));
  for (const value of ["F", "Fo", "Fol"])
    fireEvent.change(search, { target: { value } });
  expect(lists()).toHaveLength(1);
  await waitFor(() => expect(lists()).toHaveLength(2));
  expect(lists()[1][1]).toMatchObject({
    filters: expect.objectContaining({ query: "Fol" }),
  });
  fireEvent.change(search, { target: { value: "Follow" } });
  await openFilters();
  await choose(
    screen.getByRole("combobox", { name: "Automation type" }),
    "Investigation",
  );
  // The type filter queries at once and takes the pending text with it.
  expect(lists()).toHaveLength(3);
  expect(lists()[2][1]).toMatchObject({
    filters: expect.objectContaining({ query: "Follow", kind: "research" }),
  });
  await act(() => new Promise((done) => setTimeout(done, 300)));
  expect(lists()).toHaveLength(3);
});

it("filters by status group and type rather than raw states", async () => {
  render(<TasksPage />);
  await openFilters();
  const status = await screen.findByRole("combobox", {
    name: "Automation status",
  });
  expect(optionNames(status)).toEqual([
    "All statuses",
    "Needs you",
    "Running",
    "Waiting or paused",
    "Ready to start",
  ]);
  expect(
    optionNames(screen.getByRole("combobox", { name: "Automation type" })),
  ).toEqual([
    "All types",
    "Review and revise",
    "Follow-up",
    "Wait for input",
    "Custom steps",
    "Investigation",
    "Discovery",
  ]);
  const lists = () =>
    mocks.invoke.mock.calls.filter(
      ([command]) => command === "automation_list",
    );
  await choose(status, "Needs you");
  await choose(
    screen.getByRole("combobox", { name: "Automation type" }),
    "Follow-up",
  );
  await waitFor(() =>
    expect(lists().at(-1)?.[1]).toMatchObject({
      filters: expect.objectContaining({
        kind: "task",
        template: "followUp",
        state: "",
        states: expect.arrayContaining(["attention", "awaitingSelection"]),
      }),
    }),
  );
  fireEvent.click(screen.getByRole("tab", { name: "History" }));
  await screen.findByRole("tab", { name: "History", selected: true });
  await openFilters();
  await waitFor(() =>
    expect(
      optionNames(screen.getByRole("combobox", { name: "Automation status" })),
    ).toEqual([
      "All statuses",
      "Finished",
      "Stopped",
      "Failed",
      "Limit reached",
    ]),
  );
});

it("keeps active criteria visible, saves them for Dashboard and clears a zero result once", async () => {
  render(<TasksPage />);
  const input = await screen.findByRole("textbox", {
    name: "Search automations",
  });
  fireEvent.change(input, { target: { value: "coffee" } });
  await openFilters();
  await choose(screen.getByRole("combobox", { name: "Project" }), "Wages");
  await choose(
    screen.getByRole("combobox", { name: "Automation type" }),
    "Discovery",
  );
  fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
  expect(await screen.findByText("No matches.")).toBeVisible();
  expect(
    screen.getByRole("button", { name: "Remove project filter, Wages" }),
  ).toBeVisible();
  expect(
    screen.getByRole("button", {
      name: "Remove automation type filter, Discovery",
    }),
  ).toBeVisible();
  expect(screen.getByRole("button", { name: "Clear filters" })).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Automation options" }));
  fireEvent.click(
    await screen.findByRole("menuitem", { name: "Add this list to Dashboard" }),
  );
  expect(mocks.dashboard).toHaveBeenCalledWith({
    kind: "discovery",
    scope: "p",
    runFilter: {
      view: "active",
      query: "coffee",
      project: "",
      kind: "discovery",
      state: "",
    },
  });
  fireEvent.click(screen.getByRole("button", { name: "Clear filters" }));
  expect(await screen.findByText("Follow-up")).toBeVisible();
  expect(input).toHaveValue("");
  expect(screen.queryByRole("button", { name: "Clear filters" })).toBeNull();
  expect(mocks.invoke).toHaveBeenCalledWith("automation_list", {
    view: "active",
    offset: 0,
  });
});

it("hides idle filters on empty Active but offers History and a single create action", async () => {
  const base = mocks.invoke.getMockImplementation()!;
  mocks.invoke.mockImplementation((cmd, args) =>
    cmd === "automation_list" && args.view === "active"
      ? Promise.resolve([])
      : base(cmd, args),
  );
  render(<TasksPage />);
  await screen.findByText("No automations running.");
  expect(screen.queryByRole("search")).toBeNull();
  expect(screen.getByRole("button", { name: "New automation" })).toBeVisible();
  fireEvent.click(screen.getByRole("tab", { name: "History" }));
  await screen.findByText("Follow-up");
  expect(screen.getByRole("button", { name: "Filters" })).toBeVisible();
  expect(screen.queryByRole("combobox")).toBeNull();
});
