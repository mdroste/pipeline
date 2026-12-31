import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import ProjectSettings from "./ProjectSettings";
import { makeProjectHome } from "../../test/projectSurfaceFixtures";
import type { RepositoryStatus } from "../../lib/repositoryClient";

const mocks = vi.hoisted(() => ({
  status: vi.fn(),
  fetch: vi.fn(),
  records: vi.fn(),
  mutate: vi.fn(),
}));
vi.mock("../../lib/repositoryClient", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../lib/repositoryClient")>()),
  repositoryClient: { status: mocks.status, fetch: mocks.fetch },
}));
vi.mock("../../lib/studioClient", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../lib/studioClient")>()),
  studioClient: { records: mocks.records, mutate: mocks.mutate },
}));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn().mockResolvedValue([]),
}));

const status = (remote: string | null): RepositoryStatus => ({
  branch: "main",
  head: "abc",
  upstream: null,
  ahead: 0,
  behind: 0,
  fetchedAt: null,
  changed: 0,
  untracked: 0,
  conflicts: 0,
  changedPaths: [],
  remote: remote
    ? { name: remote, host: "", owner: "", repo: "", webUrl: null }
    : null,
  commits: [],
  incoming: [],
});
const connection = (revision: number, active: boolean) => ({
  revision,
  body: {
    provider: "git",
    remoteName: "origin",
    webUrl: null,
    active,
    basis: "Existing clone",
    capabilities: ["pull", "push"],
  },
});

function settings(
  active: boolean,
  run = vi.fn(async (op) => op()),
  root = "/research",
) {
  return (
    <ProjectSettings
      {...({
        workspaceId: "workspace",
        data: makeProjectHome(),
        workspace: { root },
        act: vi.fn(),
        saveSettings: vi.fn(),
        reportError: vi.fn(),
        run,
        setTab: vi.fn(),
      } as unknown as Parameters<typeof ProjectSettings>[0])}
      active={active}
      section="repository"
      watch={false}
      setWatch={vi.fn()}
      onImportPaper={vi.fn()}
      onAttachFolder={vi.fn()}
    />
  );
}

beforeEach(() => {
  vi.clearAllMocks();
  mocks.records.mockResolvedValue([]);
});

it("shows a remote selected in Version control when settings are shown again", async () => {
  mocks.status.mockResolvedValue(status(null));
  const view = render(settings(true));
  expect(await screen.findByText(/No remote selected\./)).toBeVisible();

  view.rerender(settings(false));
  mocks.status.mockResolvedValue(status("origin"));
  view.rerender(settings(true));
  expect(await screen.findByText(/Selected: origin\./)).toBeVisible();
  expect(mocks.records).toHaveBeenCalledTimes(2);

  mocks.mutate.mockResolvedValue(connection(1, true));
  fireEvent.click(
    screen.getByRole("button", { name: "Connect existing folder" }),
  );
  await waitFor(() =>
    expect(mocks.mutate).toHaveBeenCalledWith("workspace", {
      action: "saveConnection",
      expectedRevision: 0,
      settings: expect.objectContaining({ remoteName: "origin" }),
    }),
  );
});

it("shows a Windows project folder without its verbatim prefix", async () => {
  mocks.status.mockResolvedValue(status(null));
  render(settings(true, undefined, "\\\\?\\G:\\GitHub\\jmp"));
  const connections = screen.getByRole("region", {
    name: "Project connections",
  });
  expect(within(connections).getByText("G:\\GitHub\\jmp")).toBeVisible();
  expect(connections).not.toHaveTextContent("\\\\?\\");
  await screen.findByRole("button", { name: "Connect existing folder" });
});

it("keeps a typed project link when the saved connection has not changed", async () => {
  mocks.status.mockResolvedValue(status("origin"));
  const view = render(settings(true));
  fireEvent.click(await screen.findByLabelText("Connect this folder through"));
  fireEvent.click(screen.getByRole("option", { name: "GitHub" }));
  fireEvent.change(screen.getByLabelText("Project link (optional)"), {
    target: { value: "https://github.com/me/paper" },
  });
  view.rerender(settings(false));
  view.rerender(settings(true));
  await waitFor(() => expect(mocks.records).toHaveBeenCalledTimes(2));
  expect(screen.getByLabelText("Project link (optional)")).toHaveValue(
    "https://github.com/me/paper",
  );
});

it("shows a connection made in the other settings view when shown again", async () => {
  mocks.status.mockResolvedValue(status("origin"));
  const view = render(settings(true));
  await screen.findByRole("button", { name: "Connect existing folder" });
  view.rerender(settings(false));
  mocks.records.mockResolvedValue([connection(1, true)]);
  view.rerender(settings(true));
  expect(
    await screen.findByRole("button", { name: "Disconnect…" }),
  ).toBeVisible();
});

it("reloads Git status and the connection after a rejected connection", async () => {
  mocks.status.mockResolvedValue(status(null));
  const failure = new Error(
    "Select this remote in Version control before connecting",
  );
  const caught: unknown[] = [];
  const run = vi.fn(async (op: () => Promise<unknown>) => {
    await op().catch((cause) => caught.push(cause));
  });
  render(settings(true, run));
  await screen.findByText(/No remote selected\./);
  mocks.status.mockResolvedValue(status("origin"));
  mocks.mutate.mockRejectedValue(failure);
  fireEvent.click(
    screen.getByRole("button", { name: "Connect existing folder" }),
  );
  expect(await screen.findByText(/Selected: origin\./)).toBeVisible();
  expect(mocks.records).toHaveBeenCalledTimes(2);
  // The rejection still reaches the caller, and nothing is retried.
  expect(caught).toEqual([failure]);
  expect(mocks.mutate).toHaveBeenCalledTimes(1);
});
