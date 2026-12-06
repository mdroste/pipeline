import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import TasksPage from "./TasksPage";
import { NavRailSlotProvider, useNavRailSlot } from "./nav-rail/navRailSlot";
import { router } from "../lib/router";
import { template } from "../lib/taskTemplates";
import { type TaskRun, type Receipt } from "../lib/taskTypes";
const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  confirmDialog: vi.fn(),
  listeners: new Map<string, (event: { payload: unknown }) => void>(),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.invoke }));
vi.mock("./DialogService", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./DialogService")>()),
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
  name: "Workspace follow-up",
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
it("still lists automations when the saved run has been removed", async () => {
  const implementation = mocks.invoke.getMockImplementation()!;
  mocks.invoke.mockImplementation((command, args) => {
    if (command === "task_storage_issues") return Promise.resolve([]);
    if (command === "task_get")
      return Promise.reject(new Error("Query returned no rows"));
    if (command === "automation_list")
      return Promise.resolve([{ ...run, kind: "task", state: "running" }]);
    return implementation(command, args);
  });
  render(<TasksPage initialTaskId="removed" />);
  expect(
    await screen.findByRole("button", { name: /Workspace follow-up/ }),
  ).toBeInTheDocument();
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  const asked = () =>
    mocks.invoke.mock.calls.filter(([command]) => command === "task_get")
      .length;
  const before = asked();
  await act(async () => {
    mocks.listeners.get("tasks:changed")?.({ payload: null });
    await new Promise((resolve) => setTimeout(resolve, 220));
  });
  expect(asked()).toBe(before);
});
it("titles the page without repeating the product name", async () => {
  render(<TasksPage />);
  expect(
    await screen.findByRole("heading", { level: 1, name: "All automations" }),
  ).toBeInTheDocument();
  expect(screen.queryByText("PIPELINE")).not.toBeInTheDocument();
});

it("prepares a concrete scope before starting work", async () => {
  render(<TasksPage initialSessionId="session" />);
  await screen.findByRole("option", { name: "Research idea" });
  fireEvent.click(screen.getByRole("button", { name: "Change type" }));
  fireEvent.click(screen.getByRole("button", { name: "Follow up" }));
  fireEvent.change(screen.getByLabelText("What should happen next?"), {
    target: { value: "Continue the idea" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Preview automation →" }));
  await screen.findByRole("button", { name: "Start automation" });
  expect(
    mocks.invoke.mock.calls.some(([command]) => command === "task_control"),
  ).toBe(false);
  expect(screen.getByText("/research/task")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Start automation" }));
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith("task_control", {
      id: "test-run",
      revision: 0,
      action: "start",
    }),
  );
});
it("surfaces preparation failures without launching or clearing the request", async () => {
  render(<TasksPage initialSessionId="session" />);
  await screen.findByRole("option", { name: "Research idea" });
  fireEvent.change(screen.getByLabelText("Idea or instructions"), {
    target: { value: "An idea" },
  });
  const implementation = mocks.invoke.getMockImplementation()!;
  mocks.invoke.mockImplementation((command, ...args) =>
    command === "task_prepare"
      ? Promise.reject("Conversation changed")
      : implementation(command, ...args),
  );
  fireEvent.click(screen.getByRole("button", { name: "Preview automation →" }));
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Conversation changed",
  );
  expect(screen.getByLabelText("Idea or instructions")).toHaveValue("An idea");
  expect(
    mocks.invoke.mock.calls.some(([command]) => command === "task_control"),
  ).toBe(false);
});
it("keeps recurring schedules separate from active occurrences", async () => {
  render(<TasksPage />);
  await screen.findByText("No active automations.");
  fireEvent.click(screen.getByRole("tab", { name: "Scheduled" }));
  await screen.findByText("Make time for recurring work.");
  expect(screen.getByRole("tab", { name: "Scheduled" })).toHaveAttribute(
    "aria-selected",
    "true",
  );
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith("task_schedules"),
  );
});
it("opens on the tab or setup the sidebar asked for and reports it back", async () => {
  const reports: unknown[] = [];
  function Rail() {
    const automations = useNavRailSlot()?.automations;
    reports.push(automations);
    return null;
  }
  const page = (props: Parameters<typeof TasksPage>[0]) => (
    <NavRailSlotProvider>
      <Rail />
      <TasksPage {...props} />
    </NavRailSlotProvider>
  );
  router.init({ page: "tasks", view: "history" });
  const saved = () => localStorage.getItem("pipeline.ui.route");
  const { rerender, unmount } = render(
    page({ entryRequest: 1, initialView: "history" }),
  );
  await screen.findByText("Completed work will appear here.");
  expect(screen.getByRole("tab", { name: "History" })).toHaveAttribute(
    "aria-selected",
    "true",
  );
  expect(reports.at(-1)).toEqual({ view: "history", creating: false });
  expect(saved()).toBe("#/automations?view=history");

  rerender(page({ entryRequest: 2, initialCreate: true }));
  expect(
    await screen.findByRole("region", { name: "New automation" }),
  ).toBeVisible();
  expect(screen.getByRole("tab", { name: "Active" })).toHaveAttribute(
    "aria-selected",
    "true",
  );
  expect(reports.at(-1)).toEqual({ view: "active", creating: true });
  expect(saved()).toBe("#/automations?new=1");

  fireEvent.click(screen.getByRole("tab", { name: "Scheduled" }));
  await screen.findByText("Make time for recurring work.");
  await waitFor(() =>
    expect(reports.at(-1)).toEqual({ view: "scheduled", creating: false }),
  );
  expect(saved()).toBe("#/automations?view=scheduled");
  rerender(
    <NavRailSlotProvider>
      <Rail />
    </NavRailSlotProvider>,
  );
  expect(reports.at(-1)).toBeNull();
  unmount();
  router.init({ page: "home" });
});
it("handles task errors emitted by the native coordinator", async () => {
  render(<TasksPage />);
  await screen.findByText("No active automations.");
  act(() =>
    mocks.listeners.get("tasks:error")?.({
      payload: "Another instance owns task execution",
    }),
  );
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Another instance owns task execution",
  );
});
it("keeps a coordinator error through later refreshes until it is dismissed", async () => {
  render(<TasksPage />);
  await screen.findByText("No active automations.");
  act(() =>
    mocks.listeners.get("tasks:error")?.({
      payload: "Completion publish failed; retrying",
    }),
  );
  await screen.findByRole("alert");
  const lists = () =>
    mocks.invoke.mock.calls.filter(([command]) => command === "automation_list")
      .length;
  const before = lists();
  act(() => mocks.listeners.get("tasks:changed")?.({ payload: null }));
  await waitFor(() => expect(lists()).toBeGreaterThan(before));
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenLastCalledWith("task_storage_issues"),
  );
  await act(async () => {});
  expect(screen.getByRole("alert")).toHaveTextContent(
    "Completion publish failed; retrying",
  );
  fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
});

