// The panels behind the page's menu: Remotes, and Pull requests and checks.
import { fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import VersionControl from "./VersionControl";
import type { VersionControlState } from "../../lib/versionControlClient";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-shell", () => ({ open: vi.fn() }));

const repository = (folderPrefix = ""): VersionControlState => ({
  state: "ready",
  status: {
    branch: "main",
    head: "a".repeat(40),
    upstream: "origin/main",
    ahead: 0,
    behind: 0,
    fetchedAt: new Date().toISOString(),
    changed: 0,
    untracked: 0,
    conflicts: 0,
    changedPaths: [],
    remote: {
      name: "origin",
      host: "github.com",
      owner: "mdroste",
      repo: "minwage",
      provider: "github",
      webUrl: "https://github.com/mdroste/minwage",
    },
    commits: [],
    incoming: [],
  },
  files: [],
  filesTruncated: false,
  largeFiles: [],
  largeFilesCutShort: false,
  branches: [
    { name: "main", current: true, upstream: "origin/main", remoteRef: null },
  ],
  operation: null,
  operationMessage: null,
  outsideConflicts: 0,
  identity: { name: "Ada", email: "ada@example.org" },
  folderPrefix,
  canUndoCommit: false,
});
const stub = (state: VersionControlState, action?: Promise<unknown>) =>
  vi.mocked(invoke).mockImplementation(async (command: string) => {
    if (command === "workbench_version_control_state") return state;
    if (command === "workbench_version_control_action") return action;
    return undefined;
  });

// The page keeps its state by project, so each test gets a project of its own.
let projects = 0;
const page = () =>
  render(
    <VersionControl
      workspaceId={`panels-${++projects}`}
      active
      onAttachFolder={vi.fn()}
      onFilesChanged={vi.fn()}
    />,
  );
beforeEach(() => {
  localStorage.clear();
  vi.mocked(invoke).mockReset();
});

it("keeps the remote and pull request panels behind the menu", async () => {
  stub(repository());
  page();
  const more = await screen.findByRole("button", { name: "More actions" });
  expect(document.querySelector("details")).toBeNull();
  fireEvent.click(more);
  fireEvent.click(
    screen.getByRole("menuitem", { name: "Pull requests and checks…" }),
  );
  fireEvent.keyDown(
    screen.getByRole("dialog", { name: "Pull requests and checks" }),
    { key: "Escape" },
  );
  expect(more).toHaveFocus();

  fireEvent.click(more);
  fireEvent.click(screen.getByRole("menuitem", { name: "Remotes…" }));
  // Adding a remote opens over the panel and leads back to it.
  const add = screen.getByRole("button", { name: "Add remote…" });
  add.focus();
  fireEvent.click(add);
  fireEvent.keyDown(screen.getByRole("dialog", { name: "Change remote" }), {
    key: "Escape",
  });
  expect(screen.getByRole("dialog", { name: "Remotes" })).toBeVisible();
  expect(add).toHaveFocus();
});

it("shows a failed remote action in the panel that covers the page", async () => {
  let fail!: (error: unknown) => void;
  stub(repository(), new Promise((_resolve, reject) => (fail = reject)));
  page();
  fireEvent.click(await screen.findByRole("button", { name: "More actions" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Remotes…" }));
  const panel = within(screen.getByRole("dialog", { name: "Remotes" }));
  fireEvent.click(panel.getByRole("button", { name: "Check selected remote" }));
  expect(await panel.findByRole("button", { name: "Stop" })).toBeVisible();
  fail({ code: "git_failed", message: "The network is down." });
  expect(await panel.findByRole("alert")).toHaveTextContent(
    "The network is down.",
  );
  expect(screen.getAllByRole("alert")).toHaveLength(1);
});

it("says that only the project’s folder is shown", async () => {
  stub(repository("paper/"));
  page();
  fireEvent.mouseEnter(await screen.findByText("mdroste/minwage on GitHub"));
  expect(await screen.findByRole("tooltip")).toHaveTextContent(
    "github.com/mdroste/minwageShowing only this project’s folder in the repository",
  );
});
