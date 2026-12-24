// What Version control still holds after Pipeline restarts. Each launch loads
// the modules again, so only what reached storage is left.
import { beforeEach, expect, it, vi } from "vitest";
import type {
  ChangedFile,
  VersionControlState,
} from "../../lib/versionControlClient";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-shell", () => ({ open: vi.fn() }));
vi.mock("../DialogService", () => ({
  confirmDialog: vi.fn(async () => true),
  notify: vi.fn(),
  promptDialog: vi.fn(),
}));

const file = (
  path: string,
  overrides: Partial<ChangedFile> = {},
): ChangedFile => ({
  path,
  oldPath: null,
  status: "untracked",
  staged: false,
  unstaged: true,
  isDirectory: false,
  isSubmodule: false,
  nestedRepository: false,
  conflict: null,
  ...overrides,
});
const repository = (
  files: ChangedFile[],
  overrides: object = {},
): VersionControlState => ({
  state: "ready",
  status: {
    branch: "main",
    head: "a".repeat(40),
    upstream: null,
    ahead: 0,
    behind: 0,
    fetchedAt: null,
    changed: 0,
    untracked: 0,
    conflicts: 0,
    changedPaths: [],
    remote: null,
    commits: [],
    incoming: [],
  },
  files,
  filesTruncated: false,
  largeFiles: [],
  largeFilesCutShort: false,
  branches: [],
  operation: null,
  operationMessage: null,
  outsideConflicts: 0,
  identity: { name: "Ada", email: "ada@example.org" },
  folderPrefix: "",
  canUndoCommit: false,
  ...overrides,
});

const UNCHECKED = "pipeline.versionControl.unchecked.ws";
const MESSAGE = "pipeline.versionControl.message.ws";

/** Starts Pipeline with this repository, and returns the page's controls. */
async function launch(
  state: VersionControlState,
  after: VersionControlState = state,
) {
  document.body.innerHTML = "";
  vi.resetModules();
  const { fireEvent, render, screen, waitFor } =
    await import("@testing-library/react");
  const { invoke } = await import("@tauri-apps/api/core");
  const { default: VersionControl } = await import("./VersionControl");
  const actions: unknown[] = [];
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === "workbench_version_control_state")
      return actions.length ? after : state;
    if (command === "workbench_version_control_action") {
      actions.push((args as { action: unknown }).action);
      return { state: after, notice: null, undoneMessage: null };
    }
    if (command === "workbench_version_control_diff")
      return { kind: "diff", text: "" };
    return undefined;
  });
  const view = render(
    <VersionControl
      workspaceId="ws"
      active
      onAttachFolder={vi.fn()}
      onFilesChanged={vi.fn()}
    />,
  );
  await screen.findByLabelText("Commit summary");
  return {
    actions,
    quit: view.unmount,
    included: (path: string) =>
      screen.getByRole("checkbox", { name: `Include ${path}` }),
    toggle: (path: string) =>
      fireEvent.click(
        screen.getByRole("checkbox", { name: `Include ${path}` }),
      ),
    summary: () => screen.getByLabelText<HTMLInputElement>("Commit summary"),
    description: () =>
      screen.getByLabelText<HTMLTextAreaElement>("Commit description"),
    type: (label: string, value: string) =>
      fireEvent.change(screen.getByLabelText(label), { target: { value } }),
    click: (name: string | RegExp) =>
      fireEvent.click(screen.getByRole("button", { name })),
    choose: async (path: string, item: string) => {
      fireEvent.click(
        screen.getByRole("button", { name: `More actions for ${path}` }),
      );
      fireEvent.click(await screen.findByRole("menuitem", { name: item }));
    },
    waitFor,
  };
}

beforeEach(() => localStorage.clear());

const paper = file("paper.tex");
const interviews = file("data/interviews.csv");

