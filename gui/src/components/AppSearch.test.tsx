import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import AppSearch from "./AppSearch";
import * as ranking from "../lib/searchRanking";
import { makeSettings } from "../test/settingsFixtures";

const mocks = vi.hoisted(() => ({
  navigate: vi.fn(),
  listWorkspaces: vi.fn(),
  index: vi.fn(),
  listRuns: vi.fn(),
  listTasks: vi.fn(),
  task: vi.fn(),
  paperSearch: vi.fn(),
  fileSearch: vi.fn(),
  messageSearch: vi.fn(),
  loadSettings: vi.fn(),
  home: vi.fn(),
  links: vi.fn(),
  report: vi.fn(),
  workspace: null as null | {
    projectId: string;
    projectName: string;
    openView: ReturnType<typeof vi.fn>;
  },
}));
vi.mock("./nav-rail/navRailSlot", () => ({
  useNavRailSlot: () => ({ workspace: mocks.workspace }),
}));
vi.mock("../lib/projectClient", () => ({
  projectClient: { home: mocks.home },
}));
vi.mock("../lib/workbench/releaseClient", () => ({
  listProjectReviewLinks: mocks.links,
}));
vi.mock("../lib/router", () => ({ router: { navigate: mocks.navigate } }));
vi.mock("../lib/workbench/workspaceClient", () => ({
  workspaceClient: { listWorkspaces: mocks.listWorkspaces },
}));
vi.mock("../lib/workbench/conversationClient", () => ({
  conversationClient: { index: mocks.index },
}));
vi.mock("../lib/reviewHistoryClient", () => ({
  reviewHistoryClient: { list: mocks.listRuns, report: mocks.report },
}));
vi.mock("../lib/taskClient", () => ({
  taskClient: { list: mocks.listTasks, get: mocks.task },
}));
vi.mock("../lib/workbench/researchClient", () => ({
  researchClient: { paperSearch: mocks.paperSearch },
}));
vi.mock("../lib/fileWorkspaceClient", () => ({
  workspaceFileAdapter: () => ({ search: mocks.fileSearch }),
}));
vi.mock("../lib/workbench/messageSearchClient", () => ({
  messageSearchClient: { search: mocks.messageSearch },
}));
vi.mock("../lib/settingsClient", () => ({
  settingsClient: { load: mocks.loadSettings },
}));
vi.mock("../lib/engineClient", () => ({
  engineClient: { list: () => Promise.resolve([]) },
}));

const props = () => ({
  onClose: vi.fn(),
  onOpenConversation: vi.fn(),
  onOpenRun: vi.fn(),
});

beforeEach(() => {
  mocks.loadSettings.mockResolvedValue({
    settings: makeSettings(),
    warnings: [],
  });
  mocks.task.mockResolvedValue({ scope: { workspaceId: null } });
  mocks.paperSearch.mockResolvedValue([]);
  mocks.fileSearch.mockResolvedValue({
    matches: [],
    searchedFiles: 0,
    skippedFiles: 0,
    onlineOnlyFiles: 0,
    truncated: false,
  });
  mocks.messageSearch.mockReset();
  mocks.messageSearch.mockResolvedValue({
    hits: [],
    nextCursor: null,
    conversations: 0,
    messages: 0,
  });
  mocks.workspace = null;
  mocks.home.mockResolvedValue({ papers: [], notes: [], inventory: null });
  mocks.links.mockResolvedValue([]);
  mocks.report.mockResolvedValue({ step_outputs: [] });
  mocks.navigate.mockClear();
  mocks.listWorkspaces.mockResolvedValue({
    workspaces: [{ id: "trade", name: "Trade paper", updatedAt: "2026-10-30" }],
  });
  mocks.index.mockResolvedValue({
    items: [
      {
        session: {
          id: "chat",
          title: "Bartik shares",
          workspaceId: null,
          updatedAt: "2026-10-30",
        },
        projectName: null,
      },
    ],
    nextCursor: null,
  });
  mocks.listRuns.mockResolvedValue([
    {
      run_id: "run",
      input_name: "spillovers.pdf",
      input_path: "/trade/spillovers.pdf",
      profile_name: "Auto",
    },
  ]);
  mocks.listTasks.mockResolvedValue([{ id: "task", name: "Citation check" }]);
});

