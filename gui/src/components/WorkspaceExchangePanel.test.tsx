import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import WorkspaceExchangePanel from "./WorkspaceExchangePanel";
import { appEvents } from "../lib/appEvents";

const mocks = vi.hoisted(() => ({
  listExchangeConflicts: vi.fn(),
  listRecipeRuns: vi.fn(),
  previewProjectExchange: vi.fn(),
  exportProjectExchange: vi.fn(),
  inspectProjectExchange: vi.fn(),
  previewProjectExchangeImport: vi.fn(),
  importProjectExchange: vi.fn(),
  resolveExchangeConflict: vi.fn(),
  storageReport: vi.fn(),
  pruneStorage: vi.fn(),
  restoreTrash: vi.fn(),
  emptyTrash: vi.fn(),
  draftWorkflow: vi.fn(),
  home: vi.fn(),
  invoke: vi.fn(),
  open: vi.fn(),
  save: vi.fn(),
  confirmDialog: vi.fn(),
  navigate: vi.fn(),
  syncs: vi.fn(),
}));
vi.mock("../lib/workbench/recipeClient", () => ({ recipeClient: mocks }));
vi.mock("../lib/workbench/releaseClient", () => ({ releaseClient: mocks }));
vi.mock("../lib/projectClient", () => ({
  projectClient: { home: mocks.home },
}));
vi.mock("../hooks/useDropboxSync", () => ({
  useDropboxSync: () => ({ status: { config: { enabled: mocks.syncs() } } }),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.invoke }));
vi.mock("@tauri-apps/plugin-dialog", () => ({
  open: mocks.open,
  save: mocks.save,
}));
vi.mock("../lib/router", () => ({
  router: { navigate: mocks.navigate },
}));
vi.mock("./DialogService", () => ({
  confirmDialog: mocks.confirmDialog,
  notify: vi.fn(),
}));

const run = (action: () => Promise<void>) => void action();
const props = () => ({
  workspaceId: "ws",
  sessionId: "s1",
  busy: false,
  onAction: run,
  onError: vi.fn(),
});

beforeEach(() => {
  vi.clearAllMocks();
  mocks.listExchangeConflicts.mockResolvedValue([]);
  mocks.listRecipeRuns.mockResolvedValue([]);
  mocks.home.mockResolvedValue({
    tasks: [
      { id: "t1", body: { objective: "Done task", status: "completed" } },
      { id: "t2", body: { objective: "Open task", status: "open" } },
    ],
  });
});
afterEach(cleanup);

it("previews a package with the selected kinds and all papers, never conversations", async () => {
  mocks.previewProjectExchange.mockResolvedValue({
    objects: [{ kind: "task", id: "t", fingerprint: "f", title: "x" }],
    blobCount: 1,
    blobBytes: 2048,
    exclusions: [],
    externalReferences: [],
    limitations: ["Execution receipts are historical evidence"],
  });
  render(<WorkspaceExchangePanel {...props()} />);
  await screen.findByText("Done task");
  fireEvent.click(screen.getByLabelText("Accepted edits"));
  fireEvent.click(screen.getByText("Preview package"));
  await waitFor(() => expect(mocks.previewProjectExchange).toHaveBeenCalled());
  const [, selection] = mocks.previewProjectExchange.mock.calls[0];
  expect(selection.recordKinds).toContain("application");
  expect(selection.recordKinds).toContain("task");
  expect(selection).toMatchObject({ allPapers: true, allCompletedRuns: false });
  expect(selection.includeNotes).toBe(true);
  expect(Object.keys(selection)).not.toContain("sessionIds");
  await screen.findByText("Action items: 1");
  expect(
    screen.getByText("Execution receipts are historical evidence"),
  ).toBeInTheDocument();
});

