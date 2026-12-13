import { beforeEach, it, expect, vi, afterEach } from "vitest";
import {
  cleanup,
  render,
  screen,
  within,
  waitFor,
  fireEvent,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import DashboardPage from "./DashboardPage";
import AddToDashboard from "./AddToDashboard";
import { defaults, readLayout } from "./layout";
import { router } from "../../lib/router";
import { runRoute } from "./data";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async () => () => {}),
}));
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
        return JSON.stringify([
          {
            number: 8,
            title: "Link replication script",
            html_url: "https://github.com/team/paper/issues/8",
          },
        ]);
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
      case "workbench_codex_rate_limits":
        return {
          buckets: [
            {
              primary: {
                remainingPercent: 68,
                windowDurationMins: 300,
                resetsAt: null,
              },
            },
          ],
        };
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
it("connects an issue list for the session without persisting the source link", async () => {
  const { user } = await mount();
  await user.click(button("Connections"));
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
  await user.click(button("Confirm disconnect"));
  expect(screen.queryByText("Link replication script")).toBeNull();
});
it("leaves an unreadable plan intact while loading the rest of the view", async () => {
  localStorage.setItem(key + ".plan", "broken");
  await mount();
  expect(screen.getByRole("alert")).toHaveTextContent(
    /Could not read the local schedule/,
  );
  expect(localStorage.getItem(key + ".plan")).toBe("broken");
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
const mount = async () => {
  const onConversation = vi.fn();
  const view = render(<DashboardPage onConversation={onConversation} />);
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
  await user.click(button(/Choose projects to develop/));
  expect(router.route).toMatchObject({ page: "tasks", discoveryId: "r1" });
  expect(runRoute({ ...discovery, kind: "research" }, true)).toEqual({
    page: "tasks",
    investigationId: "r1",
    view: "history",
  });
});
it("shares commit entries across projects and distinguishes account allowance from review totals", async () => {
  const { user } = await mount();
  await user.click(screen.getByRole("radio", { name: "Activity" }));
  await screen.findByText("Update Table 3");
  await waitFor(() =>
    expect(screen.getByText(/Prices, Credit · Lisa/)).toBeVisible(),
  );
  expect(screen.getByText("68% left")).toBeVisible();
  expect(screen.getByText((1000).toLocaleString() + " tokens")).toBeVisible();
  await user.click(button(/Update Table 3/));
  await user.click(button(/main.tex/));
  expect(router.route).toMatchObject({ projectId: "p0", file: "main.tex" });
});
it("reorders and duplicates cards, cancels changes, and restores the saved view", async () => {
  const { view, user } = await mount();
  await user.click(button("Customize"));
  await user.click(button("Remove Schedule"));
  await user.click(button("Cancel"));
  expect(screen.getByText("Repeat checks")).toBeVisible();
  await user.click(button("Duplicate view"));
  const input = screen.getByRole("textbox", { name: "View name" });
  await user.clear(input);
  await user.type(input, "Monday");
  await user.click(button("Move Schedule earlier"));
  await user.click(screen.getByRole("combobox", { name: "Add module" }));
  await user.click(screen.getByRole("option", { name: "Conversations" }));
  await user.click(button("Save layout"));
  expect(screen.getAllByRole("region", { name: "Conversations" })).toHaveLength(
    2,
  );
  const layout = readLayout(key);
  expect(layout.views[3].tiles.map((t) => t.kind)).toEqual([
    "chats",
    "schedule",
    "attention",
    "chats",
    "actions",
  ]);
  view.unmount();
  render(<DashboardPage onConversation={vi.fn()} />);
  expect(await screen.findByRole("radio", { name: "Monday" })).toBeChecked();
});
it("saves the No project list and query and keeps it pinned through project switches", async () => {
  const add = render(
    <AddToDashboard
      item={{ kind: "chats", scope: "unfiled", query: "Design" }}
    />,
  );
  fireEvent.click(button("Add to Dashboard"));
  await waitFor(() => expect(localStorage.getItem(key)).toBeTruthy());
  add.unmount();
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
  const { user } = await mount();
  await user.click(button("Plan Update weights"));
  fireEvent.change(screen.getByLabelText("Due"), {
    target: { value: "2032-02-10T10:00" },
  });
  fireEvent.change(screen.getByLabelText("Add work block"), {
    target: { value: "2032-02-08T14:00" },
  });
  await user.click(button("Save"));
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