const chip = (user: ReturnType<typeof userEvent.setup>, name: string) =>
  user.click(
    within(screen.getByRole("group", { name: "Result types" })).getByRole(
      "button",
      { name: new RegExp(`^${name}`) },
    ),
  );

const search = async (text: string) => {
  const user = userEvent.setup();
  await user.type(
    await screen.findByRole("combobox", { name: "Search Pipeline" }),
    text,
  );
  return user;
};

it("finds projects, project views, and automations through the router", async () => {
  const handlers = props();
  render(<AppSearch {...handlers} />);
  await screen.findByRole("option", { name: /^Trade paperProject$/ });

  const user = await search("responses");
  await user.keyboard("{Enter}");
  expect(mocks.navigate).toHaveBeenCalledWith({
    page: "workspace",
    projectId: "trade",
    surface: "project",
    destination: "responses",
  });
  expect(handlers.onClose).toHaveBeenCalled();
});

it("reaches each page of one kind with the arrow keys", async () => {
  const user = userEvent.setup();
  render(<AppSearch {...props()} />);
  await user.type(
    await screen.findByRole("combobox", { name: "Search Pipeline" }),
    "recurring{ArrowDown}{Enter}",
  );
  expect(mocks.navigate).toHaveBeenCalledWith({
    page: "tasks",
    view: "scheduled",
  });
});

it("opens conversations and reviews through their own paths", async () => {
  const handlers = props();
  const user = userEvent.setup();
  render(<AppSearch {...handlers} />);
  await user.click(await screen.findByRole("option", { name: /Bartik/ }));
  expect(handlers.onOpenConversation).toHaveBeenCalledWith("chat");

  await user.type(
    screen.getByRole("combobox", { name: "Search Pipeline" }),
    "spillovers",
  );
  await user.click(await screen.findByRole("option", { name: /spillovers/ }));
  expect(handlers.onOpenRun).toHaveBeenCalledWith("run");
});

it("keeps working when one source fails and marks results incomplete", async () => {
  mocks.listRuns.mockRejectedValue(new Error("offline"));
  render(<AppSearch {...props()} />);
  await search("citation");
  expect(
    await screen.findByRole("option", { name: /Citation check/ }),
  ).toBeVisible();
  await search("zzz");
  await waitFor(() =>
    expect(screen.getByText(/Results may be incomplete/)).toBeVisible(),
  );
});

