import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { choose, optionNames } from "./tasks/selectTesting";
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
    await screen.findByRole("button", { name: /Follow-up/ }),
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

it("offers one creation action per screen and Add to Dashboard in the menu", async () => {
  const user = (await import("@testing-library/user-event")).default.setup();
  render(<TasksPage />);
  await screen.findByText("No automations running.");
  expect(
    screen.getAllByRole("button", { name: "New automation" }),
  ).toHaveLength(1);
  expect(screen.queryByRole("button", { name: "Add to Dashboard" })).toBeNull();
  await user.click(screen.getByRole("tab", { name: "History" }));
  await screen.findByText("No finished automations yet.");
  expect(
    screen.getAllByRole("button", { name: "New automation" }),
  ).toHaveLength(1);
  await user.click(screen.getByRole("button", { name: "Automation options" }));
  expect(
    screen.getByRole("menuitem", { name: "Add this list to Dashboard" }),
  ).toBeVisible();
});

it("prepares a concrete scope before starting work", async () => {
  render(<TasksPage initialSessionId="session" />);
  await screen.findByText("Research idea");
  fireEvent.click(screen.getByRole("button", { name: "Change type" }));
  fireEvent.click(screen.getByRole("button", { name: "Follow up" }));
  fireEvent.change(screen.getByLabelText("What should happen next?"), {
    target: { value: "Continue the idea" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Review automation →" }));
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
  await screen.findByText("Research idea");
  fireEvent.change(screen.getByLabelText("Idea or instructions"), {
    target: { value: "An idea" },
  });
  const implementation = mocks.invoke.getMockImplementation()!;
  mocks.invoke.mockImplementation((command, ...args) =>
    command === "task_prepare"
      ? Promise.reject("Conversation changed")
      : implementation(command, ...args),
  );
  fireEvent.click(screen.getByRole("button", { name: "Review automation →" }));
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Conversation changed",
  );
  expect(screen.getByLabelText("Idea or instructions")).toHaveValue("An idea");
  expect(
    mocks.invoke.mock.calls.some(([command]) => command === "task_control"),
  ).toBe(false);
});
it("gives recurring schedules their own page, apart from the list tabs", async () => {
  render(<TasksPage initialView="scheduled" />);
  await screen.findByText("No schedules yet.");
  expect(
    screen.getByRole("heading", { level: 1, name: "Schedules" }),
  ).toBeInTheDocument();
  expect(screen.queryByRole("tablist")).toBeNull();
  expect(screen.queryByRole("tabpanel")).toBeNull();
  expect(
    screen.getByRole("textbox", { name: "Search schedules" }),
  ).toBeVisible();
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith("task_schedules"),
  );
  expect(
    mocks.invoke.mock.calls.some(([command]) => command === "automation_list"),
  ).toBe(false);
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
  await screen.findByText("No finished automations yet.");
  expect(screen.getByRole("tab", { name: "History" })).toHaveAttribute(
    "aria-selected",
    "true",
  );
  expect(reports.at(-1)).toEqual({
    view: "history",
    creating: false,
    open: null,
  });
  expect(saved()).toBe("#/automations?view=history");

  rerender(page({ entryRequest: 2, initialCreate: true }));
  expect(
    await screen.findByRole("region", { name: "New automation" }),
  ).toBeVisible();
  // Setup is its own view: its header names it and the list tabs step aside.
  expect(
    screen.getByRole("heading", { level: 1, name: "New automation" }),
  ).toBeInTheDocument();
  expect(screen.queryByRole("tab", { name: "Active" })).toBeNull();
  expect(reports.at(-1)).toEqual({
    view: "active",
    creating: true,
    open: null,
  });
  expect(saved()).toBe("#/automations?new=1");

  const location = screen.getByRole("navigation", { name: "Location" });
  fireEvent.click(
    within(location).getByRole("button", { name: "All automations" }),
  );
  await screen.findByText("No automations running.");
  await waitFor(() =>
    expect(reports.at(-1)).toEqual({
      view: "active",
      creating: false,
      open: null,
    }),
  );
  // The sidebar's Schedules row is a new visit to the same page.
  rerender(page({ entryRequest: 3, initialView: "scheduled" }));
  await screen.findByText("No schedules yet.");
  await waitFor(() =>
    expect(reports.at(-1)).toEqual({
      view: "scheduled",
      creating: false,
      open: null,
    }),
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
  await screen.findByText("No automations running.");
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
  await screen.findByText("No automations running.");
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
    "Earlier attempt: Continue the idea · Outcome unknown",
  );
  const priorDetails = prior.closest("details")!;
  fireEvent.click(prior);
  const output = within(priorDetails)
    .getByText("Full output")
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
  expect(
    screen.getByText("Replacement preview", {
      selector: ".task-output-summary",
    }),
  ).toBeInTheDocument();
  expect(
    mocks.invoke.mock.calls.some(([command]) => command === "task_control"),
  ).toBe(false);
});

it("roves tabs without loading until activation and associates every panel", async () => {
  const user = (await import("@testing-library/user-event")).default.setup();
  render(<TasksPage />);
  await screen.findByText("No automations running.");
  const active = screen.getByRole("tab", { name: "Active" });
  const history = screen.getByRole("tab", { name: "History" });
  expect(screen.getAllByRole("tab")).toEqual([active, history]);
  const calls = mocks.invoke.mock.calls.length;
  act(() => active.focus());
  await user.keyboard("{ArrowRight}");
  expect(history).toHaveFocus();
  expect(active).toHaveAttribute("aria-selected", "true");
  expect(
    screen.getAllByRole("tab").filter((tab) => tab.tabIndex === 0),
  ).toEqual([history]);
  expect(mocks.invoke.mock.calls).toHaveLength(calls);
  await user.keyboard("{Enter}");
  await screen.findByText("No finished automations yet.");
  expect(screen.getByRole("tabpanel", { name: "History" }).id).toBe(
    history.getAttribute("aria-controls"),
  );
  await user.keyboard("{Home}");
  expect(active).toHaveFocus();
  await user.keyboard("{End}");
  expect(history).toHaveFocus();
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

it("opens a finished automation in History, where its row is, and leaves a running one in Active", async () => {
  const implementation = mocks.invoke.getMockImplementation()!;
  const finished = { ...run, id: "past", name: "Past run", state: "finished" };
  const running = { ...run, id: "live", name: "Live run", state: "running" };
  mocks.invoke.mockImplementation((command, args) => {
    if (command === "task_get")
      return Promise.resolve(args.id === "past" ? finished : running);
    if (command === "automation_list")
      return Promise.resolve([
        { ...(args.view === "history" ? finished : running), kind: "task" },
      ]);
    return implementation(command, args);
  });
  const tab = (name: string) => screen.getByRole("tab", { name });
  const { rerender } = render(
    <TasksPage initialTaskId="past" entryRequest={1} />,
  );
  expect(
    await screen.findByRole("button", { name: /Past run/, pressed: true }),
  ).toBeVisible();
  expect(tab("History")).toHaveAttribute("aria-selected", "true");
  expect(screen.queryByText("No automations running.")).toBeNull();
  // Choosing Active afterwards stays there, with the automation still open.
  fireEvent.click(tab("Active"));
  expect(await screen.findByRole("button", { name: /Live run/ })).toBeVisible();
  expect(tab("Active")).toHaveAttribute("aria-selected", "true");
  expect(screen.getByRole("heading", { name: "Past run" })).toBeVisible();
  rerender(<TasksPage initialTaskId="live" entryRequest={2} />);
  expect(
    await screen.findByRole("button", { name: /Live run/, pressed: true }),
  ).toBeVisible();
  expect(tab("Active")).toHaveAttribute("aria-selected", "true");
});

it("reloads repeated task links and keeps builder edits as a saved draft", async () => {
  const dirty = vi.fn();
  const { rerender } = render(
    <TasksPage
      initialSessionId="session"
      onDirtyChange={dirty}
      entryRequest={1}
    />,
  );
  await screen.findByText("Research idea");
  fireEvent.click(screen.getByRole("button", { name: "Change type" }));
  fireEvent.click(screen.getByRole("button", { name: "Follow up" }));
  fireEvent.change(screen.getByLabelText("What should happen next?"), {
    target: { value: "Keep this draft" },
  });
  // The edit is saved on this device, so leaving loses nothing.
  expect(
    JSON.parse(localStorage.getItem("pipeline.automation.prompt.draft.v1")!)
      .prompt,
  ).toBe("Keep this draft");
  expect(dirty).not.toHaveBeenCalledWith(true);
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
  await screen.findByText("Research idea");
  fireEvent.change(screen.getByLabelText("Idea or instructions"), {
    target: { value: "Keep this draft" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Change type" }));
  fireEvent.click(screen.getByRole("button", { name: "Review and revise" }));
  expect(await screen.findByLabelText("Idea or instructions")).toHaveValue(
    "Keep this draft",
  );
  fireEvent.click(screen.getByRole("button", { name: "All automations" }));
  fireEvent.click(
    await screen.findByRole("button", { name: "New automation" }),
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
  await screen.findByText("Research idea");
  const limit = screen.getByRole("spinbutton", {
    name: "Maximum assistant steps",
  });
  fireEvent.change(limit, { target: { value: "1024" } });
  fireEvent.blur(limit);
  expect(limit).toHaveValue(1024);
  fireEvent.change(limit, { target: { value: "5000" } });
  fireEvent.blur(limit);
  expect(limit).toHaveValue(1024);
});
it("leaves no draft behind when an untouched builder is closed and reopened", async () => {
  const dirty = vi.fn();
  const { unmount } = render(
    <TasksPage initialSessionId="session" onDirtyChange={dirty} />,
  );
  await screen.findByText("Research idea");
  fireEvent.click(screen.getByRole("button", { name: "All automations" }));
  await waitFor(() =>
    expect(screen.queryByRole("region", { name: "New automation" })).toBeNull(),
  );
  unmount();
  expect(
    localStorage.getItem("pipeline.automation.review.draft.v1"),
  ).toBeNull();

  render(<TasksPage initialSessionId="session" onDirtyChange={dirty} />);
  await screen.findByText("Research idea");
  expect(screen.queryByText(/Draft restored/)).toBeNull();
  expect(screen.queryByText(/Draft saved on this device/)).toBeNull();
  expect(dirty).not.toHaveBeenCalledWith(true);
});

it("treats a saved draft of untouched defaults from an earlier version as none", async () => {
  const dirty = vi.fn();
  localStorage.setItem(
    "pipeline.automation.review.draft.v1",
    JSON.stringify({
      kind: "review",
      prompt: "",
      profile: "auto-paper-review",
      rounds: 3,
      path: "",
      pristine: true,
      editedChain: null,
      name: template("review", "", "").name,
      inputs: "{}",
      trigger: { kind: "now" },
      session: "session",
      operation: "earlier",
      selectedTemplate: "review",
    }),
  );
  render(<TasksPage initialSessionId="session" onDirtyChange={dirty} />);
  await screen.findByText("Research idea");
  expect(screen.queryByText(/Draft restored/)).toBeNull();
  expect(
    localStorage.getItem("pipeline.automation.review.draft.v1"),
  ).toBeNull();
  expect(dirty).not.toHaveBeenCalledWith(true);
});

it("reports the builder unsaved only when its draft cannot be saved", async () => {
  const dirty = vi.fn();
  render(<TasksPage initialSessionId="session" onDirtyChange={dirty} />);
  await screen.findByText("Research idea");
  const write = localStorage.setItem.bind(localStorage);
  const setItem = vi
    .spyOn(localStorage, "setItem")
    .mockImplementation((key, value) => {
      if (key.startsWith("pipeline.automation.")) throw new Error("full");
      write(key, value);
    });
  try {
    fireEvent.change(screen.getByLabelText("Idea or instructions"), {
      target: { value: "An idea" },
    });
    expect(
      await screen.findByText(/Could not save this draft on this device/),
    ).toBeVisible();
    expect(dirty).toHaveBeenLastCalledWith(true);
    expect(screen.queryByText(/Draft saved on this device/)).toBeNull();
  } finally {
    setItem.mockRestore();
  }
});

it("closes an untouched builder without asking", async () => {
  render(<TasksPage initialSessionId="session" />);
  await screen.findByText("Research idea");
  fireEvent.click(screen.getByRole("button", { name: "All automations" }));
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
  await screen.findByText("No automations running.");
  await user.click(
    await screen.findByRole("button", { name: "New automation" }),
  );
  for (const name of [
    "Review and revise",
    "Follow up",
    "Wait for input",
    "Investigate a question",
    "Discover research projects",
    "Custom steps",
  ]) {
    expect(screen.getByRole("button", { name })).toBeVisible();
  }
  expect(screen.queryByText("No automations running.")).toBeNull();
  expect(
    mocks.invoke.mock.calls.some(([name]) =>
      /^(mission_prepare|task_prepare|discovery_start)$/.test(name),
    ),
  ).toBe(false);
  await user.click(screen.getByRole("button", { name: "All automations" }));
  await user.click(screen.getByRole("tab", { name: "History" }));
  await screen.findByText("No finished automations yet.");
  expect(screen.queryByRole("tab", { name: "Research" })).toBeNull();
  expect(
    screen.queryByRole("button", { name: "+ New research automation" }),
  ).toBeNull();
  await user.click(
    await screen.findByRole("button", { name: "New automation" }),
  );
  await user.click(
    screen.getByRole("button", { name: "Investigate a question" }),
  );
  expect(
    await screen.findByRole("form", { name: "New investigation" }),
  ).toBeVisible();
  for (const section of ["Where", "What", "When", "Limits"])
    expect(screen.getByRole("region", { name: section })).toBeVisible();
  expect(screen.getByText("Tools and review")).toBeVisible();
  expect(
    screen.queryByRole("region", { name: "Research automation list" }),
  ).toBeNull();
  await user.click(screen.getByRole("button", { name: "Change type" }));
  await user.click(
    screen.getByRole("button", { name: "Discover research projects" }),
  );
  expect(
    await screen.findByRole("form", {
      name: "New discovery",
    }),
  ).toBeVisible();
  expect(screen.getByRole("radio", { name: /I’ll choose/ })).toBeChecked();
});

it("opens the selected regular template directly and prepares it from the shared chooser", async () => {
  const user = (await import("@testing-library/user-event")).default.setup();
  render(<TasksPage />);
  await user.click(
    await screen.findByRole("button", { name: "New automation" }),
  );
  await user.click(screen.getByRole("button", { name: "Follow up" }));
  await user.click(await screen.findByLabelText("Project conversation"));
  await user.click(
    await screen.findByRole("option", { name: "Research idea" }),
  );
  await user.type(
    screen.getByLabelText("What should happen next?"),
    "Inspect the new results.",
  );
  await user.click(screen.getByRole("button", { name: "Review automation →" }));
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
  await user.click(
    await screen.findByRole("button", { name: "New automation" }),
  );
  await user.click(
    screen.getByRole("button", { name: "Investigate a question" }),
  );
  await user.click(await screen.findByLabelText("Project conversation"));
  await user.click(
    await screen.findByRole("option", { name: "Research idea · Project" }),
  );
  const preview = screen.getByRole("button", {
    name: "Review automation →",
  });
  await waitFor(() => expect(preview).toBeEnabled());
  await user.click(preview);
  expect(
    await screen.findByRole("button", { name: "Start automation" }),
  ).toBeVisible();
  // The review screen shows the prepared plan before anything starts.
  expect(
    screen.getByRole("region", { name: "Review automation" }),
  ).toHaveTextContent("/research/task");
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

it("clears incompatible type and status filters when moving to Schedules", async () => {
  const { rerender } = render(<TasksPage />);
  await screen.findByRole("combobox", { name: "Automation type" });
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
  await waitFor(() =>
    expect(
      screen.getByRole("combobox", { name: "Automation type" }),
    ).toHaveAttribute("data-value", ""),
  );
  expect(
    screen.getByRole("combobox", { name: "Automation status" }),
  ).toHaveAttribute("data-value", "");
});

it("drops a Scheduled status filter when a new automation opens on Active", async () => {
  render(<TasksPage initialView="scheduled" initialSessionId="session" />);
  await screen.findByText("Research idea");
  fireEvent.click(screen.getByRole("button", { name: "All automations" }));
  await choose(
    await screen.findByRole("combobox", { name: "Automation status" }),
    "Enabled",
  );
  fireEvent.click(
    await screen.findByRole("button", { name: "New automation" }),
  );
  fireEvent.click(screen.getByRole("button", { name: "Follow up" }));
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

it("warns on Schedules when the Claude sign-in will end, while a schedule is on", async () => {
  const signIn = {
    ready: true,
    deps: [
      {
        name: "Claude CLI",
        found: true,
        version: "2.1.354",
        path: "",
        required: true,
        hint: "",
        cli_auth_status: "signed_in" as const,
        sign_in_ends: new Date(Date.now() + 2 * 864e5).toISOString(),
      },
    ],
  };
  const check = vi.fn();
  const base = mocks.invoke.getMockImplementation()!;
  let enabled = false;
  mocks.invoke.mockImplementation(async (command: string, args) =>
    command === "task_schedules"
      ? [
          {
            id: "nightly",
            revision: 1,
            name: "Nightly check",
            enabled,
            trigger: {
              kind: "calendar",
              time: "02:00",
              weekdays: [1],
              timezone: "UTC",
            },
            nextDueAt: Math.floor(Date.now() / 1000) + 3600,
            blockingRun: null,
            pendingEvent: null,
            scope: run.scope,
            chain: run.chain,
          },
        ]
      : base(command, args),
  );
  const page = () => (
    <TasksPage
      initialView="scheduled"
      dependencies={signIn}
      onCheckDependencies={check}
    />
  );
  const paused = render(page());
  await screen.findByText("Nightly check");
  expect(screen.queryByText(/Your Claude sign-in/)).toBeNull();
  paused.unmount();
  enabled = true;
  render(page());
  expect(await screen.findByText(/Your Claude sign-in ends on/)).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Check again" }));
  expect(check).toHaveBeenCalledOnce();
});
