import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import userEvent from "@testing-library/user-event";
import ProjectOverview from "./ProjectOverview";
import { chooseOption } from "../../test/selectHelpers";
import { resetProjectMaps } from "../../hooks/useProjectMap";
import { projectMapFixture } from "../../../e2e/projectMapFixture";
import type { ProjectHome } from "../../lib/projectClient";
import type {
  Workspace,
  WorkbenchSession,
} from "../../lib/workbench/sessionTypes";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
const openExternal = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/plugin-shell", () => ({ open: openExternal }));
const navigate = vi.hoisted(() => vi.fn());
vi.mock("../../lib/router", () => ({ router: { navigate } }));

const workspace = {
  id: "ws",
  name: "Minimum wage",
  root: "/research",
  revision: 1,
} as Workspace;
function home(): ProjectHome {
  return {
    settings: {
      id: "home",
      workspaceId: "ws",
      kind: "home",
      revision: 1,
      updatedAt: "",
      body: {
        manuscriptRevisionId: "rev",
        baselineExecutionId: null,
        briefNoteIds: [],
        excludedNoteIds: [],
        ignoredPaths: [],
        layout: "",
      },
    },
    notes: [],
    noteHistory: [],
    tasks: [],
    anchors: [],
    papers: [
      {
        paper: {
          id: "paper",
          workspaceId: "ws",
          title: "Minimum wage draft",
          role: "manuscript",
          revision: 1,
          currentRevisionId: "rev",
          createdAt: "",
          updatedAt: "",
        },
        revision: {
          id: "rev",
          paperId: "paper",
          inputKind: "file",
          entrypoint: "/research/paper.tex",
          dependencyManifest: {},
          contentHash: "hash",
          textReference: null,
          compiledArtifactId: null,
          extraction: {},
          captureComplete: true,
          capturedAt: "2026-09-20T10:00:00Z",
        },
      },
    ],
    executions: [],
    ledger: {
      claims: [],
      evidence: [],
      staleClaims: [],
      unsupportedAcceptedClaims: [],
    },
    inventory: null,
    changes: [],
    applications: [],
    contextPreview: "",
    workingCopyStatus: "",
    workingCopyChanged: 0,
    fileAcceptance: true,
  };
}
const session = (id: string, updatedAt: string): WorkbenchSession => ({
  id,
  workspaceId: "ws",
  paperId: null,
  title: id,
  presetId: null,
  overrides: {},
  draft: "",
  revision: 1,
  archivedAt: null,
  createdAt: updatedAt,
  updatedAt,
});

/** Answers each backend command from a map; anything else fails like a missing source. */
function backend(commands: Record<string, unknown>) {
  invoke.mockImplementation((command: string, args?: { kind?: string }) => {
    const key =
      command === "workbench_studio_records" ||
      command === "workbench_desk_records"
        ? `${command}:${args?.kind}`
        : command;
    return key in commands
      ? Promise.resolve(commands[key])
      : Promise.reject(new Error(`unavailable: ${key}`));
  });
}
function mount(
  data: ProjectHome,
  patch: Partial<Parameters<typeof ProjectOverview>[0]> = {},
) {
  const handlers = {
    setTab: vi.fn(),
    onAsk: vi.fn(),
    onResume: vi.fn(),
    onStartConversation: vi.fn(),
    onOpenDocument: vi.fn(),
  };
  render(
    <ProjectOverview
      workspaceId="ws"
      data={data}
      workspace={workspace}
      act={vi.fn()}
      run={vi.fn()}
      saveSettings={vi.fn()}
      reportError={vi.fn()}
      openAnnotation={vi.fn()}
      taskId=""
      setTaskId={vi.fn()}
      sessions={[]}
      onImportPaper={vi.fn()}
      onAttachFolder={vi.fn()}
      {...handlers}
      {...patch}
    />,
  );
  return handlers;
}

/** A folder's cards appear once its first reading has settled. */
const folderRead = () =>
  waitFor(() =>
    expect(screen.queryByText("Reading the project folder…")).toBeNull(),
  );