it("ranks exact matches and lets each group expand", async () => {
  mocks.listTasks.mockResolvedValue(
    Array.from({ length: 12 }, (_, index) => ({
      id: String(index),
      name: index === 11 ? "Citation" : "Citation check " + index,
    })),
  );
  render(<AppSearch {...props()} />);
  const user = await search("Citation");
  expect(
    (await within(screen.getByRole("listbox")).findAllByRole("option"))[0],
  ).toHaveTextContent(/^Citation$/);
  expect(
    within(screen.getByRole("listbox")).getAllByRole("option"),
  ).toHaveLength(6);
  await user.click(
    screen.getByRole("button", { name: "Show all 12 automations" }),
  );
  expect(
    within(screen.getByRole("listbox")).getAllByRole("option"),
  ).toHaveLength(12);
});
it("orders multi-word matches by score, then name, across case and accents", async () => {
  mocks.listTasks.mockResolvedValue(
    [
      "Éclair citation check",
      "Citation checker",
      "citation Check b",
      "Citation check",
      "citation check a",
      "Citation only",
    ].map((name, index) => ({ id: String(index), name })),
  );
  render(<AppSearch {...props()} />);
  const user = await search("citation check");
  await waitFor(() =>
    expect(
      within(screen.getByRole("listbox"))
        .getAllByRole("option")
        .map((option) => option.textContent),
    ).toEqual([
      "Citation check",
      "citation check a",
      "citation Check b",
      "Citation checker",
      "Éclair citation check",
    ]),
  );
  await user.keyboard("{ArrowDown}{ArrowDown}");
  expect(
    within(screen.getByRole("listbox")).getByRole("option", {
      selected: true,
    }),
  ).toHaveTextContent("citation Check b");
});
it("keeps names available while retrying a failed source", async () => {
  mocks.listRuns.mockRejectedValueOnce(new Error("offline")).mockResolvedValue([
    {
      run_id: "retry",
      input_name: "Recovered review",
      input_path: "/trade/recovered.pdf",
      profile_name: "Paper",
    },
  ]);
  render(<AppSearch {...props()} />);
  const user = userEvent.setup();
  await screen.findByText(/Couldn't load Reviews/);
  expect(screen.getByRole("option", { name: /Citation check/ })).toBeVisible();
  await user.click(screen.getByRole("button", { name: "Retry search" }));
  expect(
    await screen.findByRole("option", { name: /Recovered review/ }),
  ).toBeVisible();
  expect(
    screen.queryByText(/Results may be incomplete/),
  ).not.toBeInTheDocument();
});

it("opens the exact saved document, note, file, and finding", async () => {
  mocks.home.mockResolvedValue({
    papers: [
      {
        paper: { id: "paper", title: "Trade manuscript" },
        revision: {
          id: "rev-7",
          contentHash: "abcdef12",
          entrypoint: "paper.tex",
        },
      },
    ],
    notes: [
      {
        id: "note-9",
        body: "Distinctive identification assumption",
        kind: "assumption",
        state: "accepted",
        revision: 2,
      },
    ],
    inventory: {
      body: {
        files: [{ path: "data/wages.csv", status: "present" }],
        capturedAt: "2026-11-24",
        complete: true,
      },
    },
  });
  mocks.report.mockResolvedValue({
    step_outputs: [
      {
        step_id: "findings",
        raw_text: JSON.stringify({
          issues: [
            {
              id: "f-3",
              title: "Missing controls",
              body: "Distinctive spillover explanation",
            },
          ],
        }),
      },
    ],
  });
  render(<AppSearch {...props()} />);
  const user = userEvent.setup();
  await chip(user, "Documents");
  await user.click(
    await screen.findByRole("option", { name: /Trade manuscript/ }),
  );
  expect(mocks.navigate).toHaveBeenLastCalledWith(
    expect.objectContaining({
      projectId: "trade",
      destination: "documents",
      revisionId: "rev-7",
    }),
  );
  await user.type(
    screen.getByRole("combobox", { name: "Search Pipeline" }),
    "identification",
  );
  await user.click(
    await screen.findByRole("option", { name: /Distinctive identification/ }),
  );
  expect(mocks.navigate).toHaveBeenLastCalledWith(
    expect.objectContaining({ destination: "memory", noteId: "note-9" }),
  );
  await user.clear(screen.getByRole("combobox", { name: "Search Pipeline" }));
  await user.click(await screen.findByRole("option", { name: /wages.csv/ }));
  expect(mocks.navigate).toHaveBeenLastCalledWith(
    expect.objectContaining({ destination: "files", file: "data/wages.csv" }),
  );
  await chip(user, "Reviews");
  await user.type(
    screen.getByRole("combobox", { name: "Search Pipeline" }),
    "spillover explanation",
  );
  await user.click(
    await screen.findByRole("option", { name: /Missing controls/ }),
  );
  expect(mocks.navigate).toHaveBeenLastCalledWith(
    expect.objectContaining({
      page: "history",
      runId: "run",
      findingId: "f-3",
    }),
  );
});

it("separates project scope from global actions and discloses unavailable content", async () => {
  mocks.workspace = {
    projectId: "trade",
    projectName: "Trade paper",
    openView: vi.fn(),
  };
  mocks.home.mockRejectedValue(new Error("offline"));
  render(<AppSearch {...props()} />);
  const user = userEvent.setup();
  expect(
    screen.getByRole("button", { name: "This project · Trade paper" }),
  ).toHaveAttribute("aria-pressed", "true");
  await screen.findByText(/Some sources are unavailable/);
  expect(
    screen.queryByRole("option", { name: /Bartik/ }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("option", { name: /Citation check/ }),
  ).not.toBeInTheDocument();
  await chip(user, "Documents");
  expect(
    await screen.findByText(/No matches in the results loaded so far/),
  ).toBeVisible();
  await chip(user, "All types");
  await user.type(
    screen.getByRole("combobox", { name: "Search Pipeline" }),
    "new review",
  );
  // Pages stay available inside This project.
  await user.click(screen.getByRole("option", { name: /^New review$/ }));
  expect(mocks.navigate).toHaveBeenLastCalledWith({ page: "main" });
  await user.clear(screen.getByRole("combobox", { name: "Search Pipeline" }));
  await user.click(
    screen.getByRole("button", { name: "This project · Trade paper" }),
  );
  await chip(user, "Conversations");
  expect(await screen.findByRole("option", { name: /Bartik/ })).toBeVisible();
});

it("finds a document by its contents and opens the matching passage", async () => {
  mocks.home.mockResolvedValue({
    papers: [
      {
        paper: { id: "p1", title: "Manuscript" },
        revision: {
          id: "v1",
          contentHash: "hash",
          entrypoint: "draft.pdf",
          textReference: "text",
          captureComplete: true,
        },
      },
    ],
    notes: [],
    inventory: null,
  });
  mocks.paperSearch.mockResolvedValue([
    {
      revisionId: "v1",
      contentHash: "hash",
      start: 200,
      end: 220,
      page: 3,
      line: 12,
      excerpt: "Evidence for a distinctive mechanism",
    },
  ]);
  render(<AppSearch {...props()} />);
  const user = await search("distinctive mechanism");
  await user.click(
    await screen.findByRole("option", {
      name: /Manuscript.*distinctive mechanism.*Page 3/,
    }),
  );
  expect(mocks.navigate).toHaveBeenLastCalledWith(
    expect.objectContaining({
      projectId: "trade",
      revisionId: "v1",
      documentStart: 200,
      documentEnd: 220,
      documentPage: 3,
    }),
  );
});

it("uses passage results in place of duplicate document-name results", async () => {
  mocks.home.mockResolvedValue({
    papers: [
      {
        paper: { id: "p1", title: "Distinctive manuscript" },
        revision: {
          id: "v1",
          contentHash: "hash",
          entrypoint: "draft.pdf",
          textReference: "text",
          captureComplete: true,
        },
      },
    ],
    notes: [],
    inventory: null,
  });
  mocks.paperSearch.mockResolvedValue([
    {
      revisionId: "v1",
      contentHash: "hash",
      start: 200,
      end: 211,
      page: 3,
      line: 12,
      excerpt: "Distinctive evidence",
    },
  ]);
  render(<AppSearch {...props()} />);
  await search("Distinctive");
  await screen.findByText(/Contents searched: 1 document and/);
  expect(
    screen.getAllByRole("option", { name: /Distinctive manuscript/ }),
  ).toHaveLength(1);
});
it("finds live file contents outside the saved inventory and opens their line", async () => {
  mocks.listWorkspaces.mockResolvedValue({
    workspaces: [
      { id: "trade", name: "Trade", root: "/trade", updatedAt: "2026" },
    ],
  });
  mocks.fileSearch.mockResolvedValue({
    matches: [{ path: "new/code.do", line: 73, text: "distinctive mechanism" }],
    searchedFiles: 1,
    skippedFiles: 0,
    onlineOnlyFiles: 0,
    truncated: false,
  });
  render(<AppSearch {...props()} />);
  const user = await search("distinctive mechanism");
  await user.click(
    await screen.findByRole("option", {
      name: /code.do.*distinctive mechanism/,
    }),
  );
  expect(mocks.navigate).toHaveBeenLastCalledWith(
    expect.objectContaining({
      file: "new/code.do",
      fileLine: 73,
      projectId: "trade",
    }),
  );
});
it("finds conversation messages and opens the conversation at the message", async () => {
  mocks.workspace = {
    projectId: "trade",
    projectName: "Trade paper",
    openView: vi.fn(),
  };
  const message = (itemId: string, excerpt: string) => ({
    sessionId: "talk",
    sessionTitle: "Standard errors",
    workspaceId: "trade",
    projectName: "Trade paper",
    itemId,
    speaker: itemId === "prompt" ? "you" : "assistant",
    runtime: itemId === "prompt" ? null : "claude",
    createdAt: "2026-03-01T09:00:05Z",
    excerpt,
  });
  const older = { updatedAt: "2026-03-01", sessionId: "talk", item: null };
  mocks.messageSearch
    .mockResolvedValueOnce({
      hits: [
        message(
          "answer",
          "We settled it. Cluster by firm, as treatment varies",
        ),
      ],
      nextCursor: older,
      conversations: 1,
      messages: 4,
    })
    .mockResolvedValueOnce({
      hits: [message("prompt", "Should we cluster by firm or by state?")],
      nextCursor: null,
      conversations: 0,
      messages: 2,
    });
  const handlers = props();
  render(<AppSearch {...handlers} />);
  const user = await search("cluster by firm");
  const answerName =
    /^Standard errors.*Cluster by firm.*Claude · Trade paper · /;
  await screen.findByRole("option", { name: answerName });
  expect(mocks.messageSearch).toHaveBeenCalledWith(
    "cluster by firm",
    "trade",
    null,
    20,
    expect.any(AbortSignal),
  );
  await user.click(screen.getByRole("button", { name: "Search details" }));
  expect(
    screen.getByText("Messages searched: newest 1 conversation."),
  ).toBeVisible();

  await user.click(
    screen.getByRole("button", { name: "Search older messages" }),
  );
  await screen.findByRole("option", { name: /cluster by firm or by state/ });
  expect(mocks.messageSearch).toHaveBeenLastCalledWith(
    "cluster by firm",
    "trade",
    older,
    20,
    expect.any(AbortSignal),
  );
  expect(
    screen.queryByRole("button", { name: "Search older messages" }),
  ).not.toBeInTheDocument();
  expect(screen.getByText("Messages searched: 1 conversation.")).toBeVisible();
  // Newest first, as the search returned them.
  expect(
    within(screen.getByRole("listbox"))
      .getAllByRole("option")
      .map((option) => option.textContent),
  ).toEqual([
    expect.stringMatching(/^Standard errors.*Cluster by firm.*Claude/),
    expect.stringMatching(/^Standard errors.*or by state.*You · Trade paper/),
  ]);

  await chip(user, "Conversations");
  await user.click(screen.getByRole("option", { name: answerName }));
  expect(handlers.onOpenConversation).toHaveBeenCalledWith("talk", "answer");
  expect(handlers.onClose).toHaveBeenCalled();
});

it("leaves messages out of other result types and says when they could not be searched", async () => {
  mocks.messageSearch.mockRejectedValue(new Error("store busy"));
  render(<AppSearch {...props()} />);
  const user = await search("cluster");
  await screen.findByText(/Couldn't search conversation messages/);
  const calls = mocks.messageSearch.mock.calls.length;
  await chip(user, "Documents");
  await waitFor(() =>
    expect(
      screen.queryByText(/Couldn't search conversation messages/),
    ).not.toBeInTheDocument(),
  );
  expect(mocks.messageSearch).toHaveBeenCalledTimes(calls);
});

it("includes project automations and preserves their project on opening", async () => {
  mocks.workspace = {
    projectId: "trade",
    projectName: "Trade",
    openView: vi.fn(),
  };
  mocks.task.mockResolvedValue({ scope: { workspaceId: "trade" } });
  render(<AppSearch {...props()} />);
  const user = await search("citation");
  await user.click(
    await screen.findByRole("option", { name: /Citation check/ }),
  );
  expect(mocks.navigate).toHaveBeenLastCalledWith({
    page: "tasks",
    taskId: "task",
    projectId: "trade",
  });
});

it("opens with recent work and compact coverage, without borrowing project tools on Home", async () => {
  mocks.listWorkspaces.mockResolvedValue({
    workspaces: [
      { id: "old", name: "A old project", updatedAt: "2026-10-01" },
      { id: "new", name: "Z recent project", updatedAt: "2026-11-01" },
    ],
  });
  render(<AppSearch {...props()} />);
  await screen.findByRole("option", { name: /Z recent project/ });
  expect(screen.queryByText("Project views")).toBeNull();
  expect(screen.getByText("Recent")).toBeVisible();
  expect(screen.getByPlaceholderText("Search Pipeline")).toBeVisible();
  expect(
    screen.getByRole("button", { name: "Show all 14 pages" }),
  ).toBeVisible();
  const options = within(screen.getByRole("listbox")).getAllByRole("option");
  expect(options[0]).toHaveTextContent("Z recent project");
  expect(
    screen.getByRole("button", { name: "Search details" }),
  ).toHaveAttribute("aria-expanded", "false");
  expect(screen.queryByText(/Enter at least 2 characters/)).toBeNull();
  // No visible heading: the dialog is named for assistive technology.
  expect(screen.getByRole("dialog", { name: "Search" })).toBeVisible();
  expect(screen.queryByRole("heading", { name: "Search" })).toBeNull();
});

it("finds settings and opens them at the setting", async () => {
  const handlers = props();
  render(<AppSearch {...handlers} />);
  const user = await search("theme");
  await user.click(
    await screen.findByRole("option", {
      name: /^AppearanceGeneral$/,
    }),
  );
  expect(mocks.navigate).toHaveBeenCalledWith({
    page: "settings",
    section: "general",
    targetId: "general-preferences",
  });
});

it("narrows results with type chips and clears them when nothing matches", async () => {
  render(<AppSearch {...props()} />);
  const user = await search("Bartik");
  await screen.findByRole("option", { name: /Bartik/ });
  await chip(user, "Settings");
  expect(screen.queryByRole("option", { name: /Bartik/ })).toBeNull();
  expect(await screen.findByText("No matches.")).toBeVisible();
  await user.click(screen.getByRole("button", { name: "Clear filters" }));
  expect(
    within(screen.getByRole("group", { name: "Result types" })).getByRole(
      "button",
      { name: "All types" },
    ),
  ).toHaveAttribute("aria-pressed", "true");
  expect(await screen.findByRole("option", { name: /Bartik/ })).toBeVisible();
});

it("opens the Conversations chip when another view asks for conversations", async () => {
  render(<AppSearch {...props()} initialKind="Conversations" />);
  expect(
    within(screen.getByRole("group", { name: "Result types" })).getByRole(
      "button",
      { name: "Conversations" },
    ),
  ).toHaveAttribute("aria-pressed", "true");
  expect(await screen.findByRole("option", { name: /Bartik/ })).toBeVisible();
  expect(screen.queryByRole("option", { name: /Trade paper/ })).toBeNull();
});

it("finds tool destinations in older projects from global search", async () => {
  mocks.listWorkspaces.mockResolvedValue({
    workspaces: [
      { id: "alpha", name: "First project", updatedAt: "2026-10-01" },
      { id: "beta", name: "Second project", updatedAt: "2026-10-02" },
    ],
  });
  render(<AppSearch {...props()} />);
  await screen.findByRole("option", { name: /Second project/ });
  await search("responses First");
  expect(
    await screen.findByRole("option", { name: /Responses.*First project/ }),
  ).toBeVisible();
});
it("keeps the keyboard choice as a higher ranked project arrives", async () => {
  let resolve!: (value: unknown) => void;
  mocks.listWorkspaces.mockImplementationOnce(
    () =>
      new Promise((done) => {
        resolve = done;
      }),
  );
  mocks.listTasks.mockResolvedValue([
    { id: "a", name: "Citation A" },
    { id: "b", name: "Citation B" },
    { id: "c", name: "Citation C" },
  ]);
  render(<AppSearch {...props()} />);
  const user = await search("Citation");
  await screen.findByRole("option", { name: /Citation C/ });
  await user.keyboard("{ArrowDown}{ArrowDown}");
  const row = within(screen.getByRole("listbox")).getByRole("option", {
    selected: true,
  });
  expect(row).toHaveTextContent("Citation C");
  resolve({
    workspaces: [{ id: "new", name: "Citation", updatedAt: "2026-10-30" }],
  });
  await screen.findByRole("option", { name: "Citation" });
  expect(
    within(screen.getByRole("listbox")).getByRole("option", { selected: true }),
  ).toBe(row);
  expect(
    screen.getByRole("combobox", { name: "Search Pipeline" }),
  ).toHaveAttribute("aria-activedescendant", row.id);
  await user.keyboard("{Enter}");
  expect(mocks.navigate).toHaveBeenCalledWith({ page: "tasks", taskId: "c" });
});

it("ranks once for each key while its searches wait for a pause", async () => {
  render(<AppSearch {...props()} />);
  const box = await screen.findByRole("combobox", { name: "Search Pipeline" });
  // The first letter also loads the settings it searches.
  fireEvent.change(box, { target: { value: "ba" } });
  await screen.findByRole("option", { name: /Bartik shares/ });
  await waitFor(() =>
    expect(screen.queryByText(/^(Loading|Searching)/)).not.toBeInTheDocument(),
  );
  const rank = vi.spyOn(ranking, "rankGroups");
  fireEvent.change(box, { target: { value: "bar" } });
  expect(rank).toHaveBeenCalledTimes(1);
  rank.mockRestore();
});