it("inspects the retained operation for a prior attempt after retry", async () => {
  const original: Receipt = {
    sequence: 1,
    address: "followup",
    stepId: "followup",
    label: "Continue the idea",
    state: "unknown",
    operation: "original-operation",
    startedAt: 10,
    finishedAt: null,
    wakeAt: null,
    output: null,
    error: "Interrupted action",
    child: { turnId: "original-turn" },
  };
  const replacement: Receipt = {
    ...original,
    sequence: 2,
    state: "completed",
    operation: "replacement-operation",
    error: null,
    output: { text: "Replacement preview" },
  };
  const completed: TaskRun = {
    ...run,
    state: "finished",
    revision: 4,
    progress: {
      ...run.progress,
      actions: 2,
      receipts: { followup: replacement },
    },
  };
  const implementation = mocks.invoke.getMockImplementation()!;
  mocks.invoke.mockImplementation((command, args) => {
    if (command === "task_get") return Promise.resolve(completed);
    if (command === "task_events")
      return Promise.resolve([
        {
          sequence: 3,
          at: 20,
          kind: "retry",
          detail: "Retry requested; previous attempts retained",
          attempts: [original],
        },
      ]);
    if (command === "task_step_output")
      return Promise.resolve({
        text:
          args.operation === "original-operation"
            ? "Full original response"
            : "Full replacement response",
      });
    return implementation(command, args);
  });
  render(<TasksPage initialTaskId={run.id} />);
  const prior = await screen.findByText(
    "Prior attempt 1: Continue the idea · Unknown",
  );
  const priorDetails = prior.closest("details")!;
  fireEvent.click(prior);
  const output = within(priorDetails)
    .getByText("Output details")
    .closest("details")!;
  output.open = true;
  fireEvent(output, new Event("toggle"));
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith("task_step_output", {
      id: run.id,
      address: "followup",
      operation: "original-operation",
    }),
  );
  expect(
    await within(priorDetails).findByText(/Full original response/),
  ).toBeInTheDocument();
  expect(screen.getByText(/Replacement preview/)).toBeInTheDocument();
  expect(
    mocks.invoke.mock.calls.some(([command]) => command === "task_control"),
  ).toBe(false);
});