it("keeps a file unchecked, and the unsent message, after a restart", async () => {
  let page = await launch(repository([paper, interviews]));
  page.toggle("data/interviews.csv");
  page.type("Commit summary", "Tighten the introduction");
  page.type("Commit description", "After the referee's first point.");
  page.quit();

  page = await launch(repository([paper, interviews]));
  expect(page.included("data/interviews.csv")).not.toBeChecked();
  expect(page.included("paper.tex")).toBeChecked();
  expect(page.summary().value).toBe("Tighten the introduction");
  expect(page.description().value).toBe("After the referee's first point.");
  page.click("Commit 1 file to main");
  await page.waitFor(() =>
    expect(page.actions).toEqual([
      {
        kind: "commit",
        paths: ["paper.tex"],
        summary: "Tighten the introduction",
        description: "After the referee's first point.",
      },
    ]),
  );
  await page.waitFor(() => expect(page.summary().value).toBe(""));
  page.quit();

  page = await launch(repository([paper, interviews]));
  expect(page.summary().value).toBe("");
  expect(page.included("data/interviews.csv")).not.toBeChecked();
});

it("keeps a file unchecked while it is off the list, across a restart", async () => {
  let page = await launch(repository([paper, interviews]));
  page.toggle("data/interviews.csv");
  page.quit();
  // Another branch has no such change.
  page = await launch(repository([paper]));
  page.type("Commit summary", "Edit");
  page.click("Commit 1 file to main");
  await page.waitFor(() => expect(page.actions).toHaveLength(1));
  page.quit();
  page = await launch(repository([paper, interviews]));
  expect(page.included("data/interviews.csv")).not.toBeChecked();
});

it("forgets a file once it is ignored or a merge commits it", async () => {
  let page = await launch(repository([paper, interviews]));
  page.toggle("data/interviews.csv");
  page.toggle("paper.tex");
  await page.choose("data/interviews.csv", "Add to .gitignore");
  await page.waitFor(() =>
    expect(JSON.parse(localStorage.getItem(UNCHECKED)!)).toEqual(["paper.tex"]),
  );
  page.quit();

  // Git commits everything a merge staged, and leaves the rest of the folder.
  page = await launch(
    repository(
      [
        file("paper.tex", {
          status: "modified",
          staged: true,
          unstaged: false,
        }),
        file("notes.md"),
      ],
      { operation: "merge", operationMessage: "Merge branch 'main'" },
    ),
    repository([file("notes.md")]),
  );
  page.click("Commit merge");
  await page.waitFor(() => expect(localStorage.getItem(UNCHECKED)).toBeNull());
  page.quit();
});

it("keeps an unchecked file out when it was renamed in Finder", async () => {
  const sized = (path: string, size: number) => file(path, { size });
  const old = sized("data/interviews.csv", 4200);
  const plain = sized("data/public.csv", 10);
  const renamed = sized("data/raw interviews.csv", 4200);
  let page = await launch(repository([paper, old, plain]));
  page.toggle(old.path);
  page.quit();
  // Another name, the same bytes, among other new files. Pipeline was closed.
  page = await launch(
    repository([paper, plain, renamed, sized("data/codebook.csv", 99)]),
  );
  expect(page.included(renamed.path)).not.toBeChecked();
  for (const path of ["paper.tex", plain.path, "data/codebook.csv"])
    expect(page.included(path)).toBeChecked();
  // Checked again, it stays checked.
  page.toggle(renamed.path);
  await page.waitFor(() => expect(page.included(renamed.path)).toBeChecked());
  page.quit();
  page = await launch(repository([paper, plain, renamed]));
  expect(page.included(renamed.path)).toBeChecked();
  page.toggle(renamed.path);
  page.quit();
  // Moved: the same name in another folder, or a new folder that may hold it.
  page = await launch(
    repository([
      paper,
      plain,
      sized("private/raw interviews.csv", 1),
      file("later", { isDirectory: true }),
    ]),
  );
  expect(page.included("private/raw interviews.csv")).not.toBeChecked();
  expect(page.included("later")).not.toBeChecked();
  expect(page.included("paper.tex")).toBeChecked();
});

it("keeps a tracked file out when Git lists it as deleted and added", async () => {
  const old = file("data/panel.dta", { status: "modified", size: 700 });
  let page = await launch(repository([paper, old]));
  page.toggle(old.path);
  page.quit();
  page = await launch(
    repository([
      paper,
      file(old.path, { status: "deleted" }),
      file("data/panel v2.dta", { size: 700 }),
    ]),
  );
  expect(page.included("data/panel v2.dta")).not.toBeChecked();
  expect(page.included(old.path)).not.toBeChecked();
});

