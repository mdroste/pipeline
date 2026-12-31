import { beforeEach, it, expect, vi, afterEach } from "vitest";
import {
  act,
  cleanup,
  render,
  screen,
  within,
  waitFor,
  fireEvent,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import DashboardPage from "./DashboardPage";
import { addToDashboard } from "./AddToDashboard";
import DialogService from "../DialogService";
import { standInForDialogs } from "../../test/dialogElement";
import { defaults, readLayout, tile } from "./layout";
import { router } from "../../lib/router";
import { runRoute } from "./data";
import { appEvents } from "../../lib/appEvents";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async () => () => {}),
}));
standInForDialogs();
const key = "pipeline.dashboard.v1./demo";
const updatedAt = "2026-10-10T12:00:00Z";
const projects = ["Prices", "Credit"].map((name, i) => ({
  id: "p" + i,
  name,
  root: "/" + name,
  updatedAt,
  proposedNotes: i,
  nextTask: i ? null : { id: "a1", title: "Update weights" },
  interruptedEdits: 0,
}));
const discovery = {
  id: "r1",
  kind: "discovery" as const,
  state: "awaitingSelection",
  updatedAt: 1700000000,
  dueAt: null,
  reason: null,
  workspaceId: "p0",
  name: "Menu costs",
  shortlistCount: 3,
};
const conversation = {
  id: "chat",
  title: "Design an instrument",
  updatedAt,
  workspaceId: null,
  archivedAt: null,
};
const task = {
  id: "a1",
  workspaceId: "p0",
  revision: 7,
  updatedAt,
  body: { objective: "Update weights", status: "open" },
};
let items = [task];
beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  router.init({ page: "dashboard" });
  router.setGuard(null);
  items = [task];
  invoke.mockImplementation(async (command, args) => {
    switch (command) {
      case "get_storage_settings":
        return { activeDirectory: "/demo" };
      case "dashboard_library":
        return null;
      case "workbench_project_index":
        return projects;
      case "workbench_project_tasks":
        return {
          records: args.workspaceId === "p0" ? items : [],
          nextCursor: null,
        };
      case "workbench_conversation_index":
        return {
          items: args.workspaceId
            ? []
            : [{ session: conversation, projectName: null }],
          nextCursor: null,
        };
      case "workbench_session_snapshot":
        return { session: { ...conversation, revision: 4 } };
      case "workbench_move_session":
        return {};
      case "automation_list":
        return args.view === "history" || args.filters?.workspaceId === "p1"
          ? []
          : [discovery];
      case "task_schedules":
        return [
          {
            id: "schedule",
            enabled: true,
            scope: { workspaceId: "p0" },
            trigger: { kind: "calendar" },
            nextDueAt: 2000000000,
            name: "Repeat checks",
          },
        ];
      case "dashboard_connections":
        if (args.change.action === "save")
          return [
            {
              ...args.change,
              address: undefined,
              label: "team/paper",
              id: "source-1",
              provider: "GitHub",
              projects: {},
            },
          ];
        return [];
      case "dashboard_feed":
        return JSON.stringify({
          rows: [
            {
              number: 8,
              title: "Link replication script",
              html_url: "https://github.com/team/paper/issues/8",
            },
          ],
          more: true,
        });
      case "workbench_project_folders":
        return [
          { id: args.workspaceId, name: "Paper", main: true, root: "/p" },
        ];
      case "workbench_project_since":
      case "workbench_project_history":
        return {
          commits: [
            {
              sha: "abc",
              date: updatedAt,
              subject: "Update Table 3",
              author: "Lisa",
              files: [{ path: "main.tex", added: 2, removed: 0 }],
            },
          ],
        };
      case "workbench_project_mutate":
        if (args.request.action === "updateTask") items = [];
        return task;
      case "workbench_codex_account_state":
        return { status: "chatgpt", email: null, planType: null };
      case "workbench_claude_rate_limits":
        return null;
      case "list_runs":
        return [{ input_tokens: 930, output_tokens: 70 }];
      default:
        throw Error(command);
    }
  });
});
afterEach(cleanup);
const button = (name: string | RegExp) => screen.getByRole("button", { name });
it("opens a meeting brief on demand without visiting a project", async () => {
  const { user } = await mount();
  await user.click(button(/Add meeting/));
  await user.type(screen.getByLabelText("Meeting title"), "Coauthor call");
  await user.click(screen.getByRole("combobox", { name: "Meeting project" }));
  await user.click(screen.getByRole("option", { name: "Prices" }));
  fireEvent.change(screen.getByLabelText("Starts"), {
    target: { value: "2033-05-05T09:30" },
  });
  await user.click(button("Add meeting"));
  expect(invoke.mock.calls.map((c) => c[0])).not.toContain(
    "workbench_project_since",
  );
  await user.click(button(/Coauthor call/));
  expect(await screen.findByText("Update Table 3")).toBeVisible();
  expect(invoke).toHaveBeenCalledWith(
    "workbench_project_since",
    expect.objectContaining({ workspaceId: "p0" }),
  );
  expect(router.route.page).toBe("dashboard");
  await user.click(button("Remove from schedule"));
  expect(screen.queryByText("Coauthor call")).toBeNull();
});
it("keeps the meeting prep project through background refreshes", async () => {
  const { user } = await mount();
  await user.click(button(/Add meeting/));
  await user.type(screen.getByLabelText("Meeting title"), "Seminar");
  await user.click(screen.getByRole("combobox", { name: "Meeting project" }));
  await user.click(screen.getByRole("option", { name: "No project" }));
  fireEvent.change(screen.getByLabelText("Starts"), {
    target: { value: "2033-05-05T09:30" },
  });
  await user.click(button("Add meeting"));
  await user.click(button(/Seminar/));
  const prep = screen.getByRole("combobox", { name: "Prepare for meeting" });
  await user.click(prep);
  await user.click(screen.getByRole("option", { name: "Prices" }));
  expect(await screen.findByText("Update Table 3")).toBeVisible();
  const reads = () =>
    invoke.mock.calls.filter((c) => c[0] === "workbench_project_since").length;
  const before = reads();

  await act(async () => {
    appEvents.emit("project-notes-changed", { workspaceId: "p0" });
  });

  await waitFor(() => expect(reads()).toBeGreaterThan(before));
  expect(
    screen.getByRole("combobox", { name: "Prepare for meeting" }),
  ).toHaveTextContent("Prices");
  expect(screen.getByText("Update Table 3")).toBeVisible();
});
it("connects an issue list for the session without persisting the source link", async () => {
  const { user } = await mount();
  await fromMenu(user, "Show sources");
  const address = "https://github.com/team/paper";
  fireEvent.change(screen.getByLabelText("Source link"), {
    target: { value: address },
  });
  const remember = screen.getByRole("checkbox", {
    name: "Remember on this computer",
  });
  expect(remember).toBeChecked();
  await user.click(remember);
  await user.click(button("Connect"));
  expect(invoke).toHaveBeenCalledWith("dashboard_connections", {
    change: expect.objectContaining({
      action: "save",
      remember: false,
      address,
    }),
  });
  expect(invoke).toHaveBeenCalledWith("dashboard_feed", { id: "source-1" });
  expect(await screen.findByText("Link replication script")).toBeVisible();
  expect(JSON.stringify(localStorage)).not.toContain(address);
  await user.click(button("Manage"));
  await user.click(button("Disconnect"));
  await user.click(button("Disconnect source"));
  expect(screen.queryByText("Link replication script")).toBeNull();
});
it("leaves an unreadable plan intact while loading the rest of the view", async () => {
  localStorage.setItem(key + ".plan", "broken");
  await mount();
  expect(screen.getByRole("alert")).toHaveTextContent(
    /Couldn.t read the local schedule/,
  );
  expect(localStorage.getItem(key + ".plan")).toBe("broken");
});
it("opens Customize on New papers, and Sources, from sections still to set up", async () => {
  const layout = defaults();
  layout.views[0].tiles.push(tile("papers"), tile("tasks"));
  localStorage.setItem(key, JSON.stringify(layout));
  const { user } = await mount();
  await user.click(button("Connect a source"));
  expect(
    screen.getByRole("region", { name: "Dashboard sources" }),
  ).toBeVisible();
  await user.click(button("Choose search terms"));
  expect(
    within(screen.getByRole("complementary", { name: "Customize" })).getByRole(
      "textbox",
      { name: "Search terms" },
    ),
  ).toBeVisible();
});
it("creates an action item in a chosen project via the native operation", async () => {
  const { user } = await mount();
  await user.click(button(/Add action item/));
  await user.click(
    screen.getByRole("combobox", { name: "Project for action item" }),
  );
  await user.click(screen.getByRole("option", { name: "Credit" }));
  await user.type(screen.getByLabelText("Action item"), "Check deflator");
  await user.click(button("Add action item"));
  expect(invoke).toHaveBeenCalledWith(
    "workbench_project_mutate",
    expect.objectContaining({
      request: expect.objectContaining({
        workspaceId: "p1",
        action: "createTask",
        objective: "Check deflator",
      }),
    }),
  );
});
/** Open the header's "⋯" menu and choose an item. */
const fromMenu = async (
  user: ReturnType<typeof userEvent.setup>,
  name: string,
) => {
  await user.click(button("More actions"));
  await user.click(screen.getByRole("menuitem", { name }));
};
const mount = async () => {
  const onConversation = vi.fn();
  const view = render(
    <DialogService>
      <DashboardPage onConversation={onConversation} />
    </DialogService>,
  );
  await screen.findByText("Update weights");
  return { view, onConversation, user: userEvent.setup() };
};
it("reads lightweight sources and opens the owning conversation and discovery run", async () => {
  const { onConversation, user } = await mount();
  expect(screen.getByText(/3 shortlisted/)).toBeVisible();
  expect(screen.getByText("Repeat checks")).toBeVisible();
  expect(invoke.mock.calls.map((c) => c[0])).not.toContain(
    "workbench_project_history",
  );
  expect(invoke.mock.calls.map((c) => c[0])).not.toContain(
    "workbench_project_home",
  );
  await user.click(button(/^Design an instrument/));
  expect(onConversation).toHaveBeenCalledWith("chat");
  await user.click(button(/Choose ideas to develop/));
  expect(router.route).toMatchObject({ page: "tasks", discoveryId: "r1" });
  expect(runRoute({ ...discovery, kind: "research" }, true)).toEqual({
    page: "tasks",
    investigationId: "r1",
    view: "history",
  });
});
it("shares commit entries across projects and distinguishes account allowance from review totals", async () => {
  const { user } = await mount();
  await user.click(screen.getByRole("tab", { name: "Recent work" }));
  await screen.findByText("Update Table 3");
  await waitFor(() =>
    expect(screen.getByText(/Prices, Credit · Lisa/)).toBeVisible(),
  );
  expect(screen.getByText("See usage in ChatGPT")).toBeVisible();
  expect(screen.getByText("1k tokens")).toBeVisible();
  const commit = button(/Update Table 3/);
  expect(commit).toHaveAttribute("aria-expanded", "false");
  await user.click(commit);
  expect(commit).toHaveAttribute("aria-expanded", "true");
  await user.click(button(/main.tex/));
  expect(router.route).toMatchObject({ projectId: "p0", file: "main.tex" });
});
it("arranges a copy of every view, cancels it, then saves a duplicated view", async () => {
  const { view, user } = await mount();
  await user.click(button("Customize"));
  await user.click(button("Remove Schedule"));
  await user.click(button("Cancel"));
  expect(screen.getByText("Repeat checks")).toBeVisible();
  await fromMenu(user, "Duplicate view");
  const input = screen.getByRole("textbox", { name: "View name" });
  await user.clear(input);
  await user.type(input, "Monday");
  await user.click(screen.getByRole("tab", { name: "Section" }));
  await user.click(button("Select Schedule"));
  await user.click(button("Earlier"));
  await user.click(screen.getByRole("tab", { name: "Add section" }));
  await user.click(button("Add Conversations"));
  await user.click(button("Save layout"));
  expect(screen.getAllByRole("region", { name: "Conversations" })).toHaveLength(
    2,
  );
  const layout = readLayout(key);
  expect(layout.views[3].tiles.map((t) => t.kind)).toEqual([
    "schedule",
    "chats",
    "attention",
    "chats",
    "actions",
  ]);
  view.unmount();
  render(<DashboardPage onConversation={vi.fn()} />);
  expect(await screen.findByRole("tab", { name: "Monday" })).toHaveAttribute(
    "aria-selected",
    "true",
  );
});
it("resizes a section from the size grid and the corner handle", async () => {
  const { user } = await mount();
  await user.click(button("Customize"));
  await user.click(button("Full width, 2 rows"));
  expect(button("Full width, 2 rows")).toHaveAttribute("aria-pressed", "true");
  button(/^Resize Needs you/).focus();
  await user.keyboard("{ArrowLeft}{ArrowDown}");
  expect(button("Half width, 3 rows")).toHaveAttribute("aria-pressed", "true");
  await user.click(button("Save layout"));
  expect(readLayout(key).views[0].tiles[0]).toMatchObject({
    kind: "attention",
    wide: false,
    rows: 10,
  });
});
it("moves a section as it is dragged over another", async () => {
  const { user } = await mount();
  await user.click(button("Customize"));
  const target = screen.getByRole("region", { name: "Conversations" });
  const find = vi.fn(() => target);
  Object.defineProperty(document, "elementFromPoint", {
    configurable: true,
    value: find,
  });
  try {
    fireEvent.pointerDown(button("Select Needs you"), {
      button: 0,
      clientX: 10,
      clientY: 10,
    });
    fireEvent.pointerMove(window, { clientX: 40, clientY: 240 });
    fireEvent.pointerUp(window);
  } finally {
    delete (document as { elementFromPoint?: unknown }).elementFromPoint;
  }
  expect(find).toHaveBeenCalled();
  await user.click(button("Save layout"));
  expect(readLayout(key).views[0].tiles.map((t) => t.kind)).toEqual([
    "schedule",
    "chats",
    "attention",
    "actions",
  ]);
});
it("saves the No project list and query and keeps it pinned through project switches", async () => {
  await addToDashboard({ kind: "chats", scope: "unfiled", query: "Design" });
  expect(localStorage.getItem(key)).toBeTruthy();
  const { user } = await mount();
  await user.click(
    screen.getByRole("combobox", { name: "Dashboard projects" }),
  );
  await user.click(screen.getByRole("option", { name: "Credit" }));
  await waitFor(() => expect(screen.queryByText("Update weights")).toBeNull());
  expect(screen.getByText("Design an instrument")).toBeVisible();
  expect(invoke).toHaveBeenCalledWith(
    "workbench_conversation_index",
    expect.objectContaining({
      query: "Design",
      unfiled: true,
      workspaceId: null,
    }),
  );
  expect(invoke).toHaveBeenCalledWith(
    "automation_list",
    expect.objectContaining({
      filters: expect.objectContaining({
        workspaceId: "p1",
        attentionOnly: true,
      }),
    }),
  );
});
it("files a conversation with a fresh optimistic revision", async () => {
  const { user } = await mount();
  await user.click(button(/Move to project/));
  const dialog = await screen.findByRole("dialog");
  await user.click(within(dialog).getByRole("button", { name: /Move/ }));
  await waitFor(() =>
    expect(invoke).toHaveBeenCalledWith(
      "workbench_move_session",
      expect.objectContaining({
        request: expect.objectContaining({
          workspaceId: "p0",
          expectedRevision: 4,
          sessionId: "chat",
        }),
      }),
    ),
  );
});
it("keeps a deadline and a work block independent, then completes the native task", async () => {
  const own = {
    id: "d1",
    projectId: "all",
    title: "NSF report",
    at: 2000000000000,
    kind: "grant",
  };
  localStorage.setItem(
    key + ".plan",
    JSON.stringify({ blocks: [], due: {}, deadlines: [own] }),
  );
  const { user } = await mount();
  await user.click(button("Plan Update weights"));
  fireEvent.change(screen.getByLabelText("Due"), {
    target: { value: "2032-02-10T10:00" },
  });
  fireEvent.change(screen.getByLabelText("Add work block"), {
    target: { value: "2032-02-08T14:00" },
  });
  await user.click(button("Save"));
  expect(JSON.parse(localStorage.getItem(key + ".plan")!).deadlines).toEqual([
    own,
  ]);
  const schedule = within(screen.getByRole("region", { name: "Schedule" }));
  expect(await schedule.findByText("Prices · Due")).toBeVisible();
  expect(schedule.getByText("Prices · Work block")).toBeVisible();
  await user.click(
    screen.getByRole("checkbox", { name: "Complete Update weights" }),
  );
  await waitFor(() =>
    expect(invoke).toHaveBeenCalledWith(
      "workbench_project_mutate",
      expect.objectContaining({
        request: expect.objectContaining({
          workspaceId: "p0",
          taskId: "a1",
          expectedRevision: 7,
          status: "completed",
        }),
      }),
    ),
  );
  await waitFor(() => expect(schedule.queryByText("Prices · Due")).toBeNull());
});
it("does not silently fall back to all projects when a saved scope disappears", async () => {
  const data = defaults();
  data.views[0].projects = ["gone"];
  localStorage.setItem(key, JSON.stringify(data));
  render(<DashboardPage onConversation={vi.fn()} />);
  await screen.findByText(/Some selected projects are unavailable/);
  expect(invoke.mock.calls.map((c) => c[0])).not.toContain(
    "workbench_conversation_index",
  );
});
it("names a deleted project instead of showing its ID", async () => {
  const gone = "7b0c4d1e-5f2a-4c3b-9d8e-1a2b3c4d5e6f";
  const data = defaults();
  data.views[0].projects = [gone];
  data.views[0].tiles = data.views[0].tiles.map((t) =>
    t.kind === "chats" ? { ...t, scope: gone } : t,
  );
  localStorage.setItem(key, JSON.stringify(data));
  render(<DashboardPage onConversation={vi.fn()} />);
  await screen.findByText(/Some selected projects are unavailable/);
  expect(
    screen.getByRole("combobox", { name: "Dashboard projects" }),
  ).toHaveTextContent("Unavailable project");
  expect(
    screen.getByRole("combobox", { name: "Conversations scope" }),
  ).toHaveTextContent("Unavailable project");
  expect(document.body).not.toHaveTextContent(gone);
});
it("moves focus into the layout editor and back to Customize", async () => {
  const { user } = await mount();
  await user.click(button("Customize"));
  expect(screen.getByRole("tab", { name: "Section" })).toHaveFocus();
  await user.click(button("Cancel"));
  expect(button("Customize")).toHaveFocus();

  await fromMenu(user, "New view");
  const name = screen.getByRole("textbox", { name: "View name" });
  expect(name).toHaveFocus();
  await user.clear(name);
  await user.type(name, "Grants");
  await user.click(screen.getByRole("tab", { name: "Add section" }));
  await user.click(button("Add Conversations"));
  await user.click(button("Save layout"));
  expect(button("Customize")).toHaveFocus();
});
it("refreshes on return at most once a minute and reads allowances at most every five minutes", async () => {
  const { user } = await mount();
  await user.click(screen.getByRole("tab", { name: "Recent work" }));
  expect(await screen.findByText("See usage in ChatGPT")).toBeVisible();
  const count = (command: string) =>
    invoke.mock.calls.filter((c) => c[0] === command).length;
  const reads = () => ({
    history: count("list_runs"),
    claude: count("workbench_claude_rate_limits"),
  });
  await waitFor(() => expect(reads().history).toBeGreaterThan(0));
  const start = reads();
  const realNow = Date.now();
  let later = 0;
  const now = vi.spyOn(Date, "now").mockImplementation(() => realNow + later);
  const focus = () =>
    act(async () => {
      window.dispatchEvent(new Event("focus"));
    });
  try {
    // Switching back right away leaves every tile as it is.
    later = 30_000;
    await focus();
    expect(reads()).toEqual(start);
    // After a minute, data reads again, but allowances wait longer.
    later = 61_000;
    await focus();
    await waitFor(() => expect(reads().history).toBe(start.history + 1));
    expect(reads().claude).toBe(start.claude);
    later = 5 * 60_000 + 1_000;
    await focus();
    await waitFor(() => expect(reads().claude).toBe(start.claude + 1));
    // Refresh reads everything at once.
    const before = reads();
    await fromMenu(user, "Refresh");
    await waitFor(() =>
      expect(reads()).toEqual({
        history: before.history + 1,
        claude: before.claude + 1,
      }),
    );
  } finally {
    now.mockRestore();
  }
});
it("refreshes once for a burst of conversation events", async () => {
  const { user } = await mount();
  await user.click(screen.getByRole("tab", { name: "Recent work" }));
  expect(await screen.findByText("See usage in ChatGPT")).toBeVisible();
  const reads = () => invoke.mock.calls.filter((c) => c[0] === "list_runs");
  await waitFor(() => expect(reads().length).toBeGreaterThan(0));
  const before = reads().length;
  const claude = () =>
    invoke.mock.calls.filter((c) => c[0] === "workbench_claude_rate_limits")
      .length;
  const allowances = claude();
  act(() => {
    appEvents.emit("conversations-changed", {});
    appEvents.emit("project-notes-changed", { workspaceId: "p0" });
    appEvents.emit("conversations-changed", {});
  });
  expect(reads()).toHaveLength(before);
  await waitFor(() => expect(reads()).toHaveLength(before + 1));
  await act(() => new Promise((done) => setTimeout(done, 600)));
  expect(reads()).toHaveLength(before + 1);
  expect(claude()).toBe(allowances);
});
it("keeps saved views as tabs however many there are", async () => {
  const data = defaults();
  expect(data.views.map((v) => v.name)).toEqual([
    "Today",
    "Recent work",
    "Automations",
  ]);
  for (const name of ["Grant applications and reports", "Teaching", "Refs"])
    data.views.push({ id: name, name, projects: [], tiles: [] });
  localStorage.setItem(key, JSON.stringify(data));
  const { user } = await mount();
  expect(screen.getAllByRole("tab")).toHaveLength(6);
  expect(screen.queryByRole("combobox", { name: "Saved views" })).toBeNull();
  await user.click(screen.getByRole("tab", { name: "Teaching" }));
  expect(readLayout(key).active).toBe("Teaching");
  expect(screen.getByRole("tabpanel", { name: "Teaching" })).toBeVisible();
});

