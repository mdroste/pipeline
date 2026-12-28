import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import userEvent from "@testing-library/user-event";
import WorkspaceProjectSurface from "./WorkspaceProjectSurface";
import { chooseOption } from "../test/selectHelpers";
import { appEvents } from "../lib/appEvents";
import { makeProjectHome as home } from "../test/projectSurfaceFixtures";
import type { WorkbenchSession } from "../lib/workbench/sessionTypes";
const mocks = vi.hoisted(() => ({
  home: vi.fn(),
  mutate: vi.fn(),
  getWorkspace: vi.fn(),
  read: vi.fn(),
  taskPage: vi.fn(),
}));
vi.mock("../lib/deskClient", async (original) => {
  const module = await original<typeof import("../lib/deskClient")>();
  return {
    ...module,
    deskClient: { ...module.deskClient, read: mocks.read },
  };
});
vi.mock("../lib/projectClient", async (original) => ({
  ...(await original<typeof import("../lib/projectClient")>()),
  projectClient: mocks,
}));
vi.mock("../lib/workbench/workspaceClient", () => ({
  workspaceClient: { getWorkspace: mocks.getWorkspace },
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));
const openTask = {
  id: "task",
  workspaceId: "workspace",
  kind: "task",
  revision: 1,
  updatedAt: "now",
  body: {
    objective: "Revise proof",
    anchorId: null,
    expectedOutputs: [],
    expectedChecks: [],
    status: "open",
  },
};
beforeEach(() => {
  localStorage.clear();
  vi.clearAllMocks();
  mocks.home.mockResolvedValue(home());
  mocks.taskPage.mockImplementation(async () => ({
    records: (await mocks.home()).tasks,
    nextCursor: null,
  }));
  mocks.getWorkspace.mockResolvedValue({
    id: "workspace",
    name: "Local research",
    root: "/research",
    revision: 1,
  });
  mocks.mutate.mockResolvedValue({ id: "task", revision: 1, body: {} });
});
afterEach(cleanup);
const mount = async (conversation = vi.fn()) => {
  render(
    <WorkspaceProjectSurface
      workspaceId="workspace"
      onConversation={conversation}
      onWorkspaceChanged={vi.fn()}
    />,
  );
  await screen.findByRole("heading", { name: "Local research" });
};

it("preserves legacy desk preferences without making the project content own assistant sizing", async () => {
  localStorage.setItem(
    "pipeline.desk.workspace",
    JSON.stringify({ assistantWidth: 55 }),
  );
  await mount();
  expect(
    screen.queryByLabelText("Assistant pane width"),
  ).not.toBeInTheDocument();
  expect(
    JSON.parse(localStorage.getItem("pipeline.desk.workspace")!).assistantWidth,
  ).toBe(55);
});

it("opens signed-out project state without a model call or choosing reference results", async () => {
  const conversation = vi.fn();
  await mount(conversation);
  fireEvent.click(screen.getByRole("button", { name: "Project settings" }));
  expect(screen.getByRole("button", { name: "Rename project…" })).toBeVisible();
  expect(
    screen.getByRole("combobox", { name: "Reference version" }),
  ).toHaveAttribute("data-value", "");
  expect(screen.getByText("research")).toBeInTheDocument();
  expect(mocks.mutate).not.toHaveBeenCalled();
  expect(conversation).not.toHaveBeenCalled();
});
it("uses plain-language section names instead of provenance vocabulary", async () => {
  await mount();
  const sections = within(
    screen.getByRole("navigation", { name: "Project sections" }),
  );
  for (const label of [
    "Overview",
    "Documents",
    "Files",
    "Reviews",
    "Changes",
    "Notes",
  ])
    expect(sections.getByRole("button", { name: label })).toBeInTheDocument();
  // The Overview section holds the page, the project's checks and its journal.
  expect(
    within(screen.getByRole("navigation", { name: "Overview views" }))
      .getAllByRole("button")
      .map((tab) => tab.textContent),
  ).toEqual(["Summary", "Checks", "Journal"]);
  // Sections are chosen in one place; there is no second view picker.
  expect(screen.queryByRole("combobox", { name: "Project view" })).toBeNull();
  expect(screen.queryByText(/accepted research state/i)).toBeNull();
  expect(screen.queryByText(/computational baseline/i)).toBeNull();
  expect(screen.queryByText(/isolated task copy/i)).toBeNull();
});
it("records the task and user-specified outputs and checks", async () => {
  await mount();
  fireEvent.click(screen.getByRole("button", { name: "Notes" }));
  fireEvent.click(screen.getByRole("button", { name: "Action items" }));
  fireEvent.click(screen.getByRole("button", { name: "Add action item" }));
  fireEvent.change(screen.getByLabelText("New action item"), {
    target: { value: "Check the envelope condition" },
  });
  fireEvent.change(screen.getByLabelText("Intended outputs"), {
    target: { value: "model.tex\nproof.md" },
  });
  fireEvent.change(screen.getByLabelText("Checks to run"), {
    target: { value: "Finite difference\nCompile manuscript" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Save action item" }));
  await waitFor(() =>
    expect(mocks.mutate).toHaveBeenCalledWith("workspace", {
      action: "createTask",
      objective: "Check the envelope condition",
      anchorId: null,
      expectedOutputs: ["model.tex", "proof.md"],
      expectedChecks: ["Finite difference", "Compile manuscript"],
    }),
  );
});
it("starts an edit from a task and copies only the explicitly selected files", async () => {
  const data = home();
  data.tasks = [openTask];
  // Existing proposals normally keep setup closed. An explicit request
  // from Action items opens setup for the requested task anyway.
  data.changes = [
    {
      ...openTask,
      kind: "checkpoint",
      id: "existing",
      body: {
        taskId: "task",
        backend: "copy",
        rootIdentity: "root",
        taskRoot: "/copy",
        taskRootIdentity: "copy",
        base: {},
        proposed: {},
        state: "isolated",
        instruction: "Revise the appendix",
        git: null,
        limitations: [],
        checkedExecutionIds: [],
        capturedAt: "now",
      },
    },
  ];
  mocks.home.mockResolvedValue(data);
  await mount();
  fireEvent.click(screen.getByRole("button", { name: "Notes" }));
  fireEvent.click(screen.getByRole("button", { name: "Action items" }));
  fireEvent.click(screen.getByRole("button", { name: "Start an edit" }));
  expect(screen.getByRole("heading", { name: "Start an edit" })).toBeVisible();
  expect(screen.getByLabelText("Action item for this edit")).toHaveAttribute(
    "data-value",
    "task",
  );
  expect(screen.getByRole("button", { name: "Start" })).toBeDisabled();
  fireEvent.click(screen.getByRole("button", { name: "Select shown files" }));
  fireEvent.click(screen.getByRole("button", { name: "Start" }));
  await waitFor(() =>
    expect(mocks.mutate).toHaveBeenCalledWith("workspace", {
      action: "checkpoint",
      taskId: "task",
      paths: ["paper.tex"],
      backend: "copy",
    }),
  );
});
it("explains that a folder is needed before an edit can start", async () => {
  mocks.getWorkspace.mockResolvedValue({
    id: "workspace",
    name: "Local research",
    root: null,
    revision: 1,
  });
  await mount();
  expect(screen.getAllByText("No folder attached").length).toBeGreaterThan(0);
  fireEvent.click(screen.getByRole("button", { name: "Changes" }));
  expect(
    screen.getByText(/Attach a folder in Project settings first/),
  ).toBeInTheDocument();
  expect(screen.queryByLabelText("Action item for this edit")).toBeNull();
  fireEvent.click(
    screen.getByRole("button", { name: "Go to Project settings" }),
  );
  // The tab names the page, and the page header carries its one action.
  expect(
    await screen.findByRole("button", { name: "General" }),
  ).toHaveAttribute("aria-current", "page");
  expect(screen.getByRole("button", { name: "Rename project…" })).toBeVisible();
  expect(
    screen.queryByRole("heading", { name: "Project settings" }),
  ).toBeNull();
});
it("opens a research conversation only when explicitly requested", async () => {
  const conversation = vi.fn().mockResolvedValue(undefined);
  await mount(conversation);
  fireEvent.click(screen.getByRole("button", { name: "Ask" }));
  await waitFor(() => expect(conversation).toHaveBeenCalledWith(""));
});

it("keeps an unsaved project note when changing project destinations", async () => {
  await mount();
  expect(screen.queryByLabelText("New note")).toBeNull();
  const context = () =>
    screen.getByRole("button", {
      name: "Add the research question and context",
    });
  fireEvent.click(context());
  fireEvent.click(screen.getByRole("button", { name: "Add note" }));
  const draft = screen.getByLabelText("New note");
  fireEvent.change(draft, {
    target: { value: "Retain the aggregation assumptions" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Close panel" }));
  expect(draft).not.toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Notes" }));
  fireEvent.click(screen.getByRole("button", { name: "Overview" }));
  fireEvent.click(context());
  expect(draft).toBeVisible();
  expect(draft).toHaveValue("Retain the aggregation assumptions");
  expect(mocks.mutate).not.toHaveBeenCalled();
});

it("resumes the latest active conversation in this project without generating a prompt", async () => {
  const resume = vi.fn().mockResolvedValue(undefined);
  const conversation = vi.fn();
  const session = (
    id: string,
    updatedAt: string,
    patch: Partial<WorkbenchSession> = {},
  ): WorkbenchSession => ({
    id,
    workspaceId: "workspace",
    title: id,
    updatedAt,
    createdAt: updatedAt,
    paperId: null,
    presetId: null,
    overrides: {},
    draft: "Saved draft",
    revision: 1,
    archivedAt: null,
    ...patch,
  });
  render(
    <WorkspaceProjectSurface
      workspaceId="workspace"
      onWorkspaceChanged={vi.fn()}
      onConversation={conversation}
      onResumeSession={resume}
      sessions={[
        session("old", "2026-09-01"),
        session("resume-this", "2026-09-03"),
        session("archived", "2026-09-05", { archivedAt: "2026-09-05" }),
        session("other-project", "2026-09-06", { workspaceId: "other" }),
      ]}
    />,
  );
  fireEvent.click(await screen.findByRole("button", { name: "Resume" }));
  await waitFor(() => expect(resume).toHaveBeenCalledWith("resume-this"));
  expect(conversation).not.toHaveBeenCalled();
});

it("keeps proposed research questions out of the brief while showing their pending decision", async () => {
  const data = home();
  data.notes = [
    {
      id: "proposed",
      workspaceId: "workspace",
      paperId: null,
      kind: "question",
      body: "An unaccepted claim",
      state: "proposed",
      origin: "assistant",
      pinned: true,
      revision: 1,
      createdAt: "2026-09-01",
      updatedAt: "2026-09-01",
    },
  ];
  data.settings.body.briefNoteIds = ["proposed"];
  mocks.home.mockResolvedValue(data);
  await mount();
  // The page lays out its cards once the folder's first reading settles.
  // A suggestion is something to accept or decline, never the next step.
  expect(
    await screen.findByRole("region", { name: "Next step" }),
  ).not.toHaveTextContent("An unaccepted claim");
  expect(
    screen.getByRole("region", { name: "Needs attention" }),
  ).toHaveTextContent("An unaccepted claim");
  fireEvent.click(
    screen.getByRole("button", {
      name: "Add the research question and context",
    }),
  );
  expect(
    screen.getByRole("dialog", { name: "Project context" }),
  ).not.toHaveTextContent("An unaccepted claim");
  await chooseOption(
    userEvent.setup(),
    screen.getByRole("combobox", { name: "Notes filter" }),
    "Suggested",
  );
  expect(
    screen.getByRole("dialog", { name: "Project context" }),
  ).toHaveTextContent("An unaccepted claim");
});

it("keeps the overview and shares the brief for conversation-only projects", async () => {
  const thread = {
    id: "thread",
    workspaceId: "workspace",
    title: "Idea",
    updatedAt: "2026-09-03",
    createdAt: "2026-09-03",
    paperId: null,
    presetId: null,
    overrides: {},
    draft: "",
    revision: 1,
    archivedAt: null,
  } satisfies WorkbenchSession;
  const brief = vi.fn();
  const surface = (key: string) => (
    <WorkspaceProjectSurface
      key={key}
      workspaceId="workspace"
      onConversation={vi.fn()}
      onWorkspaceChanged={vi.fn()}
      onProjectBrief={brief}
      sessions={[thread]}
    />
  );
  // A folder is attached: the overview has state to show.
  const view = render(surface("with-folder"));
  await screen.findByRole("heading", { name: "Local research" });

  const data = home();
  data.inventory = null;
  data.notes = [
    {
      id: "question",
      workspaceId: "workspace",
      paperId: null,
      kind: "question",
      body: "Do minimum wages reduce teen employment?",
      state: "accepted",
      origin: "user",
      pinned: true,
      revision: 1,
      createdAt: "2026-09-01",
      updatedAt: "2026-09-01",
    },
  ];
  mocks.home.mockResolvedValue(data);
  mocks.getWorkspace.mockResolvedValue({
    id: "workspace",
    name: "Idea notebook",
    root: null,
    revision: 1,
  });
  view.rerender(surface("conversation-only"));
  await screen.findByRole("heading", { name: "Idea notebook" });
  expect(screen.getByRole("button", { name: "Overview" })).toHaveAttribute(
    "aria-current",
    "page",
  );
  expect(brief).toHaveBeenLastCalledWith(
    "Do minimum wages reduce teen employment?",
  );
});

it("offers another try when a project fails to open", async () => {
  mocks.home.mockRejectedValueOnce({ message: "The project store is busy." });
  render(
    <WorkspaceProjectSurface
      workspaceId="workspace"
      onConversation={vi.fn()}
      onWorkspaceChanged={vi.fn()}
    />,
  );
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "The project store is busy.",
  );
  expect(screen.getByRole("alert")).toHaveTextContent(
    "Couldn't open this project.",
  );
  expect(screen.queryByText("Opening project…")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Retry" }));
  await screen.findByRole("heading", { name: "Local research" });
  expect(screen.queryByRole("alert")).toBeNull();
});

it("leaves a saved research item when told to go to a destination", async () => {
  localStorage.setItem(
    "pipeline.desk.workspace",
    JSON.stringify({
      tab: "tasks",
      object: { kind: "source", id: "s", revision: "r" },
    }),
  );
  mocks.read.mockResolvedValue({ title: "Saved source", text: "" });
  render(
    <WorkspaceProjectSurface
      workspaceId="workspace"
      destination="tasks"
      onConversation={vi.fn()}
      onWorkspaceChanged={vi.fn()}
    />,
  );
  await screen.findByRole("region", { name: "Research item" });
  act(() =>
    appEvents.emit("workspace-destination", {
      workspaceId: "workspace",
      tab: "tasks",
    }),
  );
  expect(screen.queryByRole("region", { name: "Research item" })).toBeNull();
});
