import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import TasksPage from "../TasksPage";
import { newDiscovery, type DiscoveryRun } from "../../lib/discoveryClient";
import type { AutomationSummary } from "../../lib/automationClient";

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  confirm: vi.fn(),
  listeners: new Map<string, () => void>(),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.invoke }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (event, callback) => {
    mocks.listeners.set(event, callback);
    return () => mocks.listeners.delete(event);
  }),
}));
vi.mock("../DialogService", async (original) => ({
  ...(await original<typeof import("../DialogService")>()),
  confirmDialog: mocks.confirm,
}));

const GONE = "This automation was deleted.";
const discovery: DiscoveryRun = {
  id: "old-discovery",
  revision: 5,
  definition: { ...newDiscovery(), prompt: "Sales tax returns" },
  state: "exhausted",
  reason: "The time limit passed while this run needed you.",
  phase: { kind: "orient" },
  phaseLabel: "Planning proposals",
  candidateCount: 0,
  orientation: null,
  selection: null,
  selectionHash: null,
  selected: [],
  ranking: [],
  actionsReserved: 1,
  activeSeconds: 0,
  deadlineAt: 1,
  activeChild: null,
  workspaceId: "project",
  sourceSessionId: "source",
  papers: [],
};
const row = (
  id: string,
  kind: AutomationSummary["kind"],
  name: string,
  state: string,
): AutomationSummary => ({
  id,
  kind,
  name,
  state,
  reason: null,
  updatedAt: 1,
  dueAt: null,
});
let history: AutomationSummary[];
let active: AutomationSummary[];
let refusal: string | null;

const calls = (name: string) =>
  mocks.invoke.mock.calls.filter(([command]) => command === name);

beforeEach(() => {
  mocks.invoke.mockReset();
  mocks.confirm.mockReset();
  mocks.confirm.mockResolvedValue(true);
  mocks.listeners.clear();
  refusal = null;
  active = [row("busy", "task", "Weekly review", "running")];
  history = [
    row("old-discovery", "discovery", "Sales tax returns", "exhausted"),
    row("old-study", "research", "Mechanism study", "stopped"),
  ];
  mocks.invoke.mockImplementation(async (command, args) => {
    if (command === "automation_list")
      return args.view === "history" ? history : active;
    if (command === "discovery_get") {
      if (!history.some((r) => r.id === args.id)) throw GONE;
      return discovery;
    }
    if (command === "automation_delete") {
      if (refusal) throw refusal;
      history = history.filter((r) => r.id !== args.id);
      return null;
    }
    if (command === "task_background") return false;
    if (command === "automation_usage" || command === "discovery_activity")
      return null;
    return [];
  });
});

async function openHistory() {
  const user = userEvent.setup();
  render(<TasksPage initialView="history" />);
  await screen.findByRole("button", { name: /Sales tax returns/ });
  return user;
}

it("deletes a discovery from its details once confirmed, and closes them", async () => {
  const user = await openHistory();
  await user.click(screen.getByRole("button", { name: /Sales tax returns/ }));
  const detail = await screen.findByRole("region", {
    name: "Discovery progress",
  });
  expect(within(detail).queryByRole("button", { name: "Stop" })).toBeNull();
  mocks.confirm.mockResolvedValueOnce(false);
  await user.click(within(detail).getByRole("button", { name: "Delete…" }));
  expect(mocks.confirm).toHaveBeenCalledWith(
    expect.stringContaining("deleted permanently"),
    expect.objectContaining({
      title: "Delete the discovery “Sales tax returns”?",
      destructive: true,
    }),
  );
  expect(calls("automation_delete")).toHaveLength(0);
  expect(detail).toBeVisible();

  await user.click(within(detail).getByRole("button", { name: "Delete…" }));
  await waitFor(() =>
    expect(
      screen.queryByRole("region", { name: "Discovery progress" }),
    ).toBeNull(),
  );
  expect(calls("automation_delete")).toEqual([
    ["automation_delete", { kind: "discovery", id: "old-discovery" }],
  ]);
  await waitFor(() =>
    expect(
      screen.queryByRole("button", { name: /Sales tax returns/ }),
    ).toBeNull(),
  );
  expect(screen.getByRole("button", { name: /Mechanism study/ })).toBeVisible();
  expect(screen.queryByRole("alert")).toBeNull();
});