it("chooses items by group and shows a partly chosen group as mixed", async () => {
  mocks.previewProjectExchange.mockResolvedValue({
    objects: [],
    blobCount: 0,
    blobBytes: 0,
    exclusions: [],
    externalReferences: [],
    limitations: [],
  });
  render(<WorkspaceExchangePanel {...props()} />);
  await screen.findByText("Done task");
  const notes = screen.getByLabelText("Notes and sources");
  const results = screen.getByLabelText("Results");
  expect(notes).toBeChecked();
  // Completed runs are left out unless asked for.
  expect(results).toBePartiallyChecked();
  fireEvent.click(results);
  expect(screen.getByLabelText("All completed runs")).toBeChecked();
  fireEvent.click(notes);
  expect(screen.getByLabelText("Sources")).not.toBeChecked();
  fireEvent.click(screen.getByLabelText("Action items"));
  expect(notes).toBePartiallyChecked();
  fireEvent.click(screen.getByText("Preview package"));
  await waitFor(() => expect(mocks.previewProjectExchange).toHaveBeenCalled());
  const [, selection] = mocks.previewProjectExchange.mock.calls[0];
  expect(selection).toMatchObject({
    includeNotes: false,
    includeSources: false,
    includeLedger: false,
    allPapers: true,
    includeCompiledPdfs: true,
    allCompletedRuns: true,
  });
  expect(selection.recordKinds).toEqual(
    expect.arrayContaining(["task", "response", "series", "build"]),
  );
  expect(selection.recordKinds).not.toContain("literature");
  // Any change makes the preview out of date.
  await screen.findByText(/0 records including linked material/);
  fireEvent.click(screen.getByLabelText("Paper files"));
  expect(screen.queryByText(/including linked material/)).toBeNull();
});

function mockPackage(importedInto: string[] = []) {
  mocks.open.mockResolvedValue("/tmp/coauthor.pwex");
  mocks.inspectProjectExchange.mockResolvedValue({
    path: "/tmp/coauthor.pwex",
    packageHash: "h",
    workspaceName: "Coauthor",
    sourceNamespace: "ns:ws",
    createdAt: "2026",
    workspaceRoot: null,
    counts: { task: 2 },
    blobCount: 0,
    blobBytes: 0,
    exclusions: [],
    externalReferences: 0,
    limitations: [],
    ownExport: false,
    importedInto,
  });
}

it("says to import a new project on one computer when Dropbox sync is on", async () => {
  mockPackage();
  const once = /as a new project on one computer only/;
  render(<WorkspaceExchangePanel {...props()} />);
  fireEvent.click(await screen.findByText("Inspect package…"));
  await screen.findByText("Preview import");
  expect(screen.queryByText(once)).toBeNull();
  cleanup();
  mocks.syncs.mockReturnValue(true);
  render(<WorkspaceExchangePanel {...props()} />);
  fireEvent.click(await screen.findByText("Inspect package…"));
  expect(await screen.findByText(once)).toBeInTheDocument();
});

it("defaults an import to a new separate project and records conflicts for review", async () => {
  mockPackage();
  mocks.previewProjectExchangeImport.mockResolvedValue({
    previewToken: "reviewed",
    targetWorkspaceId: null,
    new: 2,
    identical: 0,
    updated: 0,
    remapped: 0,
    conflicts: [],
    decisions: [],
    blobCount: 0,
    limitations: [],
  });
  mocks.importProjectExchange.mockResolvedValue({
    importId: "i",
    workspaceId: "ws2",
    new: 2,
    identical: 0,
    updated: 0,
    remapped: 0,
    conflicts: 0,
    blobs: 0,
    limitations: [],
  });
  const changed = vi.fn();
  const off = appEvents.on("projects-changed", changed);
  render(<WorkspaceExchangePanel {...props()} />);
  fireEvent.click(await screen.findByText("Inspect package…"));
  await screen.findByText("Preview import");
  expect(screen.getByLabelText("New project name")).toHaveValue(
    "Coauthor (imported)",
  );
  expect(screen.getByText("Preview import")).toBeDisabled();
  mocks.open.mockResolvedValueOnce("/papers/coauthor");
  fireEvent.click(screen.getByText("Choose project folder…"));
  await screen.findByText("/papers/coauthor");
  fireEvent.click(screen.getByText("Preview import"));
  await waitFor(() =>
    expect(mocks.previewProjectExchangeImport).toHaveBeenCalledWith(
      "/tmp/coauthor.pwex",
      {
        kind: "newWorkspace",
        name: "Coauthor (imported)",
        root: "/papers/coauthor",
      },
    ),
  );
  fireEvent.click(screen.getByText("Import"));
  await waitFor(() => expect(mocks.importProjectExchange).toHaveBeenCalled());
  expect(await screen.findByRole("status")).toHaveTextContent(
    "Imported 2 new items into “Coauthor (imported)”",
  );
  // The sidebar learns of the new project, and the imported package is not
  // offered again for a second copy.
  expect(changed).toHaveBeenCalled();
  off();
  expect(screen.queryByText("Preview import")).toBeNull();
  fireEvent.click(screen.getByText("Open “Coauthor (imported)”"));
  expect(mocks.navigate).toHaveBeenCalledWith({
    page: "workspace",
    projectId: "ws2",
    surface: "project",
  });
});