it("leaves out an unchecked file that Git reports as renamed", async () => {
  const renamed = file("data/interviews 2026.csv", {
    status: "renamed",
    oldPath: "data/interviews.csv",
    staged: true,
    unstaged: false,
  });
  const tracked = file("data/interviews.csv", { status: "modified" });
  let page = await launch(repository([paper, tracked]));
  page.toggle("data/interviews.csv");
  page.quit();
  page = await launch(repository([paper, renamed]));
  expect(page.included(renamed.path)).not.toBeChecked();
  page.quit();
  // Unstaged again, the new name is a new file, with no word of the old one.
  page = await launch(
    repository([
      paper,
      file(renamed.path),
      file("data/interviews.csv", { status: "deleted" }),
    ]),
  );
  expect(page.included(renamed.path)).not.toBeChecked();
  expect(page.included("data/interviews.csv")).not.toBeChecked();
  page.quit();
  // Checked again, it stays checked.
  page = await launch(repository([paper, renamed]));
  page.toggle(renamed.path);
  await page.waitFor(() => expect(page.included(renamed.path)).toBeChecked());
  page.quit();
  page = await launch(repository([paper, renamed]));
  expect(page.included(renamed.path)).toBeChecked();
});

it("drops Git's merge message when the merge ended while Pipeline was closed", async () => {
  let page = await launch(
    repository([paper], {
      operation: "merge",
      operationMessage: "Merge branch 'main'",
    }),
  );
  await page.waitFor(() =>
    expect(page.summary().value).toBe("Merge branch 'main'"),
  );
  page.type("Commit description", "Kept both tables.");
  page.quit();
  page = await launch(repository([paper]));
  await page.waitFor(() => expect(page.summary().value).toBe(""));
  expect(page.description().value).toBe("Kept both tables.");
});

it.each([
  ["{", "{"],
  ["5", "5"],
  ['{"a":1}', "[]"],
  ['[1,null,"paper.tex"]', '{"summary":7,"description":null}'],
])("opens with damaged saved values %s and %s", async (list, message) => {
  localStorage.setItem(UNCHECKED, list);
  localStorage.setItem(MESSAGE, message);
  const page = await launch(repository([paper, interviews]));
  expect(page.included("data/interviews.csv")).toBeChecked();
  expect(page.included("paper.tex").ariaChecked ?? "").toBe("");
  expect((page.included("paper.tex") as HTMLInputElement).checked).toBe(
    !list.includes("paper.tex"),
  );
  expect(page.summary().value).toBe("");
  page.toggle("data/interviews.csv");
  page.type("Commit summary", "Still works");
  expect(JSON.parse(localStorage.getItem(MESSAGE)!).summary).toBe(
    "Still works",
  );
});

it("stores a list too long to keep as the folders that hold it", async () => {
  const many = Array.from({ length: 9000 }, (_, n) =>
    file(`data/a rather long folder name/interview-${n}.csv`),
  );
  localStorage.setItem(UNCHECKED, JSON.stringify(many.map((f) => f.path)));
  let page = await launch(repository([paper, many[0]]));
  page.toggle("paper.tex");
  expect(JSON.parse(localStorage.getItem(UNCHECKED)!)).toEqual([
    "data",
    "paper.tex",
  ]);
  page.quit();
  page = await launch(repository([paper, many[0], many[8999]]));
  expect(page.included(many[0].path)).not.toBeChecked();
  expect(page.included(many[8999].path)).not.toBeChecked();
});

it("keeps working when storage is full", async () => {
  const page = await launch(repository([paper, interviews]));
  const full = vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
    throw new DOMException("full", "QuotaExceededError");
  });
  try {
    page.toggle("data/interviews.csv");
    page.type("Commit summary", "Edit");
    expect(page.included("data/interviews.csv")).not.toBeChecked();
    expect(page.summary().value).toBe("Edit");
  } finally {
    full.mockRestore();
  }
});
