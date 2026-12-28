import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import TasksPage from "../TasksPage";
import { newMission, type Mission } from "../../lib/missionClient";
import { newDiscovery, type DiscoveryRun } from "../../lib/discoveryClient";
import type { AutomationSummary } from "../../lib/automationClient";
const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  listeners: new Map<string, () => void>(),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.invoke }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (event, callback) => {
    mocks.listeners.set(event, callback);
    return () => mocks.listeners.delete(event);
  }),
}));
vi.mock("../ReportViewer", () => ({ default: () => null }));
const scope = {
  sessionId: "source",
  workspaceId: "project",
  runtimeRoot: "/research",
  profiles: {},
  checks: {},
};
const investigation: Mission = {
  id: "shared-id",
  revision: 1,
  definition: { ...newMission(), name: "Mechanism investigation" },
  state: "running",
  reason: "Checking assumptions",
  sourceSessionId: "source",
  workspaceId: "project",
  scope,
  plannerScope: scope,
  challengerScope: scope,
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
  createdAt: 1,
  updatedAt: 3,
  deadlineAt: null,
  dueAt: null,
  brief: "",
  attentionCount: 0,
  changes: [],
};
const discovery: DiscoveryRun = {
  id: "shared-id",
  revision: 2,
  definition: { ...newDiscovery(), prompt: "Fiscal policy proposals" },
  state: "running",
  reason: "Comparing questions",
  phase: { kind: "orient" },
  phaseLabel: "Planning proposals",
  candidateCount: 0,
  orientation: null,
  selection: null,
  selectionHash: null,
  selected: [],
  ranking: [],
  actionsReserved: 0,
  activeSeconds: 0,
  deadlineAt: 9999999999,
  activeChild: null,
  workspaceId: "project",
  sourceSessionId: "source",
  papers: [],
};
const rows: AutomationSummary[] = [
  {
    id: "shared-id",
    kind: "research",
    name: investigation.definition.name,
    state: "running",
    reason: "Checking assumptions",
    updatedAt: 3,
    dueAt: null,
  },
  {
    id: "shared-id",
    kind: "discovery",
    name: discovery.definition.prompt,
    state: "running",
    reason: "Comparing questions",
    updatedAt: 2,
    dueAt: null,
  },
  {
    id: "task-one",
    kind: "task",
    name: "Follow up on results",
    state: "queued",
    reason: null,
    updatedAt: 1,
    dueAt: null,
    template: "followUp",
  },
];
beforeEach(() => {
  mocks.invoke.mockReset();
  mocks.listeners.clear();
  mocks.invoke.mockImplementation(async (command, args) => {
    if (command === "task_storage_issues") return [];
    if (command === "automation_list")
      return args.view === "history"
        ? rows.map((r) => ({
            ...r,
            state: r.kind === "task" ? "finished" : "completed",
          }))
        : rows;
    if (command === "task_background") return false;
    if (command === "mission_get") return investigation;
    if (command === "discovery_get") return discovery;
    if (command === "discovery_control")
      return { ...discovery, state: "paused", revision: 3 };
    if (
      command === "task_schedules" ||
      command === "mission_events" ||
      command === "discovery_events"
    )
      return [];
    throw new Error(`Unexpected ${command}`);
  });
});

it("lists all automation kinds together and routes equal IDs to their own detail and control commands", async () => {
  const user = userEvent.setup();
  render(<TasksPage />);
  await screen.findByRole("button", { name: /Mechanism investigation/ });
  const views = screen.getByRole("tablist", { name: "Automations view" });
  expect(
    within(views)
      .getAllByRole("tab")
      .map((tab) => tab.textContent),
  ).toEqual(["Active", "History"]);
  expect(
    screen.getByRole("button", { name: /Fiscal policy proposals/ }),
  ).toHaveTextContent("Discovery");
  // A step automation reads as the starting point it was made from.
  expect(
    screen.getByRole("button", { name: /Follow up on results/ }),
  ).toHaveTextContent("Follow-up");
  await user.click(
    screen.getByRole("button", { name: /Mechanism investigation/ }),
  );
  expect(
    await screen.findByRole("region", { name: "Investigation details" }),
  ).toBeVisible();
  expect(mocks.invoke).toHaveBeenCalledWith("mission_get", { id: "shared-id" });
  await user.click(
    screen.getByRole("button", { name: /Fiscal policy proposals/ }),
  );
  const detail = await screen.findByRole("region", {
    name: "Discovery progress",
  });
  // The detail is titled by its topic, not by a generic mode name.
  expect(
    within(detail).getByRole("heading", { level: 2 }),
  ).not.toHaveTextContent(/^Discovery —/);
  expect(
    screen.queryByRole("region", { name: "Investigation details" }),
  ).toBeNull();
  await user.click(within(detail).getByRole("button", { name: "Pause" }));
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith("discovery_control", {
      id: "shared-id",
      revision: 2,
      action: "pause",
    }),
  );
  expect(
    mocks.invoke.mock.calls.some(
      ([command]) =>
        command === "task_control" || command === "mission_control",
    ),
  ).toBe(false);
});