it("drops the link to an imported project when a later notice replaces the import notice", async () => {
  mockPackage();
  mocks.previewProjectExchangeImport.mockResolvedValue({
    previewToken: "reviewed",
    targetWorkspaceId: null,
    new: 1,
    identical: 0,
    updated: 0,
    remapped: 0,
    conflicts: [],
    decisions: [],
    blobCount: 0,
    limitations: [],
  });
  mocks.importProjectExchange.mockResolvedValue({
    importId: "i",
    workspaceId: "ws2",
    new: 1,
    identical: 0,
    updated: 0,
    remapped: 0,
    conflicts: 0,
    blobs: 0,
    limitations: [],
  });
  mocks.exportProjectExchange.mockResolvedValue({
    objectCount: 12,
    blobCount: 0,
    bytes: 0,
    path: "/tmp/out.pwex",
  });
  render(<WorkspaceExchangePanel {...props()} />);
  fireEvent.click(await screen.findByText("Inspect package…"));
  await screen.findByText("Preview import");
  mocks.open.mockResolvedValueOnce("/papers/coauthor");
  fireEvent.click(screen.getByText("Choose project folder…"));
  await screen.findByText("/papers/coauthor");
  fireEvent.click(screen.getByText("Preview import"));
  await waitFor(() =>
    expect(mocks.previewProjectExchangeImport).toHaveBeenCalled(),
  );
  fireEvent.click(screen.getByText("Import"));
  await screen.findByText("Open “Coauthor (imported)”");
  mocks.save.mockResolvedValueOnce("/tmp/out.pwex");
  fireEvent.click(screen.getByText("Export package…"));
  await waitFor(() =>
    expect(screen.getByRole("status")).toHaveTextContent("Exported 12 records"),
  );
  expect(screen.queryByText("Open “Coauthor (imported)”")).toBeNull();
});

it("merges by default a package from a sender this project imported before", async () => {
  mockPackage(["ws"]);
  mocks.previewProjectExchangeImport.mockResolvedValue({
    previewToken: "reviewed",
    targetWorkspaceId: "ws",
    new: 0,
    identical: 1,
    updated: 1,
    remapped: 0,
    conflicts: [],
    decisions: [],
    blobCount: 0,
    limitations: [],
  });
  mocks.importProjectExchange.mockResolvedValue({
    importId: "i",
    workspaceId: "ws",
    new: 0,
    identical: 1,
    updated: 1,
    remapped: 0,
    conflicts: 0,
    blobs: 0,
    limitations: [],
  });
  render(<WorkspaceExchangePanel {...props()} />);
  fireEvent.click(await screen.findByText("Inspect package…"));
  await screen.findByText("Preview import");
  expect(screen.getByLabelText("Import target")).toHaveAttribute(
    "data-value",
    "existingWorkspace",
  );
  expect(screen.getByText(/merges into it by default/)).toBeInTheDocument();
  expect(screen.queryByLabelText("New project name")).toBeNull();
  fireEvent.click(screen.getByText("Preview import"));
  await waitFor(() =>
    expect(mocks.previewProjectExchangeImport).toHaveBeenCalledWith(
      "/tmp/coauthor.pwex",
      { kind: "existingWorkspace", workspaceId: "ws" },
    ),
  );
  await screen.findByText(/1 updated \(changed only by the sender\)/);
  fireEvent.click(screen.getByText("Import"));
  await waitFor(() =>
    expect(mocks.importProjectExchange).toHaveBeenCalledWith(
      "/tmp/coauthor.pwex",
      { kind: "existingWorkspace", workspaceId: "ws" },
      expect.any(String),
      "reviewed",
    ),
  );
  expect(await screen.findByRole("status")).toHaveTextContent(
    /Updated 1 item\. Skipped 1 identical item\.$/,
  );
});

