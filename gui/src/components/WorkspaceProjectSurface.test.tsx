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
import WorkspaceProjectSurface from "./WorkspaceProjectSurface";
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
  fireEvent.click(screen.getByRole("button", { name: "Options" }));
  fireEvent.click(
    screen.getByRole("button", { name: "Full project settings →" }),
  );
  expect(screen.getByLabelText("Reference version of the paper")).toHaveValue(
    "",
  );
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
    within(screen.getByRole("navigation", { name: "overview destinations" }))
      .getAllByRole("button")
      .map((tab) => tab.textContent),
  ).toEqual(["Overview", "Checks", "Journal"]);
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
  mocks.home.mockResolvedValue(data);
  await mount();
  fireEvent.click(screen.getByRole("button", { name: "Notes" }));
  fireEvent.click(screen.getByRole("button", { name: "Action items" }));
  fireEvent.click(screen.getByRole("button", { name: "Start an edit" }));
  expect(screen.getByLabelText("Action item for this edit")).toHaveValue(
    "task",
  );
  expect(
    screen.getByRole("button", { name: "Copy 0 files and start" }),
  ).toBeDisabled();
  fireEvent.click(screen.getByRole("button", { name: "Select shown files" }));
  fireEvent.click(
    screen.getByRole("button", { name: "Copy 1 file and start" }),
  );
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
  expect(screen.getByText("No folder attached")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Changes" }));
  expect(
    screen.getByText(/Attach a folder in Project settings first/),
  ).toBeInTheDocument();
  expect(screen.queryByLabelText("Action item for this edit")).toBeNull();
  fireEvent.click(
    screen.getByRole("button", { name: "Go to Project settings" }),
  );
  expect(
    await screen.findByRole("heading", { name: "Project settings" }),
  ).toBeInTheDocument();
});
it("opens a research conversation only when explicitly requested", async () => {
  const conversation = vi.fn().mockResolvedValue(undefined);
  await mount(conversation);
  fireEvent.click(screen.getByRole("button", { name: "Start conversation →" }));
  await waitFor(() => expect(conversation).toHaveBeenCalledWith(""));
});

it("keeps an unsaved project note when changing project destinations", async () => {
  await mount();
  expect(screen.queryByLabelText("New note")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Context" }));
  fireEvent.click(screen.getByRole("button", { name: "Add note" }));
  const draft = screen.getByLabelText("New note");
  fireEvent.change(draft, {
    target: { value: "Retain the aggregation assumptions" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Close panel" }));
  expect(draft).not.toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Notes" }));
  fireEvent.click(screen.getByRole("button", { name: "Overview" }));
  fireEvent.click(screen.getByRole("button", { name: "Context" }));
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
  fireEvent.click(
    await screen.findByRole("button", { name: "Resume conversation →" }),
  );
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
  expect(
    await screen.findByRole("region", { name: "Attention" }),
  ).toHaveTextContent("An unaccepted claim");
  fireEvent.click(screen.getByRole("button", { name: "Context" }));
  expect(
    screen.getByRole("dialog", { name: "Project context" }),
  ).not.toHaveTextContent("An unaccepted claim");
  fireEvent.change(screen.getByRole("combobox", { name: "Notes filter" }), {
    target: { value: "suggested" },
  });
  expect(
    screen.getByRole("dialog", { name: "Project context" }),
  ).toHaveTextContent("An unaccepted claim");
});

it("asks for the conversation first only when a project has nothing but conversations", async () => {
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
  const first = vi.fn();
  const brief = vi.fn();
  const surface = (key: string) => (
    <WorkspaceProjectSurface
      key={key}
      workspaceId="workspace"
      onConversation={vi.fn()}
      onWorkspaceChanged={vi.fn()}
      onConversationFirst={first}
      onProjectBrief={brief}
      sessions={[thread]}
    />
  );
  // A folder is attached: the overview has state to show.
  const view = render(surface("with-folder"));
  await screen.findByRole("heading", { name: "Local research" });
  expect(first).not.toHaveBeenCalled();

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
  await waitFor(() => expect(first).toHaveBeenCalledOnce());
  expect(brief).toHaveBeenLastCalledWith(
    "Do minimum wages reduce teen employment?",
  );
});

it.each([
  ["overview", 1],
  ["documents", 0],
] as const)(
  "opens a thin project on its conversation only when the page passes the overview (%s)",
  async (destination, calls) => {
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
    const data = home();
    data.inventory = null;
    mocks.home.mockResolvedValue(data);
    mocks.getWorkspace.mockResolvedValue({
      id: "workspace",
      name: "Idea notebook",
      root: null,
      revision: 1,
    });
    const first = vi.fn();
    render(
      <WorkspaceProjectSurface
        workspaceId="workspace"
        destination={destination}
        onConversation={vi.fn()}
        onWorkspaceChanged={vi.fn()}
        onConversationFirst={first}
        sessions={[thread]}
      />,
    );
    await waitFor(() => expect(mocks.home).toHaveBeenCalled());
    if (calls) await waitFor(() => expect(first).toHaveBeenCalledOnce());
    else {
      await act(async () => {});
      expect(first).not.toHaveBeenCalled();
    }
  },
);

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
  expect(screen.queryByText("Opening project…")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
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
