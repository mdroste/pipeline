import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { beforeEach, expect, it, vi } from "vitest";
import type { PDFDocumentProxy } from "pdfjs-dist/legacy/build/pdf.mjs";
import ProjectIndexPage from "./ProjectIndexPage";
import ProjectLocation from "./ProjectLocation";
import WorkspaceMenu from "./WorkspaceMenu";
import DocumentControls from "./project-surface/DocumentControls";
import DocumentMenuItems from "./project-surface/DocumentMenuItems";
import { useDocumentCommands } from "./project-surface/useDocumentCommands";
import OverviewAttention from "./project-surface/OverviewAttention";
import NotesList from "./project-surface/NotesList";
import ProjectActionItems from "./project-surface/ProjectActionItems";
import PdfThumbnails from "./file-workspace/PdfThumbnails";
import PdfReader from "./file-workspace/PdfReader";
import ImageViewer from "./file-workspace/viewers/ImageViewer";
import { router } from "../lib/router";
import { SHOW_IN_FOLDER } from "../lib/platform";
import { makeProjectHome } from "../test/projectSurfaceFixtures";
import { chooseOption } from "../test/selectHelpers";
import type { ProjectIndexItem } from "../lib/projectIndex";
import type { SurfaceApi } from "./project-surface/shared";
import type { ProjectRecord, ResearchTask } from "../lib/projectClient";
import type {
  PaperWithRevision,
  ResearchNote,
} from "../lib/workbench/researchTypes";
import type { Workspace } from "../lib/workbench/sessionTypes";
import type { OverviewRow } from "../lib/project-overview/types";

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  listWorkspaces: vi.fn(),
  open: vi.fn(),
  documentVersions: vi.fn(),
  updateDocument: vi.fn(),
  updateNote: vi.fn(),
  read: vi.fn(),
  taskPage: vi.fn(),
  viewers: [] as Array<{ pagesRotation: number }>,
}));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: mocks.invoke,
  convertFileSrc: (path: string) => path,
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn().mockResolvedValue(() => {}),
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));
vi.mock("@tauri-apps/plugin-shell", () => ({ open: mocks.open }));
vi.mock("../hooks/useConversationIndex", () => ({
  default: () => ({
    conversations: [],
    loading: false,
    error: null,
    refresh: vi.fn(),
  }),
}));
vi.mock("../lib/workbench/workspaceClient", () => ({
  workspaceClient: { listWorkspaces: mocks.listWorkspaces },
}));
vi.mock("../lib/workbench/researchClient", () => ({ researchClient: mocks }));
vi.mock("../lib/projectClient", () => ({ projectClient: mocks }));
// A page with words and a web link, as the PDF.js viewer draws it.
vi.mock("pdfjs-dist/legacy/build/pdf.mjs", () => ({
  GlobalWorkerOptions: {},
  getDocument: () => ({
    promise: Promise.resolve({
      numPages: 1,
      getPageLabels: async () => null,
      getOutline: async () => [],
      getPage: async () => ({
        getTextContent: async () => ({
          items: [{ str: "First line", hasEOL: true }, { str: "second" }],
        }),
      }),
    }),
    destroy: () => Promise.resolve(),
  }),
  PDFDataRangeTransport: class {},
}));
vi.mock("pdfjs-dist/legacy/web/pdf_viewer.mjs", () => ({
  EventBus: class {
    listeners = new Map<string, Array<(value: unknown) => void>>();
    on(name: string, listener: (value: unknown) => void) {
      this.listeners.set(name, [...(this.listeners.get(name) ?? []), listener]);
    }
    dispatch(name: string, value: unknown) {
      for (const listener of this.listeners.get(name) ?? []) listener(value);
    }
  },
  PDFViewer: class {
    currentScaleValue = "page-width";
    currentScale = 1;
    currentPageNumber = 1;
    pagesRotation = 0;
    pagesCount = 1;
    viewer: HTMLElement;
    bus: { dispatch: (name: string, value: unknown) => void };
    constructor(options: {
      viewer: HTMLElement;
      eventBus: { dispatch: (name: string, value: unknown) => void };
    }) {
      this.viewer = options.viewer;
      this.bus = options.eventBus;
      mocks.viewers.push(this);
    }
    setDocument(document: unknown) {
      this.viewer.innerHTML = document
        ? '<div class="page" data-page-number="1"><span>Words</span><a href="https://example.org/paper">Paper</a></div>'
        : "";
      if (document) this.bus.dispatch("pagesinit", {});
    }
    cleanup() {}
  },
  PDFLinkService: class {
    setViewer() {}
    setDocument() {}
  },
  PDFFindController: class {},
}));
const writeText = vi.fn(async (_text: string) => undefined);
beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  mocks.viewers.length = 0;
  // A property, not an assignment: user-event leaves a getter-only stub.
  Object.defineProperty(navigator, "clipboard", {
    value: { writeText },
    configurable: true,
  });
  mocks.open.mockResolvedValue(undefined);
});
/** The open menu's item names, in order. */
const menuItems = () =>
  Array.from(
    screen
      .getByRole("menu")
      .querySelectorAll<HTMLButtonElement>('[role^="menuitem"]'),
  );