it("deletes from a History row’s right-click menu and shows why it could not", async () => {
  const user = await openHistory();
  const study = screen.getByRole("button", { name: /Mechanism study/ });
  const choose = async () => {
    await user.pointer({ keys: "[MouseRight]", target: study });
    await user.click(await screen.findByRole("menuitem", { name: "Delete…" }));
    // An investigation's kept methods are offered to later ones.
    expect(mocks.confirm).toHaveBeenLastCalledWith(
      expect.stringContaining("methods you kept from it"),
      expect.objectContaining({ title: "Delete “Mechanism study”?" }),
    );
  };
  refusal = "A step is still stopping. Try again in a moment.";
  await choose();
  expect(await screen.findByRole("alert")).toHaveTextContent(refusal);
  expect(study).toBeVisible();

  // Another window got there first: that is what was asked for.
  refusal = GONE;
  history = history.filter((r) => r.id !== "old-study");
  await user.click(screen.getByRole("button", { name: "Dismiss" }));
  await choose();
  await waitFor(() =>
    expect(
      screen.queryByRole("button", { name: /Mechanism study/ }),
    ).toBeNull(),
  );
  expect(screen.queryByRole("alert")).toBeNull();
});

it("offers a running automation’s controls on right-click, but no delete", async () => {
  const conversation = vi.fn();
  const user = userEvent.setup();
  const read = {
    id: "busy",
    revision: 7,
    name: "Weekly review",
    state: "running",
    scope: { sessionId: "chat" },
  };
  const base = mocks.invoke.getMockImplementation()!;
  mocks.invoke.mockImplementation(async (command, args) =>
    command === "task_get" || command === "task_control"
      ? read
      : base(command, args),
  );
  render(<TasksPage onConversation={conversation} />);
  const running = await screen.findByRole("button", { name: /Weekly review/ });
  const choose = async (name: string) => {
    await user.pointer({ keys: "[MouseRight]", target: running });
    const item = await screen.findByRole("menuitem", { name });
    await waitFor(() => expect(item).toBeEnabled());
    expect(
      screen.getAllByRole("menuitem").map((entry) => entry.textContent),
    ).toEqual(["Open", "Pause", "Stop", "Open conversation"]);
    await user.click(item);
  };
  await choose("Open conversation");
  expect(conversation).toHaveBeenCalledWith("chat");
  await choose("Pause");
  // The row knows neither the revision nor the scope, so the run is read first.
  await waitFor(() =>
    expect(calls("task_control")).toEqual([
      ["task_control", { id: "busy", revision: 7, action: "pause" }],
    ]),
  );
  mocks.confirm.mockResolvedValueOnce(false);
  await choose("Stop");
  expect(mocks.confirm).toHaveBeenLastCalledWith(
    expect.any(String),
    expect.objectContaining({ title: "Stop “Weekly review”?" }),
  );
  expect(calls("task_control")).toHaveLength(1);
  expect(
    screen.queryByRole("region", { name: "Automation details" }),
  ).toBeNull();
});

it("closes the details of an automation deleted elsewhere", async () => {
  render(
    <TasksPage initialView="history" initialDiscoveryId="old-discovery" />,
  );
  await screen.findByRole("region", { name: "Discovery progress" });
  history = history.filter((r) => r.id !== "old-discovery");
  act(() => mocks.listeners.get("discovery:changed")!());
  await waitFor(() =>
    expect(
      screen.queryByRole("region", { name: "Discovery progress" }),
    ).toBeNull(),
  );
  expect(screen.queryByRole("alert")).toBeNull();
});
