import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import VersionControl from "./VersionControl";
import type {
  HistoryCommit,
  VersionControlState,
} from "../../lib/versionControlClient";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-shell", () => ({ open: vi.fn() }));
vi.mock("../DialogService", () => ({
  confirmDialog: vi.fn(),
  notify: vi.fn(),
  promptDialog: vi.fn(),
}));

const repository = (status: object = {}): VersionControlState => ({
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
    ...status,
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
  folderPrefix: "",
  canUndoCommit: false,
});

const commit = (sha: string, overrides: Partial<HistoryCommit> = {}) => ({
  sha: sha.repeat(40),
  author: "Ada",
  date: "2026-10-01T10:00:00Z",
  subject: `Commit ${sha}`,
  isMerge: false,
  refs: [],
  unpushed: false,
  ...overrides,
});

const detail = (sha: string) => ({
  sha,
  author: "Ada",
  date: "2026-10-01T10:00:00Z",
  message: "A commit",
  files: [],
  filesTruncated: false,
});

const mock = vi.mocked(invoke);
const historyCalls = () =>
  mock.mock.calls.filter(
    ([command]) => command === "workbench_version_control_history",
  );

let projects = 0;
const openHistory = async () => {
  render(
    <VersionControl
      workspaceId={`history-${++projects}`}
      active
      onAttachFolder={vi.fn()}
      onFilesChanged={vi.fn()}
    />,
  );
  fireEvent.click(await screen.findByRole("radio", { name: "History" }));
};

beforeEach(() => {
  mock.mockReset();
});

it("reloads History after a push, though HEAD stays the same", async () => {
  let pushed = false;
  mock.mockImplementation(async (command: string) => {
    if (command === "workbench_version_control_state")
      return repository({ ahead: pushed ? 0 : 1 });
    if (command === "workbench_version_control_action") {
      pushed = true;
      return {
        state: repository({ ahead: 0 }),
        notice: null,
        undoneMessage: null,
      };
    }
    if (command === "workbench_version_control_history")
      return { commits: [commit("b", { unpushed: !pushed })], hasMore: false };
    if (command === "workbench_version_control_commit")
      return detail("b".repeat(40));
    return undefined;
  });
  await openHistory();
  expect(await screen.findByText("Not pushed")).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Push 1" }));
  await waitFor(() => expect(screen.queryByText("Not pushed")).toBeNull());
});

it("loads one older page at a time and never lists a commit twice", async () => {
  let release: () => void = () => {};
  mock.mockImplementation(async (command: string, args?: unknown) => {
    if (command === "workbench_version_control_state") return repository();
    if (command === "workbench_version_control_history") {
      const { skip } = args as { skip: number };
      if (!skip) return { commits: [commit("b")], hasMore: true };
      await new Promise<void>((resolve) => (release = resolve));
      return { commits: [commit("b"), commit("c")], hasMore: false };
    }
    if (command === "workbench_version_control_commit")
      return detail("b".repeat(40));
    return undefined;
  });
  await openHistory();
  const older = await screen.findByRole("button", {
    name: "Show older commits",
  });
  fireEvent.click(older);
  fireEvent.click(older);
  expect(
    await screen.findByRole("button", { name: "Loading older commits…" }),
  ).toBeDisabled();
  release();
  expect(await screen.findByText("Commit c")).toBeVisible();
  expect(screen.getAllByText("Commit b")).toHaveLength(1);
  expect(historyCalls()).toHaveLength(2);
});

it("shows a failed history read with a retry, not an empty history", async () => {
  let fail = true;
  mock.mockImplementation(async (command: string) => {
    if (command === "workbench_version_control_state") return repository();
    if (command === "workbench_version_control_history") {
      if (fail) throw new Error("index.lock is held by another Git process");
      return { commits: [commit("b")], hasMore: false };
    }
    if (command === "workbench_version_control_commit")
      return detail("b".repeat(40));
    return undefined;
  });
  await openHistory();
  expect(await screen.findByText(/index\.lock is held/)).toBeVisible();
  expect(screen.queryByText("No commits yet.")).toBeNull();
  fail = false;
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  expect(await screen.findByText("Commit b")).toBeVisible();
  expect(screen.queryByText(/index\.lock is held/)).toBeNull();
});

it("shows a failed commit read with a retry instead of a spinner", async () => {
  let fail = true;
  mock.mockImplementation(async (command: string) => {
    if (command === "workbench_version_control_state") return repository();
    if (command === "workbench_version_control_history")
      return { commits: [commit("b")], hasMore: false };
    if (command === "workbench_version_control_commit") {
      if (fail) throw new Error("git timed out");
      return detail("b".repeat(40));
    }
    return undefined;
  });
  await openHistory();
  expect(await screen.findByText(/git timed out/)).toBeVisible();
  // The failure stays with the commit, not in the page's action error.
  expect(screen.getAllByRole("alert")).toHaveLength(1);
  fail = false;
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  expect(
    await screen.findByText(/changed nothing in the project folder/),
  ).toBeVisible();
});
