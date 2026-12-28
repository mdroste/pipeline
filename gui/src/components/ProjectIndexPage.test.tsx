import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { open } from "@tauri-apps/plugin-dialog";
import ProjectIndexPage from "./ProjectIndexPage";
import DialogService from "./DialogService";
import { rememberWork } from "../lib/project-overview/continuation";
import {
  loadProjectPins,
  saveProjectPins,
  type ProjectIndexItem,
} from "../lib/projectIndex";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn().mockResolvedValue(() => {}),
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));
vi.mock("../hooks/useConversationIndex", () => ({
  default: () => ({
    conversations: [],
    loading: false,
    error: null,
    refresh: vi.fn(),
  }),
}));
const project: ProjectIndexItem = {
  id: "networks",
  name: "Production networks",
  root: null,
  missingRootAt: null,
  updatedAt: "2026-09-13T12:00:00Z",
  brief: {
    id: "question",
    title: "How do shocks propagate?",
    kind: "question",
    updatedAt: "2026-09-12T12:00:00Z",
  },
  conversation: {
    id: "conversation-actual",
    title: "Aggregation argument",
    kind: "conversation",
    updatedAt: "2026-09-13T12:00:00Z",
  },
  activity: null,
  nextTask: null,
  proposedNotes: 2,
  interruptedEdits: 0,
};
beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  invoke.mockResolvedValue([project]);
});
afterEach(cleanup);

async function projectActions(
  running: {
    turns?: { sessionId: string; workspaceId: string }[];
    jobs?: { state: string }[];
    schedules?: {
      id: string;
      revision: number;
      name: string;
      enabled: boolean;
      scope: { workspaceId: string | null };
    }[];
  } = {},
) {
  const user = userEvent.setup();
  const update = vi.fn();
  const pause = vi.fn();
  let record = { ...project, revision: 7, archivedAt: null as string | null };
  invoke.mockImplementation(async (command, args) => {
    switch (command) {
      case "workbench_project_index":
        return record.archivedAt ? [] : [record];
      case "workbench_list_workspaces":
        return { workspaces: [record] };
      case "workbench_get_workspace":
        return record;
      case "workbench_active_turns":
        return running.turns ?? [];
      case "workbench_list_jobs":
        return running.jobs ?? [];
      case "task_schedules":
        return running.schedules ?? [];
      case "task_update_schedule":
        pause(args);
        return {};
      case "workbench_update_workspace": {
        const { request } = args;
        update(request);
        record = {
          ...record,
          name: request.name ?? record.name,
          archivedAt: request.archived ? "today" : null,
          revision: record.revision + 1,
        };
        return { record };
      }
      default:
        throw new Error(command);
    }
  });
  render(
    <DialogService>
      <ProjectIndexPage
        onOpenProject={vi.fn()}
        onNewConversation={vi.fn()}
        onResumeConversation={vi.fn()}
      />
    </DialogService>,
  );
  // jsdom does not implement the native dialog methods.
  const dialog = document.querySelector("dialog")!;
  dialog.showModal = () => {
    dialog.open = true;
  };
  dialog.close = () => {
    dialog.open = false;
  };
  const row = await screen.findByRole("button", { name: project.name });
  const choose = async (name: string) => {
    fireEvent.contextMenu(row);
    await user.click(screen.getByRole("menuitem", { name }));
    return screen.findByRole("dialog");
  };
  return { user, update, pause, choose, row };
}

it("renames from the menu using the revision shown in the dialog", async () => {
  const { user, update, choose } = await projectActions();
  expect(screen.queryByRole("button", { name: /Rename/ })).toBeNull();
  const dialog = await choose("Rename project…");
  const field = within(dialog).getByRole("textbox", { name: "Project name" });
  expect(field).toHaveValue(project.name);
  await user.clear(field);
  await user.type(field, "  Trade networks  {Enter}");
  expect(update).toHaveBeenCalledExactlyOnceWith({
    workspaceId: project.id,
    expectedRevision: 7,
    operationId: expect.any(String),
    name: "Trade networks",
  });
  expect(
    await screen.findByRole("button", { name: "Trade networks" }),
  ).toBeVisible();
});