const label = (item: Element) =>
  item.querySelector("span > span")?.textContent ?? item.textContent;
const items = () => menuItems().map(label);
/** Chooses an item, whether a plain item or a checked one. */
const choose = (name: string) => {
  const item = menuItems().find((candidate) => label(candidate) === name);
  if (!item) throw new Error(`No menu item named ${name}`);
  fireEvent.click(item);
};
const close = () =>
  fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
const SECTIONS = [
  "Overview",
  "Documents",
  "Files",
  "Reviews",
  "Changes",
  "Notes",
  "Conversations",
];

const project: ProjectIndexItem = {
  id: "networks",
  name: "Production networks",
  root: "C:/research/networks",
  missingRootAt: null,
  updatedAt: "2026-09-13T12:00:00Z",
  brief: null,
  conversation: null,
  activity: null,
  nextTask: null,
  proposedNotes: 0,
  interruptedEdits: 0,
};

it("gives a Projects row the project menu on right-click", async () => {
  mocks.invoke.mockResolvedValue([project]);
  const onOpenProject = vi.fn().mockResolvedValue(undefined);
  render(
    <ProjectIndexPage
      onOpenProject={onOpenProject}
      onResumeConversation={vi.fn()}
      onNewConversation={vi.fn()}
    />,
  );
  const row = await screen.findByRole("button", {
    name: "Production networks",
  });
  expect(fireEvent.contextMenu(row)).toBe(false);
  expect(items()).toEqual([
    "Open",
    "Go to…",
    "Copy folder path",
    "Rename project…",
    "Pin",
    "Project settings",
    "Delete project…",
  ]);
  choose("Go to…");
  const sections = within(screen.getByRole("menu", { name: "Go to…" }));
  expect(sections.getAllByRole("menuitem").map(label)).toEqual(SECTIONS);
  fireEvent.click(sections.getByRole("menuitem", { name: "Files" }));
  expect(screen.queryByRole("menu")).toBeNull();
  expect(onOpenProject).toHaveBeenCalledWith("networks", "files");
  await waitFor(() => expect(row).not.toBeDisabled());

  fireEvent.contextMenu(row);
  choose("Copy folder path");
  await waitFor(() =>
    expect(writeText).toHaveBeenCalledWith("C:/research/networks"),
  );
  fireEvent.contextMenu(row);
  choose("Pin");
  expect(localStorage.getItem("pipeline.projects.pinned")).toBe('["networks"]');
  const pinned = screen.getByRole("region", { name: "Pinned" });
  fireEvent.keyDown(
    within(pinned).getByRole("button", { name: project.name }),
    {
      key: "F10",
      shiftKey: true,
    },
  );
  expect(items()).toContain("Unpin");
});