it("roves tabs without loading until activation and associates every panel", async () => {
  const user = (await import("@testing-library/user-event")).default.setup();
  render(<TasksPage />);
  await screen.findByText("No active automations.");
  const active = screen.getByRole("tab", { name: "Active" });
  const scheduled = screen.getByRole("tab", { name: "Scheduled" });
  const calls = mocks.invoke.mock.calls.length;
  act(() => active.focus());
  await user.keyboard("{ArrowRight}");
  expect(scheduled).toHaveFocus();
  expect(active).toHaveAttribute("aria-selected", "true");
  expect(
    screen.getAllByRole("tab").filter((tab) => tab.tabIndex === 0),
  ).toEqual([scheduled]);
  expect(mocks.invoke.mock.calls).toHaveLength(calls);
  await user.keyboard("{Enter}");
  await screen.findByText("Make time for recurring work.");
  expect(screen.getByRole("tabpanel", { name: "Scheduled" }).id).toBe(
    scheduled.getAttribute("aria-controls"),
  );
  await user.keyboard("{End}");
  expect(screen.getByRole("tab", { name: "History" })).toHaveFocus();
  await user.keyboard("{Home}");
  expect(active).toHaveFocus();
  for (const tab of screen.getAllByRole("tab"))
    expect(
      document.getElementById(tab.getAttribute("aria-controls")!),
    ).toHaveAttribute("aria-labelledby", tab.id);
});

it("loads a replacement task while Automations stays mounted", async () => {
  const { rerender } = render(<TasksPage initialTaskId="A" />);
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith("task_get", { id: "A" }),
  );
  rerender(<TasksPage initialTaskId="B" />);
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith("task_get", { id: "B" }),
  );
});

it("reloads repeated task links and reports unsaved builder edits", async () => {
  const dirty = vi.fn();
  const { rerender } = render(
    <TasksPage
      initialSessionId="session"
      onDirtyChange={dirty}
      entryRequest={1}
    />,
  );
  await screen.findByRole("option", { name: "Research idea" });
  fireEvent.click(screen.getByRole("button", { name: "Change type" }));
  fireEvent.click(screen.getByRole("button", { name: "Follow up" }));
  fireEvent.change(screen.getByLabelText("What should happen next?"), {
    target: { value: "Keep this draft" },
  });
  expect(dirty).toHaveBeenCalledWith(true);
  rerender(
    <TasksPage initialTaskId="A" entryRequest={2} onDirtyChange={dirty} />,
  );
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith("task_get", { id: "A" }),
  );
  const count = mocks.invoke.mock.calls.filter(
    ([name]) => name === "task_get",
  ).length;
  rerender(
    <TasksPage initialTaskId="A" entryRequest={3} onDirtyChange={dirty} />,
  );
  await waitFor(() =>
    expect(
      mocks.invoke.mock.calls.filter(([name]) => name === "task_get").length,
    ).toBeGreaterThan(count),
  );
  expect(dirty).toHaveBeenLastCalledWith(false);
});