it("leaves the current name intact on blank input or a failed save", async () => {
  const { user, update, choose, row } = await projectActions();
  await choose("Rename project…");
  await user.keyboard("  {Enter}");
  await screen.findByText("Enter a project name.");
  expect(update).not.toHaveBeenCalled();
  await choose("Rename project…");
  update.mockImplementationOnce(() => {
    throw { message: "Project changed" };
  });
  await user.keyboard("New name{Enter}");
  await screen.findByText(/Couldn’t rename the project. Project changed/);
  expect(row).toBeVisible();
});

it("confirms deletion and restores the same project even without a folder", async () => {
  const { user, update, choose, row } = await projectActions();
  const dialog = await choose("Delete project…");
  expect(dialog).toHaveAccessibleName(`Delete “${project.name}”?`);
  expect(dialog).toHaveTextContent(/Files on disk stay where they are/);
  await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
  expect(update).not.toHaveBeenCalled();
  await choose("Delete project…");
  await user.click(
    within(dialog).getByRole("button", { name: "Delete project" }),
  );
  expect(update).toHaveBeenCalledExactlyOnceWith({
    workspaceId: project.id,
    expectedRevision: 7,
    operationId: expect.any(String),
    archived: true,
  });
  expect(row).not.toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Deleted projects" }));
  await user.click(
    await screen.findByRole("button", { name: `Restore ${project.name}` }),
  );
  expect(update).toHaveBeenLastCalledWith({
    workspaceId: project.id,
    expectedRevision: 8,
    operationId: expect.any(String),
    archived: false,
  });
  expect(
    await screen.findByRole("button", { name: project.name }),
  ).toBeVisible();
  await screen.findByText("No deleted projects.");
});

it("asks to stop running responses and local jobs before deleting", async () => {
  const { user, update, choose } = await projectActions({
    turns: [
      { sessionId: "s1", workspaceId: project.id },
      { sessionId: "s2", workspaceId: "elsewhere" },
    ],
    jobs: [{ state: "running" }, { state: "succeeded" }],
  });
  const dialog = await choose("Delete project…");
  expect(dialog).toHaveAccessibleName(`“${project.name}” is in use`);
  expect(dialog).toHaveTextContent(
    "Stop the response and the local job running in this project before deleting it.",
  );
  expect(
    within(dialog).queryByRole("button", { name: "Delete project" }),
  ).toBeNull();
  await user.click(within(dialog).getByRole("button", { name: "OK" }));
  expect(update).not.toHaveBeenCalled();
});

it("lists the project's scheduled automations and pauses them on delete", async () => {
  const schedule = {
    id: "weekly",
    revision: 3,
    name: "Weekly literature check",
    enabled: true,
    scope: { workspaceId: project.id },
  };
  const { user, update, pause, choose, row } = await projectActions({
    schedules: [
      schedule,
      { ...schedule, id: "paused", name: "Paused check", enabled: false },
      {
        ...schedule,
        id: "other",
        name: "Other project",
        scope: { workspaceId: "x" },
      },
    ],
  });
  const dialog = await choose("Delete project…");
  expect(dialog).toHaveTextContent(
    /These scheduled automations will be paused/,
  );
  expect(dialog).toHaveTextContent("• Weekly literature check");
  expect(dialog).not.toHaveTextContent(/Paused check|Other project/);
  expect(pause).not.toHaveBeenCalled();
  await user.click(
    within(dialog).getByRole("button", { name: "Delete project" }),
  );
  expect(update).toHaveBeenCalledOnce();
  expect(pause).toHaveBeenCalledExactlyOnceWith({
    id: "weekly",
    revision: 3,
    enabled: false,
    trigger: null,
    refresh: false,
  });
  expect(row).not.toBeInTheDocument();
  expect(screen.getByRole("button", { name: "New project" })).toHaveFocus();
});