it("includes research results in History and requests only schedules on Schedules", async () => {
  const user = userEvent.setup();
  const { rerender } = render(<TasksPage />);
  await screen.findByRole("button", { name: /Mechanism investigation/ });
  await user.click(screen.getByRole("tab", { name: "History" }));
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith("automation_list", {
      view: "history",
      offset: 0,
    }),
  );
  // Every kind uses the shared status words, as the Dashboard does.
  expect(
    screen.getByRole("button", { name: /Mechanism investigation/ }),
  ).toHaveTextContent("Finished");
  expect(
    screen.getByRole("button", { name: /Fiscal policy proposals/ }),
  ).toHaveTextContent("Finished");
  rerender(<TasksPage entryRequest={1} initialView="scheduled" />);
  await screen.findByText("No schedules yet.");
  expect(mocks.invoke).toHaveBeenCalledWith("task_schedules");
  expect(mocks.invoke).not.toHaveBeenCalledWith(
    "automation_list",
    expect.objectContaining({ view: "scheduled" }),
  );
});

it("retains access to the previous page when the next page is empty", async () => {
  const handler = mocks.invoke.getMockImplementation()!;
  mocks.invoke.mockImplementation((command, args) =>
    command === "automation_list"
      ? Promise.resolve(
          args.offset
            ? []
            : Array.from({ length: 50 }, (_, i) => ({
                ...rows[0],
                id: `run-${i}`,
                name: `Investigation ${i}`,
              })),
        )
      : handler(command, args),
  );
  const user = userEvent.setup();
  render(<TasksPage />);
  await user.click(await screen.findByRole("button", { name: "Next" }));
  expect(await screen.findByText("No more automations.")).toBeVisible();
  expect(mocks.invoke).toHaveBeenCalledWith("automation_list", {
    view: "active",
    offset: 50,
  });
  await user.click(screen.getByRole("button", { name: "Previous" }));
  expect(await screen.findByText("Investigation 0")).toBeVisible();
});

it("opens discovery links without a Research tab and refreshes the detail on task events", async () => {
  render(<TasksPage initialDiscoveryId="shared-id" />);
  await screen.findByRole("region", { name: "Discovery progress" });
  expect(mocks.invoke).toHaveBeenCalledWith("discovery_get", {
    id: "shared-id",
  });
  expect(screen.queryByRole("tab", { name: "Research" })).toBeNull();
  const handler = mocks.invoke.getMockImplementation()!;
  mocks.invoke.mockImplementation((command, args) =>
    command === "discovery_get"
      ? Promise.resolve({
          ...discovery,
          revision: 3,
          phaseLabel: "Drafting selected projects",
        })
      : handler(command, args),
  );
  act(() => mocks.listeners.get("tasks:changed")?.());
  expect(await screen.findByText("Drafting selected projects")).toBeVisible();
});

it("preserves research details when a background refresh fails", async () => {
  render(<TasksPage initialDiscoveryId="shared-id" />);
  await screen.findByRole("region", { name: "Discovery progress" });
  const handler = mocks.invoke.getMockImplementation()!;
  mocks.invoke.mockImplementation((command, args) =>
    command === "discovery_get"
      ? Promise.reject(new Error("Could not read discovery"))
      : handler(command, args),
  );
  act(() => mocks.listeners.get("discovery:changed")?.());
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Could not read discovery",
  );
  expect(
    screen.getByRole("region", { name: "Discovery progress" }),
  ).toBeVisible();
});

it("ignores an older detail response after selecting a different automation kind", async () => {
  let resolve!: (value: DiscoveryRun) => void;
  const handler = mocks.invoke.getMockImplementation()!;
  mocks.invoke.mockImplementation((command, args) =>
    command === "discovery_get"
      ? new Promise<DiscoveryRun>((done) => {
          resolve = done;
        })
      : handler(command, args),
  );
  render(<TasksPage />);
  fireEvent.click(
    await screen.findByRole("button", { name: /Fiscal policy proposals/ }),
  );
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith("discovery_get", {
      id: "shared-id",
    }),
  );
  fireEvent.click(
    screen.getByRole("button", { name: /Mechanism investigation/ }),
  );
  await screen.findByRole("region", { name: "Investigation details" });
  await act(async () => resolve(discovery));
  expect(
    screen.getByRole("region", { name: "Investigation details" }),
  ).toBeVisible();
  expect(
    screen.queryByRole("region", { name: "Discovery progress" }),
  ).toBeNull();
});