it("keeps a new project the default when another project imported from the sender", async () => {
  mockPackage(["other"]);
  render(<WorkspaceExchangePanel {...props()} />);
  fireEvent.click(await screen.findByText("Inspect package…"));
  await screen.findByText("Preview import");
  expect(screen.getByLabelText("Import target")).toHaveAttribute(
    "data-value",
    "newWorkspace",
  );
  expect(
    screen.getByText(/Another project imported from the same sender/),
  ).toBeInTheDocument();
});

it("resolves an open conflict either way through the client", async () => {
  mocks.listExchangeConflicts.mockResolvedValue([
    {
      id: "c1",
      importId: "i",
      objectKind: "note",
      objectId: "n1",
      local: { body: "a" },
      imported: { body: "b" },
      state: "open",
      recordedAt: "t",
    },
  ]);
  mocks.resolveExchangeConflict.mockResolvedValue({});
  render(<WorkspaceExchangePanel {...props()} />);
  fireEvent.click(await screen.findByText("Use theirs"));
  await waitFor(() =>
    expect(mocks.resolveExchangeConflict).toHaveBeenCalledWith(
      "ws",
      "c1",
      true,
    ),
  );
});

const conflict = (overrides: Record<string, unknown>) => ({
  id: "c1",
  importId: "i",
  objectKind: "note",
  objectId: "note_9f3",
  local: { body: "Use percent", revision: 4 },
  imported: { body: "Use log points", revision: 1 },
  state: "open",
  recordedAt: "t",
  relation: "both_changed",
  title: "Units for the headline",
  canTake: true,
  ...overrides,
});

it("lists open questions by title with a readable comparison and folds settled ones away", async () => {
  mocks.listExchangeConflicts.mockResolvedValue([
    conflict({}),
    conflict({ id: "c2", state: "kept_local", title: "Earlier note" }),
  ]);
  render(<WorkspaceExchangePanel {...props()} />);
  await screen.findByText("Research note: Units for the headline");
  expect(screen.queryByText(/note_9f3/)).toBeNull();
  expect(
    screen.getByText(/Changed here and by the sender/),
  ).toBeInTheDocument();
  expect(screen.getAllByText("Use theirs")).toHaveLength(1);
  expect(screen.getByText("Earlier import decisions")).toBeInTheDocument();
  expect(
    screen.getByText("Research note: Earlier note · Kept mine"),
  ).not.toBeVisible();
  fireEvent.click(screen.getByText("Compare"));
  expect(screen.getByRole("rowheader", { name: "Text" })).toBeInTheDocument();
  expect(screen.getByText("Use percent")).toBeInTheDocument();
  expect(screen.getByText("Use log points")).toBeInTheDocument();
  expect(screen.queryByText("Revision")).toBeNull();
});

it("labels an older imported copy and asks before taking it", async () => {
  mocks.listExchangeConflicts.mockResolvedValue([
    conflict({ relation: "sender_older" }),
  ]);
  mocks.confirmDialog.mockResolvedValueOnce(false);
  render(<WorkspaceExchangePanel {...props()} />);
  await screen.findByText(
    /Older than the version you last received from this sender/,
  );
  fireEvent.click(screen.getByText("Use theirs"));
  await waitFor(() => expect(mocks.confirmDialog).toHaveBeenCalled());
  expect(mocks.resolveExchangeConflict).not.toHaveBeenCalled();
  mocks.confirmDialog.mockResolvedValueOnce(true);
  mocks.resolveExchangeConflict.mockResolvedValue({});
  fireEvent.click(screen.getByText("Use theirs"));
  await waitFor(() =>
    expect(mocks.resolveExchangeConflict).toHaveBeenCalledWith(
      "ws",
      "c1",
      true,
    ),
  );
});