it("fits a new Today and preserves a saved grid, tab names and pins on Cancel", async () => {
  const first = await mount();
  expect(first.view.container.querySelector(".dash-grid")).toHaveAttribute(
    "data-fit",
  );
  first.view.unmount();
  const saved = defaults();
  delete saved.views[0].fitContent;
  saved.views[0].tiles[0].rows = 10;
  saved.views[0].tiles[2].scope = "p1";
  saved.views[1].name = "Activity";
  localStorage.setItem(key, JSON.stringify(saved));
  const { view, user } = await mount();
  expect(screen.getByRole("tab", { name: "Activity" })).toBeVisible();
  expect(view.container.querySelector(".dash-grid")).not.toHaveAttribute(
    "data-fit",
  );
  await user.click(button("Customize"));
  await user.click(button("Remove Schedule"));
  await user.click(button("Cancel"));
  expect(readLayout(key)).toEqual(saved);
  expect(
    screen.getByRole("combobox", { name: "Conversations scope" }),
  ).toHaveTextContent("Credit");
});

it("keeps the calendar and unfiled conversations with one invitation on a blank Today", async () => {
  const fallback = invoke.getMockImplementation()!;
  invoke.mockImplementation(async (command, args) =>
    command === "workbench_project_index" ? [] : fallback(command, args),
  );
  render(<DashboardPage onConversation={vi.fn()} />);
  expect(await screen.findByText("Design an instrument")).toBeVisible();
  expect(screen.getByText("Repeat checks")).toBeVisible();
  expect(screen.getByText("No projects yet.")).toBeVisible();
  expect(
    screen.queryByText("Open a project to add an action item."),
  ).toBeNull();
});