it("filters by a project chosen from a menu, exactly", async () => {
  const implementation = mocks.invoke.getMockImplementation()!;
  mocks.invoke.mockImplementation((command, args) =>
    command === "workbench_list_workspaces"
      ? Promise.resolve({
          sequence: 1,
          workspaces: [
            { id: "wage-2", name: "Wage II", updatedAt: "2026-12-02" },
            { id: "wage", name: "Wage", updatedAt: "2026-12-01" },
          ],
        })
      : implementation(command, args),
  );
  render(<TasksPage />);
  fireEvent.click(await screen.findByRole("button", { name: "Filters" }));
  const project = await screen.findByRole("combobox", { name: "Project" });
  fireEvent.click(project);
  await screen.findByRole("option", { name: "Wage II" });
  expect(
    screen
      .getAllByRole("option")
      .map((option) => option.getAttribute("data-label")),
  ).toEqual(["All projects", "Wage", "Wage II"]);
  fireEvent.click(screen.getByRole("option", { name: "Wage" }));
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith("automation_list", {
      view: "active",
      offset: 0,
      filters: expect.objectContaining({ workspaceId: "wage", project: "" }),
    }),
  );
});

it("shows one outcome and describes the exact update time on focus", async () => {
  const user = userEvent.setup();
  render(<TasksPage initialView="history" />);
  const row = await screen.findByRole("button", {
    name: /Mechanism investigation/,
  });
  expect(row.textContent?.match(/Finished/g)).toHaveLength(1);
  expect(row.querySelector("time")).toHaveAttribute(
    "datetime",
    new Date(3000).toISOString(),
  );
  act(() => row.focus());
  expect(await screen.findByRole("tooltip")).toHaveTextContent(/19(69|70)/);
  await user.keyboard("{Enter}");
  const pane = await screen.findByRole("region", {
    name: "Investigation details",
  });
  expect(within(pane).getByRole("heading", { level: 2 })).toHaveFocus();
  await user.click(
    within(pane).getByRole("button", { name: "Close investigation details" }),
  );
  expect(row).toHaveFocus();
});

it("immediately withdraws controls and keeps the selected row and title while reading a different kind", async () => {
  const user = userEvent.setup();
  let resolve!: (d: DiscoveryRun) => void;
  const handler = mocks.invoke.getMockImplementation()!;
  mocks.invoke.mockImplementation((cmd, args) =>
    cmd === "discovery_get"
      ? new Promise<DiscoveryRun>((done) => {
          resolve = done;
        })
      : handler(cmd, args),
  );
  render(<TasksPage />);
  await user.click(
    await screen.findByRole("button", { name: /Mechanism investigation/ }),
  );
  await screen.findByRole("region", { name: "Investigation details" });
  const next = screen.getByRole("button", { name: /Fiscal policy proposals/ });
  act(() => next.focus());
  await user.keyboard("{Enter}");
  expect(next).toHaveAttribute("aria-pressed", "true");
  const loading = screen.getByRole("region", { name: "Opening automation" });
  expect(
    within(loading).getByRole("heading", { name: discovery.definition.prompt }),
  ).toHaveFocus();
  expect(within(loading).getByRole("status")).toHaveAttribute(
    "data-reveal-delay",
  );
  expect(screen.queryByRole("button", { name: "Pause" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Stop" })).toBeNull();
  await act(async () => resolve(discovery));
  const progress = await screen.findByRole("region", {
    name: "Discovery progress",
  });
  expect(within(progress).getByRole("heading", { level: 2 })).toHaveFocus();
  await user.click(
    within(progress).getByRole("button", { name: "Close discovery details" }),
  );
  expect(next).toHaveFocus();
});

it("lets a failed read retry inside the pending pane and ignores the result after close", async () => {
  const base = mocks.invoke.getMockImplementation()!;
  let resolve!: (d: Mission) => void;
  let tried = false;
  mocks.invoke.mockImplementation((cmd, args) => {
    if (cmd !== "mission_get") return base(cmd, args);
    if (!tried) {
      tried = true;
      return Promise.reject(new Error("Temporary read problem"));
    }
    return new Promise<Mission>((done) => {
      resolve = done;
    });
  });
  render(<TasksPage />);
  const row = await screen.findByRole("button", {
    name: /Mechanism investigation/,
  });
  fireEvent.click(row);
  const opening = within(
    await screen.findByRole("region", { name: "Opening automation" }),
  );
  expect(await opening.findByRole("alert")).toHaveTextContent(
    "Temporary read problem",
  );
  fireEvent.click(opening.getByRole("button", { name: "Retry" }));
  fireEvent.click(
    opening.getByRole("button", { name: "Close automation details" }),
  );
  expect(row).toHaveFocus();
  await act(async () => resolve(investigation));
  expect(
    screen.queryByRole("region", { name: "Investigation details" }),
  ).toBeNull();
});