it("offers only Keep mine for a paper, with the reason", async () => {
  mocks.listExchangeConflicts.mockResolvedValue([
    conflict({ objectKind: "paper", title: "Main", canTake: false }),
  ]);
  render(<WorkspaceExchangePanel {...props()} />);
  await screen.findByText("Paper: Main");
  const take = screen.getByText("Use theirs");
  expect(take).toBeDisabled();
  expect(take).toHaveAccessibleDescription(/can’t be replaced/);
  expect(screen.getByText("Keep mine")).toBeEnabled();
});

it("clears an export preview when the selection changes", async () => {
  mocks.previewProjectExchange.mockResolvedValue({
    objects: [{ kind: "note", id: "n", fingerprint: "f", title: "x" }],
    blobCount: 0,
    blobBytes: 0,
    exclusions: [],
    externalReferences: [],
    limitations: [],
  });
  render(<WorkspaceExchangePanel {...props()} />);
  await screen.findByText("Done task");
  fireEvent.click(screen.getByText("Preview package"));
  await screen.findByText("Research notes: 1");
  fireEvent.click(screen.getByLabelText("Research notes"));
  expect(screen.queryByText("Research notes: 1")).toBeNull();
});

it("merges by default a package from the same project on the sender’s other computer", async () => {
  mockPackage();
  mocks.inspectProjectExchange.mockResolvedValue({
    ...(await mocks.inspectProjectExchange()),
    sameProjectInto: ["ws"],
  });
  render(<WorkspaceExchangePanel {...props()} />);
  fireEvent.click(await screen.findByText("Inspect package…"));
  await screen.findByText("Preview import");
  expect(screen.getByLabelText("Import target")).toHaveAttribute(
    "data-value",
    "existingWorkspace",
  );
  expect(
    screen.getByText(/another of the sender’s computers/),
  ).toBeInTheDocument();
});

it("previews a prune before moving anything and only offers disposable categories", async () => {
  mocks.storageReport.mockResolvedValue({
    root: "/r",
    activeJobs: 0,
    note: "n",
    trash: [],
    categories: [
      {
        key: "blobs_referenced",
        label: "Referenced blobs",
        bytes: 10,
        entries: 1,
        disposable: false,
        note: "",
      },
      {
        key: "blobs_unreferenced",
        label: "Orphan blobs",
        bytes: 20,
        entries: 2,
        disposable: true,
        note: "",
      },
    ],
  });
  mocks.pruneStorage.mockResolvedValue({
    entries: [
      { category: "blobs_unreferenced", path: "/r/blobs/x", bytes: 20 },
    ],
    bytes: 20,
    applied: false,
    trashIds: [],
  });
  render(<WorkspaceExchangePanel {...props()} />);
  fireEvent.click(await screen.findByText("Show disk use"));
  await screen.findByText("Orphan blobs");
  expect(screen.queryByLabelText("Remove Referenced blobs")).toBeNull();
  expect(screen.getByText("Move to Trash")).toBeDisabled();
  fireEvent.click(screen.getByLabelText("Remove Orphan blobs"));
  fireEvent.click(screen.getByText("Preview deletion"));
  await waitFor(() =>
    expect(mocks.pruneStorage).toHaveBeenCalledWith(
      ["blobs_unreferenced"],
      false,
    ),
  );
  await screen.findByText(/Choose Move to Trash to move/);
});