it("returns focus to Deleted projects after a restore", async () => {
  const { user, choose } = await projectActions();
  const dialog = await choose("Delete project…");
  await user.click(
    within(dialog).getByRole("button", { name: "Delete project" }),
  );
  const toggle = screen.getByRole("button", { name: "Deleted projects" });
  expect(toggle).toHaveAttribute("aria-controls", "deleted-projects");
  expect(document.getElementById("deleted-projects")).not.toBeVisible();
  await user.click(toggle);
  expect(document.getElementById("deleted-projects")).toBeVisible();
  await user.click(
    await screen.findByRole("button", { name: `Restore ${project.name}` }),
  );
  await screen.findByText("No deleted projects.");
  expect(toggle).toHaveFocus();
});

it("opens the selected project with research details and chats out of the picker", async () => {
  const onOpenProject = vi.fn().mockResolvedValue(undefined);
  const onResumeConversation = vi.fn().mockResolvedValue(true);
  const user = userEvent.setup();
  render(
    <ProjectIndexPage
      onNewConversation={vi.fn()}
      {...{ onOpenProject, onResumeConversation }}
    />,
  );
  await screen.findByRole("button", { name: "Production networks" });
  expect(
    screen.getByRole("heading", { level: 1, name: "Projects" }),
  ).toBeInTheDocument();
  expect(
    screen.getByRole("button", { name: "New project" }),
  ).toBeInTheDocument();
  expect(onOpenProject).not.toHaveBeenCalled();
  expect(onResumeConversation).not.toHaveBeenCalled();
  expect(invoke).toHaveBeenCalledExactlyOnceWith("workbench_project_index");
  expect(
    screen.queryByRole("region", { name: "Conversations" }),
  ).not.toBeInTheDocument();
  expect(screen.queryByText(/suggested notes/)).not.toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: /Resume conversation/ }),
  ).not.toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Production networks" }));
  expect(onOpenProject).toHaveBeenCalledWith("networks", "overview");
});

it("searches research questions and persists pins independently from project data", async () => {
  const user = userEvent.setup();
  const props = { onOpenProject: vi.fn(), onResumeConversation: vi.fn() };
  const view = render(
    <ProjectIndexPage onNewConversation={vi.fn()} {...props} />,
  );
  await screen.findByRole("button", { name: "Production networks" });
  await user.type(screen.getByRole("searchbox"), "shocks");
  expect(
    screen.getByRole("button", { name: "Production networks" }),
  ).toBeVisible();
  await user.click(
    screen.getByRole("button", { name: "Pin Production networks" }),
  );
  expect(
    within(screen.getByRole("region", { name: "Pinned" })).getByText(
      "Production networks",
    ),
  ).toBeVisible();
  view.unmount();
  render(<ProjectIndexPage onNewConversation={vi.fn()} {...props} />);
  expect(
    await screen.findByRole("button", { name: "Pin Production networks" }),
  ).toHaveAttribute("aria-pressed", "true");
  expect(
    invoke.mock.calls.every(([name]) => name === "workbench_project_index"),
  ).toBe(true);
});

it("reports load and open failures with retry and retains the project list", async () => {
  invoke.mockRejectedValueOnce(new Error("Store unavailable"));
  const user = userEvent.setup();
  render(
    <ProjectIndexPage
      onNewConversation={vi.fn()}
      onOpenProject={vi
        .fn()
        .mockRejectedValue(new Error("Project unavailable"))}
      onResumeConversation={vi.fn()}
    />,
  );
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Store unavailable",
  );
  expect(screen.getByRole("alert")).toHaveTextContent(
    "Couldn't load projects.",
  );
  await user.click(screen.getByRole("button", { name: "Retry" }));
  await user.click(
    await screen.findByRole("button", { name: "Production networks" }),
  );
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Project unavailable",
  );
  expect(
    screen.getByRole("button", { name: "Production networks" }),
  ).toBeEnabled();
});