it("opens the desk title's project menu and navigates within the project", async () => {
  router.init({ page: "workspace", projectId: "a" });
  router.setGuard(null);
  mocks.listWorkspaces.mockResolvedValue({
    workspaces: [{ id: "a", name: "Trade", root: "/work/trade" }],
  });
  render(<ProjectLocation projectId="a" name="Trade" disabled={false} />);
  fireEvent.contextMenu(
    screen.getByRole("button", { name: "Switch project: Trade" }),
  );
  // The folder comes with the project list, which loads for the menu.
  await waitFor(() => expect(items()).toContain("Copy folder path"));
  expect(items()).toEqual([
    "Go to…",
    "Copy folder path",
    "Rename project…",
    "Pin",
    "Project settings",
  ]);
  const goTo = screen.getByRole("menuitem", { name: "Go to…" });
  fireEvent.keyDown(goTo, { key: "ArrowRight" });
  const overview = screen.getByRole("menuitem", { name: "Overview" });
  expect(overview).toHaveFocus();
  fireEvent.keyDown(overview, { key: "ArrowDown" });
  const documents = screen.getByRole("menuitem", { name: "Documents" });
  expect(documents).toHaveFocus();
  fireEvent.keyDown(documents, { key: "ArrowLeft" });
  expect(goTo).toHaveFocus();
  expect(screen.queryByRole("menuitem", { name: "Documents" })).toBeNull();
  choose("Go to…");
  fireEvent.click(screen.getByRole("menuitem", { name: "Changes" }));
  await waitFor(() =>
    expect(router.route).toMatchObject({
      page: "workspace",
      projectId: "a",
      surface: "project",
      destination: "edits",
    }),
  );
  router.init({ page: "home" });
});

const document = (
  id: string,
  title: string,
  extra: Partial<PaperWithRevision["revision"]> = {},
): PaperWithRevision => ({
  paper: {
    id,
    workspaceId: "ws",
    title,
    role: "manuscript",
    documentType: "paper",
    archived: false,
    pinned: false,
    revision: 1,
    currentRevisionId: `${id}-2`,
    updatedAt: "2026-11-16T12:00:00Z",
    createdAt: "2026-11-01T12:00:00Z",
  },
  revision: {
    id: `${id}-2`,
    paperId: id,
    capturedAt: "2026-11-16T12:00:00Z",
    ...extra,
  } as PaperWithRevision["revision"],
});

it("shows the More menu's items when a document or the picker is right-clicked", async () => {
  mocks.documentVersions.mockResolvedValue([]);
  mocks.read.mockImplementation(async (_ws, id: string) => ({
    revision: { id, paperId: id.split("-")[0] },
  }));
  function Harness() {
    const [revisionId, onSelect] = useState<string | null>("paper-2");
    return (
      <>
        <output>{revisionId}</output>
        <DocumentControls
          data={{
            ...makeProjectHome(),
            papers: [document("paper", "Main paper"), document("deck", "Deck")],
          }}
          workspaceId="ws"
          revisionId={revisionId}
          onSelect={onSelect}
          run={async (work) => {
            await work();
          }}
          reportError={vi.fn()}
          onImport={vi.fn()}
        />
      </>
    );
  }
  render(<Harness />);
  const picker = screen.getByRole("button", {
    name: "Choose document and version",
  });
  fireEvent.click(screen.getByRole("button", { name: "More" }));
  const more = items();
  expect(more).toEqual(["Document details…", "Copy name", "Archive document"]);
  close();
  fireEvent.contextMenu(picker);
  expect(items()).toEqual(more);
  close();

  fireEvent.click(picker);
  const browser = screen.getByRole("region", { name: "Document browser" });
  fireEvent.contextMenu(within(browser).getByRole("button", { name: /Deck/ }));
  expect(items()).toEqual(["Read", "Copy name", "Archive document"]);
  choose("Read");
  expect(screen.getByRole("status")).toHaveTextContent("deck-2");
});

it("offers a document's actions on the Overview and shows its source file", async () => {
  mocks.invoke.mockResolvedValue(undefined);
  const onAction = vi.fn();
  const paper = document("paper", "Main paper", {
    entrypoint: "paper.tex",
    inputKind: "file",
  });
  function PaperMenu() {
    const commands = useDocumentCommands({
      data: { ...makeProjectHome(), papers: [paper] },
      workspace: { id: "ws", root: "C:/research" } as Workspace,
      onAction,
    });
    return (
      <WorkspaceMenu label="Actions for Main paper">
        <DocumentMenuItems actions={commands(paper)} />
      </WorkspaceMenu>
    );
  }
  render(<PaperMenu />);
  const actions = screen.getByRole("button", {
    name: "Actions for Main paper",
  });
  fireEvent.click(actions);
  expect(items()).toEqual([
    "Read",
    "Edit",
    "Compare",
    "Copy name",
    "Copy path",
    SHOW_IN_FOLDER,
    "Open externally",
  ]);
  choose("Edit");
  expect(onAction).toHaveBeenCalledWith({
    kind: "document",
    label: "Edit",
    revisionId: "paper-2",
    mode: "edit",
  });
  fireEvent.click(actions);
  choose(SHOW_IN_FOLDER);
  expect(mocks.invoke).toHaveBeenCalledWith("workbench_file_reveal", {
    request: expect.objectContaining({ workspaceId: "ws", path: "paper.tex" }),
  });
});