it("drafts a workflow only from completed steps and saves it as a file", async () => {
  mocks.draftWorkflow.mockResolvedValue({
    name: "Research follow-up",
    canonicalJson: "{}",
    fingerprint: "sha256:abcdefabcdefabcdef",
    steps: [{ id: "done_task", label: "Done task", source: "task t1" }],
    unsupported: ["Task expects an execution"],
    notes: [],
  });
  mocks.save.mockResolvedValue("/tmp/draft.json");
  mocks.invoke.mockResolvedValue(undefined);
  render(<WorkspaceExchangePanel {...props()} />);
  await screen.findByText("Done task");
  expect(screen.queryByText("Open task")).toBeNull();
  expect(screen.getByText("Draft workflow")).toBeDisabled();
  fireEvent.click(screen.getByLabelText("Done task", { exact: false }));
  fireEvent.click(screen.getByText("Draft workflow"));
  await waitFor(() =>
    expect(mocks.draftWorkflow).toHaveBeenCalledWith({
      workspaceId: "ws",
      name: "Research follow-up",
      recipeRunIds: [],
      taskIds: ["t1"],
      theoryIds: [],
    }),
  );
  await screen.findByText("Task expects an execution");
  fireEvent.click(screen.getByText("Save draft…"));
  // The app opens the save dialog and chooses the path; the panel only
  // suggests a name.
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith("workbench_studio_export_file", {
      suggestedName: "research-follow-up.json",
      content: "{}",
    }),
  );
  expect(mocks.save).not.toHaveBeenCalled();
});

it("drops step choices from another conversation before drafting a review", async () => {
  mocks.listRecipeRuns.mockImplementation(async (sessionId: string) =>
    sessionId === "s1"
      ? [{ id: "r1", status: "completed", recipe: { name: "Step from A" } }]
      : [],
  );
  mocks.draftWorkflow.mockResolvedValue({
    name: "Research follow-up",
    canonicalJson: "{}",
    fingerprint: "sha256:abcdefabcdefabcdef",
    steps: [],
    unsupported: [],
    notes: [],
  });
  const view = render(<WorkspaceExchangePanel {...props()} />);
  fireEvent.click(await screen.findByLabelText("Step from A"));
  fireEvent.click(screen.getByLabelText("Done task"));
  view.rerender(<WorkspaceExchangePanel {...props()} sessionId="s2" />);
  await waitFor(() => expect(mocks.listRecipeRuns).toHaveBeenCalledWith("s2"));
  await waitFor(() => expect(screen.queryByText("Step from A")).toBeNull());
  fireEvent.click(screen.getByText("Draft workflow"));
  await waitFor(() =>
    expect(mocks.draftWorkflow).toHaveBeenCalledWith(
      expect.objectContaining({ recipeRunIds: [], taskIds: ["t1"] }),
    ),
  );
});

it("invalidates changed prune categories and sends the reviewed token on apply", async () => {
  mocks.storageReport.mockResolvedValue({
    root: "/r",
    activeJobs: 0,
    note: "",
    trash: [],
    categories: [
      {
        key: "blobs_unreferenced",
        label: "Orphan blobs",
        bytes: 20,
        entries: 1,
        disposable: true,
        note: "",
      },
      {
        key: "job_scratch",
        label: "Job scratch",
        bytes: 30,
        entries: 1,
        disposable: true,
        note: "",
      },
    ],
  });
  mocks.pruneStorage.mockResolvedValue({
    entries: [],
    bytes: 0,
    applied: false,
    trashIds: [],
    previewToken: "reviewed",
  });
  render(<WorkspaceExchangePanel {...props()} />);
  fireEvent.click(await screen.findByText("Show disk use"));
  fireEvent.click(await screen.findByLabelText("Remove Orphan blobs"));
  fireEvent.click(screen.getByText("Preview deletion"));
  await waitFor(() => expect(screen.getByText("Move to Trash")).toBeEnabled());
  fireEvent.click(screen.getByLabelText("Remove Job scratch"));
  expect(screen.getByText("Move to Trash")).toBeDisabled();
  fireEvent.click(screen.getByText("Preview deletion"));
  await waitFor(() => expect(screen.getByText("Move to Trash")).toBeEnabled());
  fireEvent.click(screen.getByText("Move to Trash"));
  await waitFor(() =>
    expect(mocks.pruneStorage).toHaveBeenCalledWith(
      ["blobs_unreferenced", "job_scratch"],
      true,
      "reviewed",
    ),
  );
});