it("offers project creation from the empty state", async () => {
  invoke.mockResolvedValueOnce([]);
  const user = userEvent.setup();
  render(
    <ProjectIndexPage
      onNewConversation={vi.fn()}
      onOpenProject={vi.fn()}
      onResumeConversation={vi.fn()}
    />,
  );
  expect(
    await screen.findByRole("button", { name: "Open folder…" }),
  ).toBeVisible();
  expect(screen.getByRole("button", { name: "New project" })).toBeVisible();
  await user.click(
    await within(
      await screen.findByRole("region", { name: "Your projects" }),
    ).findByRole("button", { name: "New project" }),
  );
  expect(await screen.findByRole("dialog")).toBeVisible();
  expect(screen.getByRole("button", { name: "Create project" })).toBeDisabled();
});

it("clears an unmatched project search", async () => {
  const user = userEvent.setup();
  render(
    <ProjectIndexPage
      onNewConversation={vi.fn()}
      onOpenProject={vi.fn()}
      onResumeConversation={vi.fn()}
    />,
  );
  await screen.findByRole("button", { name: "Production networks" });
  await user.type(
    screen.getByRole("searchbox", { name: "Search projects" }),
    "missing",
  );
  expect(screen.getByRole("status")).toHaveTextContent("No matches.");
  await user.click(screen.getByRole("button", { name: "Clear search" }));
  expect(
    screen.getByRole("button", { name: "Production networks" }),
  ).toBeVisible();
});

it("opens Overview even when a recent file has a saved position", async () => {
  rememberWork(project.id, {
    id: "file",
    title: "Draft",
    tab: "files",
    location: { path: "draft.tex", line: 10 },
  });
  invoke.mockResolvedValue([project]);
  const onOpenProject = vi.fn(),
    user = userEvent.setup();
  render(
    <ProjectIndexPage
      onNewConversation={vi.fn()}
      onOpenProject={onOpenProject}
      onResumeConversation={vi.fn()}
    />,
  );
  await screen.findByRole("button", { name: project.name });
  await user.click(screen.getByRole("button", { name: project.name }));
  expect(onOpenProject).toHaveBeenCalledWith(project.id, "overview");
  expect(
    invoke.mock.calls.every(([name]) => name === "workbench_project_index"),
  ).toBe(true);
});

it("opens the registered project by folder without creating a record", async () => {
  vi.mocked(open).mockResolvedValue("/papers/networks");
  invoke.mockImplementation(async (command) =>
    command === "workbench_workspace_for_folder"
      ? { ...project, archivedAt: null }
      : [project],
  );
  const onOpenProject = vi.fn().mockResolvedValue(undefined);
  render(
    <ProjectIndexPage
      onOpenProject={onOpenProject}
      onNewConversation={vi.fn()}
      onResumeConversation={vi.fn()}
    />,
  );
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "More project actions" }),
  );
  await user.click(
    await screen.findByRole("menuitem", { name: "Open folder…" }),
  );
  expect(onOpenProject).toHaveBeenCalledWith(project.id, "files");
  expect(screen.queryByRole("dialog")).toBeNull();
});

it("keeps a project pinned in the sidebar when another is pinned here", async () => {
  invoke.mockResolvedValue([
    project,
    { ...project, id: "wages", name: "Minimum wages" },
  ]);
  render(
    <ProjectIndexPage
      onOpenProject={vi.fn()}
      onResumeConversation={vi.fn()}
      onNewConversation={vi.fn()}
    />,
  );
  await screen.findByRole("button", { name: "Minimum wages" });
  act(() => saveProjectPins(["networks"]));
  const pinned = await screen.findByRole("region", { name: "Pinned" });
  expect(within(pinned).getByText("Production networks")).toBeVisible();
  fireEvent.contextMenu(screen.getByRole("button", { name: "Minimum wages" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: /^Pin/ }));
  expect(loadProjectPins()).toEqual(["networks", "wages"]);
});