it("retains drafts when changing type or closing setup and discards only explicitly", async () => {
  render(<TasksPage initialSessionId="session" />);
  await screen.findByRole("option", { name: "Research idea" });
  fireEvent.change(screen.getByLabelText("Idea or instructions"), {
    target: { value: "Keep this draft" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Change type" }));
  fireEvent.click(screen.getByRole("button", { name: "Review and revise" }));
  expect(await screen.findByLabelText("Idea or instructions")).toHaveValue(
    "Keep this draft",
  );
  fireEvent.click(screen.getByRole("button", { name: "Close new automation" }));
  fireEvent.click(
    await screen.findByRole("button", { name: "+ New automation" }),
  );
  fireEvent.click(screen.getByRole("button", { name: "Review and revise" }));
  expect(await screen.findByLabelText("Idea or instructions")).toHaveValue(
    "Keep this draft",
  );
  expect(mocks.confirmDialog).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Discard draft" }));
  expect(
    localStorage.getItem("pipeline.automation.review.draft.v1"),
  ).toBeNull();
});

it("offers the full action limit the automation validator accepts", async () => {
  render(<TasksPage initialSessionId="session" />);
  await screen.findByRole("option", { name: "Research idea" });
  fireEvent.click(screen.getByRole("tab", { name: "Steps & limits" }));
  const limit = screen.getByRole("spinbutton", { name: "Action limit" });
  fireEvent.change(limit, { target: { value: "1024" } });
  fireEvent.blur(limit);
  expect(limit).toHaveValue(1024);
  fireEvent.change(limit, { target: { value: "5000" } });
  fireEvent.blur(limit);
  expect(limit).toHaveValue(1024);
});
it("closes an untouched builder without asking", async () => {
  render(<TasksPage initialSessionId="session" />);
  await screen.findByRole("option", { name: "Research idea" });
  fireEvent.click(screen.getByRole("button", { name: "Close new automation" }));
  await waitFor(() =>
    expect(screen.queryByRole("region", { name: "New automation" })).toBeNull(),
  );
  expect(mocks.confirmDialog).not.toHaveBeenCalled();
});

it("brings the automation details into view when picked from the list", async () => {
  const scrollIntoView = vi.fn();
  const original = Element.prototype.scrollIntoView;
  Element.prototype.scrollIntoView = scrollIntoView;
  try {
    render(<TasksPage initialTaskId={run.id} />);
    const details = await screen.findByRole("region", {
      name: "Automation details",
    });
    await waitFor(() => expect(scrollIntoView).toHaveBeenCalled());
    expect(scrollIntoView.mock.contexts[0]).toBe(details.firstElementChild);
    expect(scrollIntoView).toHaveBeenLastCalledWith({ block: "nearest" });
  } finally {
    Element.prototype.scrollIntoView = original;
  }
});

const inputWait = (state: string, deadlineAt: number): TaskRun => ({
  ...run,
  state,
  deadlineAt,
  progress: {
    ...run.progress,
    receipts: {
      ask: {
        address: "ask",
        stepId: "ask",
        label: "Supply the data",
        state: "input",
        operation: "ask-operation",
        startedAt: 10,
        finishedAt: null,
        wakeAt: null,
        output: null,
        error: null,
      },
    },
  },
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

it("takes input past the deadline and says what that does", async () => {
  showing(inputWait("attention", 600));
  await screen.findByLabelText("Supply the data");
  expect(screen.getByText(/new \d+-hour deadline/)).toBeInTheDocument();
  fireEvent.change(screen.getByLabelText("Supply the data"), {
    target: { value: "The data" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Provide input" }));
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith(
      "task_input",
      expect.objectContaining({
        id: run.id,
        address: "ask",
        value: "The data",
      }),
    ),
  );
});

it("hides the input form when the run cannot take input", async () => {
  showing(inputWait("cancelled", 600));
  await screen.findByText("This automation can’t take input right now.");
  expect(
    screen.queryByRole("button", { name: "Provide input" }),
  ).not.toBeInTheDocument();
});

it("records a finished result as seen", async () => {
  showing({ ...run, state: "finished" });
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith("task_mark_seen", { id: run.id }),
  );
});

it("does not record a run in progress as seen", async () => {
  showing({ ...run, state: "running" });
  await screen.findByRole("button", { name: "Stop" });
  expect(mocks.invoke).not.toHaveBeenCalledWith("task_mark_seen", {
    id: run.id,
  });
});

it("offers every automation starting point from the same entry on Active and History", async () => {
  const user = (await import("@testing-library/user-event")).default.setup();
  render(<TasksPage />);
  await screen.findByText("No active automations.");
  await user.click(screen.getByRole("button", { name: "+ New automation" }));
  for (const name of [
    "Review and revise",
    "Follow up",
    "Wait for input",
    "Investigate a question",
    "Discover research projects",
    "Start empty",
  ]) {
    expect(screen.getByRole("button", { name })).toBeVisible();
  }
  expect(screen.queryByText("No active automations.")).toBeNull();
  expect(
    mocks.invoke.mock.calls.some(([name]) =>
      /^(mission_prepare|task_prepare|discovery_start)$/.test(name),
    ),
  ).toBe(false);
  await user.click(
    screen.getByRole("button", { name: "Close new automation" }),
  );
  await user.click(screen.getByRole("tab", { name: "History" }));
  await screen.findByRole("heading", {
    name: "Completed work will appear here.",
  });
  expect(screen.queryByRole("tab", { name: "Research" })).toBeNull();
  expect(
    screen.queryByRole("button", { name: "+ New research automation" }),
  ).toBeNull();
  await user.click(screen.getByRole("button", { name: "+ New automation" }));
  await user.click(
    screen.getByRole("button", { name: "Investigate a question" }),
  );
  expect(
    await screen.findByRole("form", { name: "New research automation" }),
  ).toBeVisible();
  expect(screen.getByRole("tab", { name: "Tools & review" })).toBeVisible();
  expect(
    screen.queryByRole("region", { name: "Research automation list" }),
  ).toBeNull();
  await user.click(screen.getByRole("button", { name: "Change type" }));
  await user.click(
    screen.getByRole("button", { name: "Discover research projects" }),
  );
  expect(
    await screen.findByRole("form", {
      name: "New research discovery automation",
    }),
  ).toBeVisible();
  expect(screen.getByRole("radio", { name: /I’ll choose/ })).toBeChecked();
});

it("opens the selected regular template directly and prepares it from the shared chooser", async () => {
  const user = (await import("@testing-library/user-event")).default.setup();
  render(<TasksPage />);
  await user.click(screen.getByRole("button", { name: "+ New automation" }));
  await user.click(screen.getByRole("button", { name: "Follow up" }));
  await user.selectOptions(
    await screen.findByLabelText("Conversation"),
    "session",
  );
  await user.type(
    screen.getByLabelText("What should happen next?"),
    "Inspect the new results.",
  );
  await user.click(
    screen.getByRole("button", { name: "Preview automation →" }),
  );
  expect(
    await screen.findByRole("button", { name: "Start automation" }),
  ).toBeVisible();
  expect(mocks.invoke).toHaveBeenCalledWith(
    "task_prepare",
    expect.objectContaining({
      request: expect.objectContaining({
        sessionId: "session",
        chain: expect.objectContaining({
          steps: [
            expect.objectContaining({
              kind: "workspace",
              prompt: "Inspect the new results.",
            }),
          ],
        }),
      }),
    }),
  );
  expect(
    mocks.invoke.mock.calls.some(([name]) => name === "task_control"),
  ).toBe(false);
});

it("opens the prepared research scope from the shared chooser before starting", async () => {
  const { newMission } = await import("../lib/missionClient");
  const user = (await import("@testing-library/user-event")).default.setup();
  const mission = {
    id: "mission-one",
    revision: 1,
    definition: newMission(),
    state: "draft",
    reason: "Prepared research scope",
    sourceSessionId: "session",
    workspaceId: "project",
    scope: run.scope,
    plannerScope: run.scope,
    challengerScope: run.scope,
    capabilities: [],
    goals: [],
    rounds: [],
    questions: [],
    methods: [],
    selectedMethods: [],
    activeChild: null,
    childIds: [],
    phase: "plan",
    actionsReserved: 0,
    activeSeconds: 0,
    stagnantRounds: 0,
    createdAt: 100,
    updatedAt: 100,
    deadlineAt: null,
    dueAt: null,
    brief: "",
    attentionCount: 0,
    changes: [],
  };
  const implementation = mocks.invoke.getMockImplementation()!;
  mocks.invoke.mockImplementation((command, args) => {
    if (command === "task_sessions")
      return Promise.resolve([
        { id: "session", title: "Research idea", workspaceName: "Project" },
      ]);
    if (command === "mission_choices")
      return Promise.resolve({
        workspaceId: "project",
        root: "/research/task",
        canEdit: false,
        commandNetwork: false,
        canHostCompute: true,
        checks: [],
        experiments: [],
        monitors: [],
      });
    if (command === "mission_prepare" || command === "mission_get")
      return Promise.resolve(mission);
    if (command === "mission_events") return Promise.resolve([]);
    return implementation(command, args);
  });
  render(<TasksPage />);
  await user.click(screen.getByRole("button", { name: "+ New automation" }));
  await user.click(
    screen.getByRole("button", { name: "Investigate a question" }),
  );
  await screen.findByRole("option", { name: "Research idea · Project" });
  await user.selectOptions(
    screen.getByLabelText("Source conversation"),
    "session",
  );
  const preview = screen.getByRole("button", {
    name: "Preview research automation →",
  });
  await waitFor(() => expect(preview).toBeEnabled());
  await user.click(preview);
  expect(
    await screen.findByRole("button", { name: "Start research automation" }),
  ).toBeVisible();
  expect(
    screen.getByRole("region", { name: "Research automation details" }),
  ).toHaveTextContent("Prepared research scope");
  expect(mocks.invoke).toHaveBeenCalledWith(
    "mission_prepare",
    expect.objectContaining({
      request: expect.objectContaining({ sessionId: "session" }),
    }),
  );
  expect(
    mocks.invoke.mock.calls.some(
      ([name]) => name === "mission_control" || name === "task_control",
    ),
  ).toBe(false);
});

it("clears incompatible type and status filters when switching to schedules", async () => {
  render(<TasksPage />);
  await screen.findByRole("combobox", { name: "Automation type" });
  fireEvent.change(
    screen.getByRole("textbox", { name: "Search automations" }),
    { target: { value: "Follow-up" } },
  );
  fireEvent.change(screen.getByRole("combobox", { name: "Automation type" }), {
    target: { value: "research" },
  });
  fireEvent.change(
    screen.getByRole("combobox", { name: "Automation status" }),
    { target: { value: "running" } },
  );
  fireEvent.click(screen.getByRole("tab", { name: "Scheduled" }));
  await waitFor(() =>
    expect(
      screen.getByRole("combobox", { name: "Automation status" }),
    ).toHaveValue(""),
  );
  expect(
    screen.getByRole("textbox", { name: "Search automations" }),
  ).toHaveValue("Follow-up");
  fireEvent.change(
    screen.getByRole("combobox", { name: "Automation status" }),
    { target: { value: "enabled" } },
  );
  fireEvent.click(screen.getByRole("tab", { name: "Active" }));
  await waitFor(() =>
    expect(
      screen.getByRole("combobox", { name: "Automation type" }),
    ).toHaveValue(""),
  );
  expect(
    screen.getByRole("combobox", { name: "Automation status" }),
  ).toHaveValue("");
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