it("ignores a pending prune preview after its category selection changes", async () => {
  let finish!: (value: unknown) => void;
  mocks.storageReport.mockResolvedValue({
    root: "/r",
    activeJobs: 0,
    note: "",
    trash: [],
    categories: [
      {
        key: "blobs_unreferenced",
        label: "Orphan blobs",
        bytes: 20,
        entries: 1,
        disposable: true,
        note: "",
      },
    ],
  });
  mocks.pruneStorage.mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        finish = resolve;
      }),
  );
  render(<WorkspaceExchangePanel {...props()} />);
  fireEvent.click(await screen.findByText("Show disk use"));
  fireEvent.click(await screen.findByLabelText("Remove Orphan blobs"));
  fireEvent.click(screen.getByText("Preview deletion"));
  await waitFor(() => expect(finish).toBeDefined());
  fireEvent.click(screen.getByLabelText("Remove Orphan blobs"));
  await act(async () =>
    finish({
      entries: [],
      bytes: 0,
      applied: false,
      trashIds: [],
      previewToken: "stale",
    }),
  );
  expect(screen.getByText("Move to Trash")).toBeDisabled();
});

it("imports only into the target that was previewed", async () => {
  mockPackage();
  mocks.previewProjectExchangeImport.mockResolvedValue({
    previewToken: "reviewed",
    targetWorkspaceId: null,
    new: 2,
    identical: 0,
    updated: 0,
    remapped: 0,
    conflicts: [],
    decisions: [],
    blobCount: 0,
    limitations: [],
  });
  render(<WorkspaceExchangePanel {...props()} />);
  fireEvent.click(await screen.findByText("Inspect package…"));
  mocks.open.mockResolvedValueOnce("/papers/coauthor");
  fireEvent.click(await screen.findByText("Choose project folder…"));
  await screen.findByText("/papers/coauthor");
  fireEvent.click(await screen.findByText("Preview import"));
  await screen.findByText(/2 new/);
  expect(screen.getByText("Import")).toBeEnabled();

  fireEvent.click(screen.getByLabelText("Import target"));
  fireEvent.click(
    screen.getByRole("option", { name: "Merge into this project" }),
  );
  expect(screen.getByText("Import")).toBeDisabled();
  expect(screen.queryByText(/2 new/)).not.toBeInTheDocument();
  fireEvent.click(screen.getByText("Import"));

  fireEvent.click(screen.getByLabelText("Import target"));
  fireEvent.click(
    screen.getByRole("option", { name: "Into a new separate project" }),
  );
  fireEvent.click(screen.getByText("Preview import"));
  await waitFor(() => expect(screen.getByText("Import")).toBeEnabled());
  fireEvent.change(screen.getByLabelText("New project name"), {
    target: { value: "Renamed copy" },
  });
  expect(screen.getByText("Import")).toBeDisabled();
  expect(mocks.importProjectExchange).not.toHaveBeenCalled();
});

it("empties trash only after an explicit in-app confirmation", async () => {
  mocks.storageReport.mockResolvedValue({
    root: "/r",
    activeJobs: 0,
    note: "",
    trash: [
      {
        id: "t1",
        category: "job_scratch",
        sizeBytes: 10,
        originalPath: "/r/jobs/a",
      },
    ],
    categories: [],
  });
  mocks.emptyTrash.mockResolvedValue(undefined);
  mocks.confirmDialog.mockResolvedValueOnce(false);
  render(<WorkspaceExchangePanel {...props()} />);
  fireEvent.click(await screen.findByText("Show disk use"));
  fireEvent.click(await screen.findByText("Empty Trash"));
  await waitFor(() =>
    expect(mocks.confirmDialog).toHaveBeenCalledWith(
      "1 item in Trash will be deleted. This can’t be undone.",
      expect.objectContaining({
        title: "Permanently delete everything in Trash?",
        confirmLabel: "Delete permanently",
        destructive: true,
      }),
    ),
  );
  expect(mocks.emptyTrash).not.toHaveBeenCalled();

  mocks.confirmDialog.mockResolvedValueOnce(true);
  fireEvent.click(screen.getByText("Empty Trash"));
  await waitFor(() => expect(mocks.emptyTrash).toHaveBeenCalledTimes(1));
});