beforeEach(() => {
  localStorage.clear();
  vi.clearAllMocks();
  resetProjectMaps();
});
afterEach(cleanup);

const button = (name: string) => screen.getByRole("button", { name });
const primaryButtons = () =>
  document.querySelectorAll(".command-center .ui-button--primary");

it("leads with the first open item as the one next step and does not repeat it", async () => {
  backend({ workbench_project_map: projectMapFixture().map });
  const onOpenTarget = vi.fn();
  mount(home(), { onOpenTarget });
  await folderRead();
  const next = screen.getByRole("region", { name: "Next step" });
  expect(next).toHaveTextContent("Figure 2 is out of date");
  expect(primaryButtons()).toHaveLength(1);
  const attention = screen.getByRole("region", { name: "Needs you" });
  expect(attention).not.toHaveTextContent("Figure 2 is out of date");
  expect(attention).toHaveTextContent("Figure 3 is out of date");
  fireEvent.click(within(next).getByRole("button", { name: "Inspect" }));
  expect(onOpenTarget).toHaveBeenCalledWith(
    expect.objectContaining({ kind: "tab", tab: "exhibits" }),
  );
  // No toolbar of panels above the content: Add, Ask and settings only.
  expect(screen.queryByRole("button", { name: "Options" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Context" })).toBeNull();
});

it("shows tables, figures and checks as short sections that open their views", async () => {
  const { map, checks } = projectMapFixture();
  backend({ workbench_project_map: map, workbench_project_checks: checks });
  const onOpenTarget = vi.fn();
  const { setTab } = mount(home(), { onOpenTarget });
  await folderRead();
  const exhibits = await screen.findByRole("region", {
    name: "Tables and figures",
  });
  expect(within(exhibits).getAllByRole("button").length).toBeLessThanOrEqual(4);
  fireEvent.click(
    within(exhibits).getByRole("button", { name: "All tables and figures" }),
  );
  expect(setTab).toHaveBeenLastCalledWith("exhibits");
  const checksRegion = await screen.findByRole("region", { name: "Checks" });
  expect(
    within(checksRegion).getAllByRole("button", { name: /./ }),
  ).toHaveLength(4);
  fireEvent.click(
    within(checksRegion).getByRole("button", { name: "All checks" }),
  );
  expect(setTab).toHaveBeenLastCalledWith("checks");
  // The paper's outline lists its sections in place, not in a panel.
  const paper = screen.getByRole("region", { name: "Paper" });
  fireEvent.click(within(paper).getByRole("button", { name: "Show more" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(
    within(paper).getByRole("button", { name: "Show fewer" }),
  ).toHaveAttribute("aria-expanded", "true");
});

it("waits for the folder’s first reading instead of drawing the page", async () => {
  backend({});
  const fallback = invoke.getMockImplementation()!;
  let answer: (map: unknown) => void = () => {};
  invoke.mockImplementation((command: string, args?: unknown) =>
    command === "workbench_project_map"
      ? new Promise((resolve) => (answer = resolve))
      : fallback(command, args),
  );
  mount(home());
  expect(screen.getByText("Reading the project folder…")).toBeVisible();
  expect(screen.queryByRole("region", { name: "Next step" })).toBeNull();
  await waitFor(() =>
    expect(invoke).toHaveBeenCalledWith("workbench_project_map", {
      workspaceId: "ws",
    }),
  );
  answer(projectMapFixture().map);
  expect(await screen.findByRole("region", { name: "Paper" })).toBeVisible();
  expect(screen.getByLabelText("Paper status")).toBeVisible();
  expect(screen.queryByText("Reading the project folder…")).toBeNull();
});

it("opens the main document from its menu and a task from the next step", async () => {
  backend({});
  const data = home();
  data.tasks = [
    {
      id: "task-42",
      revision: 2,
      body: { objective: "Verify clustering", status: "open" },
    },
  ] as never;
  const onOpenTarget = vi.fn();
  const handlers = mount(data, { onOpenTarget });
  await folderRead();
  fireEvent.click(button("Read Minimum wage draft"));
  expect(handlers.onOpenDocument).toHaveBeenLastCalledWith("rev", undefined);
  fireEvent.click(button("Actions for Minimum wage draft"));
  fireEvent.click(
    await screen.findByRole("menuitem", { name: "Open in Editor" }),
  );
  expect(handlers.onOpenDocument).toHaveBeenLastCalledWith("rev", "edit");
  fireEvent.click(button("Actions for Minimum wage draft"));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Compare" }));
  expect(handlers.onOpenDocument).toHaveBeenLastCalledWith("rev", "compare");
  const next = screen.getByRole("region", { name: "Next step" });
  expect(next).toHaveTextContent("Verify clustering");
  fireEvent.click(
    within(next).getByRole("button", { name: "Open action item" }),
  );
  expect(onOpenTarget).toHaveBeenCalledWith(
    expect.objectContaining({ kind: "tab", tab: "tasks", targetId: "task-42" }),
  );
});

it("stays silent about sources that fail or have nothing to report", async () => {
  backend({});
  mount(home());
  await folderRead();
  expect(
    within(screen.getByRole("banner")).getByText("Minimum wage draft"),
  ).toBeVisible();
  for (const name of [
    "Needs you",
    "Since your last visit",
    "Tables and figures",
    "Checks",
  ])
    expect(screen.queryByRole("region", { name })).toBeNull();
  expect(screen.getByRole("region", { name: "Next step" })).toHaveTextContent(
    "Nothing needs your attention.",
  );
});

it("shows the draft’s review state and opens the latest report from Builds and reviews", async () => {
  backend({
    list_runs: [
      {
        run_id: "run",
        created: "2026-09-25T10:00:00Z",
        duration_secs: 60,
        input_path: "/research/paper.tex",
        input_name: "paper.tex",
        profile_name: "Paper review",
        status: "done",
        failed_steps: [],
        title: "Draft 7",
      },
      {
        run_id: "elsewhere",
        created: "2026-09-26T10:00:00Z",
        duration_secs: 60,
        input_path: "/other/paper.tex",
        input_name: "paper.tex",
        profile_name: "Other",
        status: "done",
        failed_steps: [],
        title: "",
      },
    ],
    workbench_project_review_links: [],
    list_projects: {
      projects: [
        {
          id: "collection",
          name: "Reviews",
          run_ids: ["run"],
          revision_list: { workspace_id: "ws" },
        },
      ],
      warnings: [],
    },
    sync_project_issue_ledger: {
      issues: [
        { id: "1", title: "Pre-trends", severity: "high", status: "regressed" },
        { id: "2", title: "Clustering", severity: "low", status: "open" },
      ],
    },
  });
  const data = home();
  data.ledger.staleClaims = ["claim"];
  mount(data);
  await waitFor(() =>
    expect(document.querySelector(".command-center")).toHaveTextContent(
      "2 review findings outstanding, 1 reported again",
    ),
  );
  fireEvent.click(screen.getByRole("button", { name: /^Builds and reviews/ }));
  const dialog = screen.getByRole("dialog", { name: "Builds and reviews" });
  fireEvent.click(
    within(dialog).getByRole("button", { name: "Inspect latest report" }),
  );
  expect(navigate).toHaveBeenCalledWith({ page: "history", runId: "run" });
  expect(invoke).not.toHaveBeenCalledWith(
    "workbench_binding_coverage",
    expect.anything(),
  );
});

it("hands the paper to the assistant to draft the project context without sending anything", async () => {
  backend({});
  const handlers = mount(home());
  fireEvent.click(button("Add the research question and context"));
  fireEvent.click(button("Draft from the paper"));
  expect(handlers.onAsk).toHaveBeenCalledWith(
    expect.stringContaining("propose notes for the project context"),
    [
      {
        role: "main",
        object: { kind: "paper", id: "rev", revision: "hash" },
      },
    ],
  );
});

it("keeps a conversation-only project to its conversations and loads nothing", () => {
  backend({});
  const data = home();
  data.papers = [];
  data.settings.body.manuscriptRevisionId = null;
  const handlers = mount(data, {
    workspace: { ...workspace, root: null },
    sessions: [
      session("Earlier idea", "2026-09-01"),
      session("Latest thread", "2026-09-03"),
    ],
  });
  expect(invoke).not.toHaveBeenCalled();
  const next = screen.getByRole("region", { name: "Next step" });
  expect(next).toHaveTextContent("Latest thread");
  fireEvent.click(within(next).getByRole("button", { name: "Resume" }));
  expect(handlers.onResume).toHaveBeenCalledWith("Latest thread");
  expect(
    screen.queryByRole("button", { name: "Builds and reviews" }),
  ).toBeNull();
});

it("suggests attaching the folder when a project has nothing yet", () => {
  backend({});
  const data = home();
  data.papers = [];
  const onAttachFolder = vi.fn();
  mount(data, { workspace: { ...workspace, root: null }, onAttachFolder });
  const next = screen.getByRole("region", { name: "Next step" });
  expect(next).toHaveTextContent("Attach the project folder");
  fireEvent.click(within(next).getByRole("button", { name: "Attach folder" }));
  expect(onAttachFolder).toHaveBeenCalledOnce();
  expect(screen.getByText("No folder attached")).toBeVisible();
});

it("says in plain words what version control holds and checks the remote only when asked", async () => {
  const repository = {
    branch: "main",
    head: "1111111",
    upstream: "origin/main",
    ahead: 0,
    behind: 0,
    fetchedAt: null,
    changed: 1,
    untracked: 0,
    conflicts: 0,
    changedPaths: ["paper/main.tex"],
    remote: {
      name: "origin",
      host: "github.com",
      owner: "mdroste",
      repo: "minwage",
      webUrl: "https://github.com/mdroste/minwage",
    },
    commits: [],
    incoming: [],
  };
  backend({
    workbench_repository_status: repository,
    workbench_repository_fetch: {
      ...repository,
      behind: 1,
      fetchedAt: new Date().toISOString(),
      incoming: [
        {
          sha: "2",
          author: "Sam Lee",
          date: "2026-09-30T10:00:00Z",
          subject: "Add commuting-zone clusters",
        },
      ],
    },
  });
  const { setTab } = mount(home());
  const summary = await screen.findByRole("button", {
    name: "Version control: 1 change not yet saved · Updates not checked",
  });
  expect(summary).not.toHaveTextContent(/main|ahead|behind/);
  expect(invoke).not.toHaveBeenCalledWith(
    "workbench_repository_fetch",
    expect.anything(),
  );
  const historyReads = () =>
    invoke.mock.calls.filter(
      ([command]) => command === "workbench_project_since",
    ).length;
  await waitFor(() => expect(historyReads()).toBeGreaterThan(0));
  const before = historyReads();
  fireEvent.click(button("Check GitHub for updates"));
  expect(
    await screen.findByRole("button", {
      name: "Version control: 1 change not yet saved · 1 new commit on GitHub",
    }),
  ).toBeVisible();
  // The new commits belong in what changed since the last visit.
  await waitFor(() => expect(historyReads()).toBeGreaterThan(before));
  expect(invoke).toHaveBeenCalledWith("workbench_repository_fetch", {
    workspaceId: "ws",
  });
  fireEvent.click(screen.getByRole("button", { name: /^Version control:/ }));
  expect(setTab).toHaveBeenCalledWith("version-control");
});

it("reports a remote that cannot be reached instead of failing silently", async () => {
  backend({
    workbench_repository_status: {
      branch: "main",
      head: "1",
      upstream: "origin/main",
      ahead: 0,
      behind: 0,
      fetchedAt: null,
      changed: 0,
      untracked: 0,
      conflicts: 0,
      changedPaths: [],
      remote: {
        name: "origin",
        host: "github.com",
        owner: "o",
        repo: "r",
        webUrl: "https://github.com/o/r",
      },
      commits: [],
      incoming: [],
    },
  });
  const reportError = vi.fn();
  mount(home(), { reportError });
  expect(
    await screen.findByRole("button", {
      name: "Version control: All changes saved to version history · Updates not checked",
    }),
  ).toBeVisible();
  fireEvent.click(button("Check GitHub for updates"));
  await waitFor(() =>
    expect(reportError).toHaveBeenCalledWith(
      "unavailable: workbench_repository_fetch",
    ),
  );
});

it("keeps unknown review status distinct from zero findings", async () => {
  backend({});
  mount(home());
  expect(screen.queryByText("0 outstanding")).toBeNull();
});

it("fills Pick up with saved documents and opens the full library from See all", async () => {
  backend({});
  const data = home();
  const original = data.papers[0];
  data.papers = Array.from({ length: 8 }, (_, i) => ({
    paper: { ...original.paper, id: `paper-${i}`, title: `Document ${i + 1}` },
    revision: { ...original.revision!, id: `revision-${i}` },
  }));
  const handlers = mount(data);
  await folderRead();
  const pickUp = screen.getByRole("region", { name: "Resume work" });
  expect(within(pickUp).getByText("Document 2")).toBeVisible();
  expect(within(pickUp).getByText("Document 4")).toBeVisible();
  expect(within(pickUp).queryByText("Document 5")).toBeNull();
  fireEvent.click(
    within(pickUp).getByRole("button", { name: "All documents" }),
  );
  expect(handlers.setTab).toHaveBeenCalledWith("documents");
});

it("preserves a new context note across closing the panel", async () => {
  backend({
    list_runs: [],
    list_projects: { projects: [], warnings: [] },
    workbench_project_review_links: [],
  });
  mount(home());
  const trigger = button("Add the research question and context");
  trigger.focus();
  fireEvent.click(trigger);
  fireEvent.click(button("Add note"));
  fireEvent.change(screen.getByRole("textbox", { name: "New note" }), {
    target: { value: "How does credit affect investment?" },
  });
  fireEvent.keyDown(document, { key: "Escape" });
  await waitFor(() => expect(trigger).toHaveFocus());
  fireEvent.click(trigger);
  expect(screen.getByRole("textbox", { name: "New note" })).toHaveValue(
    "How does credit affect investment?",
  );
});

it("switches project context to notes in a single modal and retains note drafts", async () => {
  backend({});
  const data = home();
  data.notes = [
    {
      id: "note",
      workspaceId: "ws",
      paperId: null,
      kind: "question",
      body: "What drives investment?",
      state: "accepted",
      origin: "user",
      pinned: true,
      revision: 1,
      createdAt: "",
      updatedAt: "",
    },
  ];
  data.notes.push({ ...data.notes[0], id: "note-2", body: "Another question" });
  mount(data);
  expect(screen.getByText("What drives investment?")).toBeVisible();
  const trigger = button("Edit project context");
  trigger.focus();
  fireEvent.click(trigger);
  expect(screen.getAllByRole("dialog")).toHaveLength(1);
  expect(trigger.closest("[inert]")).not.toBeNull();
  fireEvent.click(screen.getAllByRole("button", { name: "Edit note" })[0]);
  fireEvent.change(screen.getByRole("textbox", { name: "Edit note" }), {
    target: { value: "Unsaved question wording" },
  });
  const notesFilter = () =>
    screen.getByRole("combobox", { name: "Notes filter" });
  await chooseOption(userEvent.setup(), notesFilter(), "Suggested");
  expect(screen.queryByRole("textbox", { name: "Edit note" })).toBeNull();
  await chooseOption(userEvent.setup(), notesFilter(), "In context");
  expect(screen.getByRole("textbox", { name: "Edit note" })).toHaveValue(
    "Unsaved question wording",
  );
  fireEvent.keyDown(document, { key: "Escape" });
  await waitFor(() => expect(trigger).toHaveFocus());
  expect(trigger.closest("[inert]")).toBeNull();
  fireEvent.click(button("Edit project context"));
  expect(screen.getByRole("textbox", { name: "Edit note" })).toHaveValue(
    "Unsaved question wording",
  );
});

it("keeps panel controls disabled while a project write is pending and exposes save errors", async () => {
  backend({});
  mount(home(), { busy: true, error: "The project could not be saved." });
  fireEvent.click(button("Add the research question and context"));
  const dialog = screen.getByRole("dialog", { name: "Project context" });
  expect(
    within(dialog).getByRole("button", { name: "Add note" }),
  ).toBeDisabled();
  expect(
    within(dialog).getByRole("button", { name: "Close panel" }),
  ).toBeEnabled();
  expect(within(dialog).getByRole("alert")).toHaveTextContent(
    "The project could not be saved.",
  );
});

it("adds from a menu: documents, a folder, a note or an action item", async () => {
  backend({});
  const data = home();
  data.papers = [];
  const onImportPaper = vi.fn(),
    onAttachFolder = vi.fn();
  const { setTab } = mount(data, {
    workspace: { ...workspace, root: null },
    onImportPaper,
    onAttachFolder,
  });
  fireEvent.click(button("Add"));
  const menu = await screen.findByRole("menu", { name: "Add to project" });
  expect(
    within(menu)
      .getAllByRole("menuitem")
      .map((item) => item.textContent),
  ).toEqual([
    "Document…",
    "LaTeX folder…",
    "Project folder…",
    "Note",
    "Action item",
  ]);
  fireEvent.click(
    within(menu).getByRole("menuitem", { name: "LaTeX folder…" }),
  );
  expect(onImportPaper).toHaveBeenCalledWith(true);
  fireEvent.click(button("Add"));
  fireEvent.click(
    await screen.findByRole("menuitem", { name: "Project folder…" }),
  );
  expect(onAttachFolder).toHaveBeenCalledOnce();
  fireEvent.click(button("Add"));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Action item" }));
  expect(setTab).toHaveBeenLastCalledWith("tasks");
  expect(screen.queryByRole("dialog")).toBeNull();
});

it("opens project settings from the page, not a panel", () => {
  backend({});
  const { setTab } = mount(home());
  fireEvent.click(button("Project settings"));
  expect(setTab).toHaveBeenCalledWith("project-settings");
  expect(screen.queryByRole("dialog")).toBeNull();
});

it("keeps mixed work in Overview and lets the researcher resume the fourth row", async () => {
  backend({ workbench_project_map: projectMapFixture().map });
  localStorage.setItem(
    "pipeline.project.recent-work.ws",
    JSON.stringify(
      ["model.do", "draft.tex", "table.csv"].map((path, i) => ({
        id: path,
        tab: "files",
        location: { path },
        at: new Date(Date.now() - i * 60000).toISOString(),
        title: path,
      })),
    ),
  );
  const onOpenWork = vi.fn();
  const handlers = mount(home(), {
    sessions: [session("Discuss revisions", "2025-01-01T00:00:00Z")],
    onOpenWork,
  });
  await folderRead();
  const list = within(screen.getByRole("region", { name: "Resume work" }));
  expect(list.queryByText("table.csv")).toBeNull();
  fireEvent.click(list.getByRole("button", { name: "Show more" }));
  expect(list.getByRole("button", { name: "Show fewer" })).toHaveAttribute(
    "aria-expanded",
    "true",
  );
  expect(handlers.onResume).not.toHaveBeenCalled();
  expect(handlers.setTab).not.toHaveBeenCalled();
  fireEvent.click(list.getByText("table.csv"));
  expect(onOpenWork).toHaveBeenCalledWith(
    expect.objectContaining({ id: "table.csv" }),
  );
});
