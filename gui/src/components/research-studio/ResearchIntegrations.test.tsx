import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import Citations from "./Citations";
import GitHubCollaboration from "../version-control/GitHubCollaboration";
import ProjectChecks from "../project-surface/ProjectChecks";
import ProjectSnapshots from "../project-surface/ProjectSnapshots";
import userEvent from "@testing-library/user-event";
import { chooseOption } from "../../test/selectHelpers";
import type { ProjectHome } from "../../lib/projectClient";

const { invoke, save, open } = vi.hoisted(() => ({
  invoke: vi.fn(),
  save: vi.fn(),
  open: vi.fn(),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ save }));
vi.mock("@tauri-apps/plugin-shell", () => ({ open }));
beforeEach(() => {
  vi.clearAllMocks();
  invoke.mockResolvedValue([]);
});
afterEach(cleanup);

it("checks selected bibliography and draft text only on request, inserts a key, and marks a changed draft stale", async () => {
  const onInsert = vi.fn();
  invoke.mockResolvedValue({
    entries: [
      {
        key: "smith2024",
        title: "Growth",
        author: "Smith",
        path: "refs.bib",
        line: 2,
        warnings: [],
      },
    ],
    missing: ["unknown"],
    warnings: [],
    coverage: "Selected source only.",
    versions: { "refs.bib": "hash" },
    sourceHash: "draft",
  });
  const props = {
    workspaceId: "ws",
    paths: ["refs.bib"],
    sourcePath: "main.tex",
    sourceText: "\\cite{unknown}",
    checkpointId: null,
    disabled: false,
    onInsert,
  };
  const view = render(<Citations {...props} />);
  expect(invoke).not.toHaveBeenCalled();
  fireEvent.click(screen.getByText("Citations"));
  fireEvent.click(screen.getByText("Index and check citations"));
  expect(await screen.findByText("Missing keys: unknown")).toBeInTheDocument();
  expect(invoke).toHaveBeenCalledWith("workbench_citations", {
    workspaceId: "ws",
    request: {
      bibliographies: ["refs.bib"],
      sourcePath: "main.tex",
      sourceText: "\\cite{unknown}",
      checkpointId: null,
    },
  });
  fireEvent.click(screen.getByText("Insert citation"));
  expect(onInsert).toHaveBeenCalledWith("\\cite{smith2024}");
  view.rerender(<Citations {...props} sourceText="changed" />);
  expect(
    screen.getByText(/Text or selection changed; check again/),
  ).toBeInTheDocument();
  expect(invoke).toHaveBeenCalledTimes(1);
});

it("says no key is missing only for citations it read", async () => {
  const check = async (index: object) => {
    invoke.mockResolvedValue({
      entries: [],
      missing: [],
      warnings: [],
      citations: [],
      coverage: "",
      ...index,
    });
    const view = render(
      <Citations
        workspaceId="ws"
        paths={["refs.bib"]}
        sourcePath="notes.typ"
        sourceText="@key"
        checkpointId={null}
        disabled={false}
        onInsert={vi.fn()}
      />,
    );
    fireEvent.click(screen.getByText("Citations"));
    fireEvent.click(screen.getByText("Index and check citations"));
    await screen.findByText(/Checked this editor text/);
    const text = view.container.textContent ?? "";
    view.unmount();
    return text;
  };
  expect(
    await check({ checked: "none", warnings: ["Not checked: a reason."] }),
  ).not.toMatch(/No missing keys/);
  expect(await check({ checked: "some", citations: ["a"] })).toMatch(
    /No missing keys among the citations that could be read/,
  );
  expect(await check({ checked: "all", citations: ["a"] })).toMatch(
    /No missing keys in the checked text/,
  );
  expect(await check({ checked: "all" })).toMatch(
    /No citations in the checked text/,
  );
});

it("reads GitHub only on request and prevents a prepared PR from publishing after the local head changes", async () => {
  invoke.mockImplementation(async (command: string) =>
    command === "workbench_github_inspect"
      ? {
          id: "snapshot",
          body: {
            repository: "owner/repo",
            branch: "research",
            head: "abc",
            checkedAt: "2026-11-23T12:00:00Z",
            scope: "Exact commit",
            pullRequests: [],
            runs: [],
            issues: [],
          },
        }
      : "https://github.com/owner/repo/pull/1",
  );
  const view = render(
    <GitHubCollaboration workspaceId="ws" head="abc" onRefresh={vi.fn()} />,
  );
  expect(invoke).not.toHaveBeenCalled();
  fireEvent.click(screen.getByText("GitHub collaboration"));
  fireEvent.click(screen.getByText("Check pull requests and CI"));
  fireEvent.click(await screen.findByText("Prepare draft pull request"));
  fireEvent.change(screen.getByLabelText("Pull request title"), {
    target: { value: "Research update" },
  });
  fireEvent.change(screen.getByLabelText("Pull request description"), {
    target: { value: "Selected result\n\nCheck receipt" },
  });
  await waitFor(() =>
    expect(screen.getByText("Create draft on GitHub")).toBeEnabled(),
  );
  view.rerender(
    <GitHubCollaboration workspaceId="ws" head="newer" onRefresh={vi.fn()} />,
  );
  expect(screen.getByText("Create draft on GitHub")).toBeDisabled();
  expect(invoke).toHaveBeenCalledTimes(1);
  view.rerender(
    <GitHubCollaboration workspaceId="ws" head="abc" onRefresh={vi.fn()} />,
  );
  fireEvent.click(screen.getByText("Create draft on GitHub"));
  await waitFor(() =>
    expect(invoke).toHaveBeenCalledWith("workbench_github_draft", {
      workspaceId: "ws",
      request: {
        expectedHead: "abc",
        expectedRepository: "owner/repo",
        title: "Research update",
        base: "main",
        body: "Selected result\n\nCheck receipt",
      },
    }),
  );
});