it("gives an attention row the same items on right-click as in its ⋯ menu", () => {
  const row: OverviewRow = {
    id: "task:1",
    text: "Draft the reply to referee 2",
    category: "task",
    action: { kind: "tab", label: "Open action item", tab: "tasks" },
  };
  const onPreferences = vi.fn();
  const onAction = vi.fn();
  render(
    <OverviewAttention
      rows={[row]}
      preferences={{}}
      onPreferences={onPreferences}
      onAction={onAction}
      preview
    />,
  );
  fireEvent.contextMenu(screen.getByText(row.text));
  const menu = items();
  expect(menu).toEqual([
    "Open action item",
    "Copy text",
    "Pin for today",
    "Later · 24 hours",
  ]);
  choose("Pin for today");
  expect(onPreferences).toHaveBeenCalledWith({
    "task:1": expect.objectContaining({ pinned: true }),
  });
  fireEvent.click(
    screen.getByRole("button", { name: `Actions for ${row.text}` }),
  );
  expect(items()).toEqual(menu);
  choose("Open action item");
  expect(onAction).toHaveBeenCalledWith(row.action);
});

const note = (
  id: string,
  state: ResearchNote["state"],
  body: string,
): ResearchNote => ({
  id,
  workspaceId: "ws",
  paperId: null,
  kind: "question",
  state,
  origin: "user",
  pinned: false,
  revision: 1,
  createdAt: "now",
  updatedAt: "now",
  body,
});

it("offers a note's actions, copy and settings on right-click", async () => {
  const data = makeProjectHome();
  data.notes = [
    note("kept", "accepted", "Which shocks matter?"),
    note("new", "proposed", "Assume constant returns"),
  ];
  const api = {
    data,
    workspaceId: "ws",
    run: vi.fn(),
    saveSettings: vi.fn(),
  } as unknown as SurfaceApi;
  render(<NotesList {...api} />);
  fireEvent.contextMenu(screen.getByText("Which shocks matter?"));
  expect(items()).toEqual([
    "Edit note",
    "Mark no longer current",
    "Copy note text",
    "Pin in project brief",
    "Hide from the assistant",
  ]);
  choose("Hide from the assistant");
  expect(api.saveSettings).toHaveBeenCalledWith({ excludedNoteIds: ["kept"] });
  fireEvent.contextMenu(screen.getByText("Which shocks matter?"));
  choose("Edit note");
  expect(screen.getByRole("textbox", { name: "Edit note" })).toHaveValue(
    "Which shocks matter?",
  );

  fireEvent.contextMenu(screen.getByText("Assume constant returns"));
  expect(items()).toEqual(["Accept", "Decline", "Copy note text"]);
  choose("Copy note text");
  await waitFor(() =>
    expect(writeText).toHaveBeenCalledWith("Assume constant returns"),
  );
});

it("gives the compact project context the same note items as the Notes page", async () => {
  const data = makeProjectHome();
  data.notes = [note("new", "proposed", "Assume constant returns")];
  const run = vi.fn();
  const api = {
    data,
    workspaceId: "ws",
    run,
    saveSettings: vi.fn(),
  } as unknown as SurfaceApi;
  render(<NotesList {...api} compact />);
  await chooseOption(
    userEvent.setup(),
    screen.getByRole("combobox", { name: "Notes filter" }),
    "All",
  );
  fireEvent.contextMenu(screen.getByText("Assume constant returns"));
  expect(items()).toEqual(["Accept", "Decline", "Copy note text"]);
  choose("Accept");
  expect(run).toHaveBeenCalledTimes(1);
});

it("sets an action item's status from its right-click menu", async () => {
  const task: ProjectRecord<ResearchTask> = {
    id: "t1",
    workspaceId: "A",
    kind: "task",
    revision: 3,
    updatedAt: "now",
    body: {
      objective: "Rerun the robustness table",
      status: "open",
      anchorId: null,
      expectedOutputs: [],
      expectedChecks: [],
    },
  };
  mocks.taskPage.mockResolvedValue({ records: [task], nextCursor: null });
  const api = {
    workspaceId: "A",
    workspace: { root: "/project" },
    data: { tasks: [], tasksCursor: null, anchors: [], fileAcceptance: true },
    run: vi.fn(),
    setTaskId: vi.fn(),
    setTab: vi.fn(),
    act: vi.fn(),
  } as unknown as SurfaceApi;
  render(<ProjectActionItems {...api} />);
  fireEvent.contextMenu(await screen.findByText(task.body.objective));
  expect(items()).toEqual([
    "Start an edit",
    "Copy text",
    "Open",
    "In progress",
    "Later",
    "Done",
    "Dropped",
  ]);
  choose("Done");
  expect(api.act).toHaveBeenCalledWith({
    action: "updateTask",
    taskId: "t1",
    expectedRevision: 3,
    status: "completed",
  });
});

it("goes to a thumbnail's page and copies its text once read", async () => {
  const pdf = {
    numPages: 2,
    getPage: vi.fn(async () => ({
      getViewport: () => ({ width: 100, height: 140 }),
      render: () => ({ cancel: vi.fn(), promise: new Promise(() => {}) }),
      getTextContent: async () => ({
        items: [{ str: "Results", hasEOL: true }, { str: "Table 2" }],
      }),
    })),
  } as unknown as PDFDocumentProxy;
  const onPage = vi.fn();
  render(<PdfThumbnails pdf={pdf} page={1} labels={[]} onPage={onPage} />);
  fireEvent.contextMenu(screen.getByRole("button", { name: "Open page 2" }));
  expect(items()).toEqual(["Go to page", "Copy page text"]);
  const copy = within(screen.getByRole("menu")).getByRole("menuitem", {
    name: /Copy page text/,
  });
  await waitFor(() => expect(copy).toBeEnabled());
  fireEvent.click(copy);
  await waitFor(() =>
    expect(writeText).toHaveBeenCalledWith("Results\nTable 2"),
  );
  fireEvent.contextMenu(screen.getByRole("button", { name: "Open page 2" }));
  choose("Go to page");
  expect(onPage).toHaveBeenCalledWith(2);
});

it("opens and copies a PDF link, and repeats the toolbar on a page", async () => {
  const { container } = render(
    <PdfReader
      documentKey="menus"
      title="Paper"
      load={async () => "JVBERg=="}
    />,
  );
  await screen.findByText("of 1");
  const page = container.querySelector(".page")!;
  fireEvent.contextMenu(page.querySelector("a")!);
  expect(items()).toEqual(["Open link", "Copy link"]);
  choose("Open link");
  expect(mocks.open).toHaveBeenCalledWith("https://example.org/paper");

  fireEvent.contextMenu(page.querySelector("span")!);
  expect(items()).toEqual([
    "Find…",
    "Copy page text",
    "Zoom in",
    "Zoom out",
    "Rotate clockwise",
    "Fit width",
    "Fit page",
    "100%",
  ]);
  choose("Rotate clockwise");
  expect(mocks.viewers[0].pagesRotation).toBe(90);
  fireEvent.contextMenu(page.querySelector("span")!);
  const copy = within(screen.getByRole("menu")).getByRole("menuitem", {
    name: /Copy page text/,
  });
  await waitFor(() => expect(copy).toBeEnabled());
  fireEvent.click(copy);
  await waitFor(() =>
    expect(writeText).toHaveBeenCalledWith("First line\nsecond"),
  );
});

it("repeats the image toolbar on right-click and its key opens the menu", () => {
  render(<ImageViewer src="x" alt="plot.png" bytes={2048} />);
  const image = screen.getByRole("img", { name: "plot.png" });
  Object.defineProperty(image, "naturalWidth", { value: 800 });
  Object.defineProperty(image, "naturalHeight", { value: 600 });
  fireEvent.load(image);
  fireEvent.contextMenu(image);
  expect(items()).toEqual([
    "Zoom in",
    "Zoom out",
    "Fit",
    "Actual size",
    "Rotate",
    "Copy image",
  ]);
  choose("Actual size");
  expect(image).toHaveStyle({ width: "800px" });
  fireEvent.keyDown(screen.getByRole("group", { name: "Image: plot.png" }), {
    key: "ContextMenu",
  });
  choose("Rotate");
  expect(image).toHaveStyle({ transform: "rotate(90deg)" });
});