it("loading check configuration and saving opt-in do not run analysis", async () => {
  invoke.mockImplementation(
    async (command: string, args: Record<string, unknown>) =>
      command === "workbench_check_policy"
        ? { revision: 1, body: args.policy }
        : [],
  );
  render(<ProjectChecks workspaceId="ws" />);
  expect(invoke).not.toHaveBeenCalled();
  fireEvent.click(screen.getByText("Configure and view history"));
  const optIn = await screen.findByLabelText(
    "Check after saving one of these files in Pipeline",
  );
  expect(optIn).not.toBeChecked();
  fireEvent.click(optIn);
  fireEvent.click(screen.getByText("Save check settings"));
  await screen.findByText("Settings saved.");
  expect(invoke).not.toHaveBeenCalledWith(
    "workbench_check_run",
    expect.anything(),
  );
  expect(invoke).toHaveBeenCalledWith(
    "workbench_check_policy",
    expect.objectContaining({
      policy: {
        enabled: true,
        sourcePath: "main.tex",
        bibliographies: ["references.bib"],
      },
    }),
  );
});

it("exports the selected immutable snapshot identity without recapturing current files", async () => {
  const snapshot = {
    id: "submitted",
    title: "Journal submission",
    createdAt: "2026-11-23T12:00:00Z",
    contentHash: "immutable-hash",
    body: {
      handoff: "Reproduction instructions",
      files: [{ path: "files/main.tex", hash: "old-bytes", size: 20 }],
    },
  };
  invoke.mockImplementation(
    async (command: string, args: Record<string, unknown>) =>
      command === "workbench_desk_records" && args.kind === "submission"
        ? [snapshot]
        : [],
  );
  save.mockResolvedValue("C:/exports/submission.zip");
  render(
    <ProjectSnapshots
      workspaceId="ws"
      data={
        {
          notes: [],
          tasks: [],
          papers: [],
          executions: [],
          applications: [],
          inventory: null,
        } as unknown as ProjectHome
      }
    />,
  );
  fireEvent.click(screen.getByText("Load snapshots and evidence"));
  fireEvent.click(await screen.findByText(/Journal submission ·/));
  fireEvent.click(screen.getByText("Export this snapshot"));
  await waitFor(() =>
    expect(invoke).toHaveBeenCalledWith("workbench_submission_export", {
      workspaceId: "ws",
      id: "submitted",
      expectedHash: "immutable-hash",
      path: "C:/exports/submission.zip",
    }),
  );
  expect(invoke).not.toHaveBeenCalledWith(
    "workbench_submission_capture",
    expect.anything(),
  );
});

it("adds references from Zotero to the bibliography and checks it again", async () => {
  invoke.mockImplementation(async (command: string, args: never) => {
    const { collection } = (args ?? {}) as { collection?: string };
    if (command === "workbench_zotero_preview")
      return {
        serverId: "s",
        collection: collection ?? "",
        start: 0,
        hasMore: false,
        items: collection
          ? [{ key: "ITEM0001", data: { title: "Minimum wages" } }]
          : [{ key: "COLL0001", data: { name: "Wages" } }],
      };
    if (command === "workbench_zotero_import")
      return { path: "b.bib", added: ["card1994"], present: ["ck94"] };
    if (command === "workbench_citations")
      return { entries: [], missing: [], warnings: [], coverage: "" };
    throw Error(command);
  });
  render(
    <Citations
      workspaceId="ws"
      paths={["a.bib", "b.bib"]}
      sourcePath="main.tex"
      sourceText=""
      checkpointId={null}
      disabled={false}
      onInsert={vi.fn()}
    />,
  );
  fireEvent.click(screen.getByText("Citations"));
  fireEvent.click(screen.getByText("Import references from Zotero"));
  fireEvent.click(screen.getByRole("button", { name: "Choose collection" }));
  fireEvent.click(await screen.findByRole("button", { name: "Wages" }));
  fireEvent.click(
    await screen.findByRole("checkbox", { name: "Minimum wages" }),
  );
  await chooseOption(
    userEvent.setup(),
    screen.getByRole("combobox", { name: "Add to" }),
    "b.bib",
  );
  fireEvent.click(
    screen.getByRole("button", { name: "Add selected to b.bib" }),
  );
  expect(
    await screen.findByText("Added 1 reference to b.bib. Already there: ck94."),
  ).toBeVisible();
  expect(invoke).toHaveBeenCalledWith("workbench_zotero_import", {
    workspaceId: "ws",
    checkpointId: null,
    path: "b.bib",
    serverId: "s",
    items: ["ITEM0001"],
  });
  expect(invoke).toHaveBeenCalledWith(
    "workbench_citations",
    expect.objectContaining({
      request: expect.objectContaining({ bibliographies: ["a.bib", "b.bib"] }),
    }),
  );
});
