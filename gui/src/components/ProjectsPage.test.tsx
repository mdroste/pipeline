import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import ProjectsPage from "./ProjectsPage";
import { router } from "../lib/router";

const confirmLeave = vi.hoisted(() => vi.fn());
const notify = vi.hoisted(() => vi.fn());
vi.mock("./DialogService", () => ({
  confirmDialog: confirmLeave,
  notify,
}));
const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

const project = {
  schema_version: 1,
  id: "paper",
  name: "Paper revision",
  description: "R&R",
  created: "2026-08-01T00:00:00Z",
  updated: "2026-08-02T00:00:00Z",
  run_ids: [] as string[],
};
const run = {
  run_id: "run_1",
  created: "2026-08-02T00:00:00Z",
  input_name: "paper.pdf",
  input_path: "/papers/paper.pdf",
  input_mode: "document",
  input_interpretation: "document",
  profile_id: "review",
  profile_name: "Review",
  provider: "codex",
  status: "done",
  duration_secs: 10,
  input_tokens: 10,
  output_tokens: 2,
  cached_input_tokens: 0,
  cache_write_input_tokens: 0,
  model_round_trips: 1,
  tool_calls: { text_file: 0, image: 0, web: 0, shell_or_other: 0, unknown: 0 },
  step_count: 1,
  artifact_count: 2,
  failed_steps: [],
  resumable: true,
  title: "Revision 2",
  tags: [],
};

describe("ProjectsPage", () => {
  beforeEach(() => {
    invoke.mockReset();
    invoke.mockImplementation(
      (command: string, args?: { included?: boolean }) => {
        if (command === "list_projects")
          return Promise.resolve({ projects: [project], warnings: [] });
        if (command === "list_runs") return Promise.resolve([run]);
        if (command === "sync_project_issue_ledger") {
          return Promise.resolve({
            schema_version: 1,
            project_id: project.id,
            updated: project.updated,
            issues: [],
            warnings: [],
          });
        }
        if (command === "set_project_run") {
          return Promise.resolve({
            ...project,
            run_ids: args?.included ? [run.run_id] : [],
          });
        }
        return Promise.reject(new Error(`unexpected command: ${command}`));
      },
    );
  });

  it("adds an existing run and opens it from the project", async () => {
    const user = userEvent.setup();
    const onOpenRun = vi.fn();
    render(<ProjectsPage onOpenRun={onOpenRun} />);

    expect(
      await screen.findByRole("heading", { name: "Paper revision" }),
    ).toBeVisible();
    expect(screen.getByRole("tab", { name: "Reports" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    expect(
      screen.queryByRole("textbox", { name: "Collection name" }),
    ).toBeNull();
    await user.click(screen.getByRole("button", { name: "Add report" }));
    await user.click(screen.getByRole("combobox", { name: "Report to add" }));
    await user.click(screen.getByRole("option", { name: /^Revision 2 · / }));
    await user.click(screen.getByRole("button", { name: "Add" }));
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("set_project_run", {
        projectId: "paper",
        runId: "run_1",
        included: true,
      }),
    );
    await user.click(await screen.findByRole("button", { name: "Revision 2" }));
    expect(onOpenRun).toHaveBeenCalledWith("run_1");
  });
  function twoProjects(
    update: (args: {
      id: string;
      name: string;
      description: string;
    }) => Promise<unknown>,
    initialProject = project,
  ) {
    const original = invoke.getMockImplementation()!;
    invoke.mockImplementation((command, args) => {
      if (command === "list_projects")
        return Promise.resolve({
          projects: [
            initialProject,
            { ...project, id: "other", name: "Other collection" },
          ],
          warnings: [],
        });
      if (command === "update_project") return update(args);
      return original(command, args);
    });
  }

  it("guards unsaved finding notes after a failed save and on a collection switch", async () => {
    twoProjects(vi.fn(), { ...project, run_ids: [run.run_id] });
    const original = invoke.getMockImplementation()!;
    invoke.mockImplementation(async (command, args) => {
      if (command === "sync_project_issue_ledger")
        return {
          project_id: args.projectId,
          warnings: [],
          issues: [
            {
              id: "finding",
              title: "First estimate",
              status: "open",
              note: "",
              created: project.created,
              updated: project.updated,
              decision_updated: "",
              severity: "high",
              section: "",
              occurrences: [],
            },
          ],
        };
      if (command === "update_project_issue")
        throw new Error("Drive unavailable");
      return original(command, args);
    });
    const user = userEvent.setup();
    const dirty = vi.fn();
    const register = vi.fn();
    const open = vi.fn(() => register.mock.calls.at(-1)![0]());
    render(
      <ProjectsPage
        onOpenRun={open}
        onDirtyChange={dirty}
        onSaveHandlerChange={register}
      />,
    );
    await user.click(await screen.findByRole("tab", { name: "Findings" }));
    await user.click(
      await screen.findByRole("button", { name: /^First estimate/ }),
    );
    const note = screen.getByLabelText("Note for First estimate");
    await user.type(note, "Keep this note");
    expect(dirty).toHaveBeenLastCalledWith(true);
    await user.click(screen.getByRole("button", { name: "Save note" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Drive unavailable",
    );
    confirmLeave.mockResolvedValueOnce(false);
    await user.click(screen.getByRole("tab", { name: "Reports" }));
    await user.click(screen.getByRole("button", { name: "Revision 2" }));
    await user.click(screen.getByRole("tab", { name: "Findings" }));
    expect(open).toHaveBeenCalledWith("run_1");
    expect(confirmLeave).toHaveBeenCalledTimes(1);
    expect(note).toHaveValue("Keep this note");
    confirmLeave.mockClear();
    const other = screen.getByRole("button", { name: /Other collection/ });
    confirmLeave.mockResolvedValueOnce(false);
    await user.click(other);
    expect(confirmLeave).toHaveBeenCalledTimes(1);
    expect(note).toHaveValue("Keep this note");
    expect(dirty).toHaveBeenLastCalledWith(true);
    confirmLeave.mockResolvedValueOnce(true);
    await user.click(other);
    await screen.findByRole("heading", { name: "Other collection" });
    await waitFor(() => expect(dirty).toHaveBeenLastCalledWith(false));
  });

  it("keeps a failed edit selected and retries before switching collections", async () => {
    const update = vi
      .fn()
      .mockRejectedValueOnce(new Error("Disk full"))
      .mockImplementation(async (args) => ({ ...project, ...args }));
    twoProjects(update);
    render(<ProjectsPage onOpenRun={vi.fn()} />);
    await screen.findByRole("heading", { name: "Paper revision" });
    fireEvent.click(screen.getByRole("button", { name: "Collection actions" }));
    fireEvent.click(await screen.findByRole("menuitem", { name: "Details…" }));
    await screen.findByRole("textbox", { name: "Collection name" });
    fireEvent.change(screen.getByLabelText("Collection name"), {
      target: { value: "Revised title" },
    });
    fireEvent.change(screen.getByLabelText("Collection description"), {
      target: { value: "Keep this description" },
    });
    fireEvent.click(screen.getByRole("button", { name: /Other collection/ }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Your changes have been kept",
    );
    expect(screen.getByLabelText("Collection name")).toHaveValue(
      "Revised title",
    );
    expect(screen.getByLabelText("Collection description")).toHaveValue(
      "Keep this description",
    );
    expect(
      screen.getByRole("button", { name: /Paper revision.*report/ }),
    ).toHaveAttribute("aria-current", "page");
    fireEvent.click(screen.getByRole("button", { name: /Other collection/ }));
    await screen.findByRole("heading", { name: "Other collection" });
    expect(update).toHaveBeenLastCalledWith({
      id: "paper",
      name: "Revised title",
      description: "Keep this description",
    });
  });

  it("serializes edits made during a write and drains them before switching", async () => {
    const writes: Array<{
      args: { id: string; name: string; description: string };
      resolve: (value: unknown) => void;
    }> = [];
    twoProjects(
      (args) => new Promise((resolve) => writes.push({ args, resolve })),
    );
    render(<ProjectsPage onOpenRun={vi.fn()} />);
    await screen.findByRole("heading", { name: "Paper revision" });
    fireEvent.click(screen.getByRole("button", { name: "Collection actions" }));
    fireEvent.click(await screen.findByRole("menuitem", { name: "Details…" }));
    await screen.findByRole("textbox", { name: "Collection name" });
    fireEvent.change(screen.getByLabelText("Collection name"), {
      target: { value: "First edit" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Save details" }));
    fireEvent.change(screen.getByLabelText("Collection name"), {
      target: { value: "Latest edit" },
    });
    fireEvent.click(screen.getByRole("button", { name: /Other collection/ }));
    expect(writes).toHaveLength(1);
    await act(async () => writes[0].resolve({ ...project, ...writes[0].args }));
    expect(writes).toHaveLength(2);
    expect(screen.getByLabelText("Collection name")).toHaveValue("Latest edit");
    expect(writes[1].args.name).toBe("Latest edit");
    await act(async () => writes[1].resolve({ ...project, ...writes[1].args }));
    await screen.findByRole("heading", { name: "Other collection" });
  });

  it("registers a save guard and rejects leaving with an invalid or failed draft", async () => {
    twoProjects(async () => {
      throw new Error("Read-only folder");
    });
    const register = vi.fn();
    const dirty = vi.fn();
    const { unmount } = render(
      <ProjectsPage
        onOpenRun={vi.fn()}
        onDirtyChange={dirty}
        onSaveHandlerChange={register}
      />,
    );
    await screen.findByRole("heading", { name: "Paper revision" });
    fireEvent.click(screen.getByRole("button", { name: "Collection actions" }));
    fireEvent.click(await screen.findByRole("menuitem", { name: "Details…" }));
    await screen.findByRole("textbox", { name: "Collection name" });
    const save = register.mock.calls[
      register.mock.calls.length - 1
    ][0] as () => Promise<boolean>;
    fireEvent.change(screen.getByLabelText("Collection name"), {
      target: { value: "" },
    });
    await act(async () => {
      expect(await save()).toBe(false);
    });
    expect(dirty).toHaveBeenLastCalledWith(true);
    fireEvent.change(screen.getByLabelText("Collection name"), {
      target: { value: "Keep this draft" },
    });
    await act(async () => {
      expect(await save()).toBe(false);
    });
    expect(screen.getByLabelText("Collection name")).toHaveValue(
      "Keep this draft",
    );
    unmount();
    expect(register).toHaveBeenLastCalledWith(null);
    expect(dirty).toHaveBeenLastCalledWith(false);
  });

  describe("with two collections", () => {
    const second = { ...project, id: "other", name: "Other collection" };
    beforeEach(() => {
      const single = invoke.getMockImplementation()!;
      invoke.mockImplementation((command: string, args?: never) =>
        command === "list_projects"
          ? Promise.resolve({ projects: [project, second], warnings: [] })
          : single(command, args),
      );
      router.init({ page: "projects" });
    });

    it("selects the collection the route names", async () => {
      router.init({ page: "projects", collectionId: "other" });
      render(<ProjectsPage onOpenRun={vi.fn()} />);
      expect(
        await screen.findByRole("heading", { name: "Other collection" }),
      ).toBeInTheDocument();
    });

    it("falls back to the first collection when the named one is gone", async () => {
      router.init({ page: "projects", collectionId: "deleted" });
      render(<ProjectsPage onOpenRun={vi.fn()} />);
      expect(
        await screen.findByRole("heading", { name: "Paper revision" }),
      ).toBeInTheDocument();
    });

    it("starts another collection at the top", async () => {
      render(<ProjectsPage onOpenRun={vi.fn()} />);
      await screen.findByRole("heading", { name: "Paper revision" });
      const main = screen.getByRole("main");
      main.scrollTop = 400;
      fireEvent.click(screen.getByRole("button", { name: /Other collection/ }));
      await screen.findByRole("heading", { name: "Other collection" });
      expect(main.scrollTop).toBe(0);
    });
  });

  it("leaves a project’s Revision list out of the collections", async () => {
    const single = invoke.getMockImplementation()!;
    invoke.mockImplementation((command: string, args?: never) =>
      command === "list_projects"
        ? Promise.resolve({
            projects: [
              {
                ...project,
                id: "kept",
                name: "Draft findings",
                revision_list: { workspace_id: "ws" },
              },
              project,
            ],
            warnings: [],
          })
        : single(command, args),
    );
    router.init({ page: "projects", collectionId: "kept" });
    render(<ProjectsPage onOpenRun={vi.fn()} />);
    expect(
      await screen.findByRole("heading", { name: "Paper revision" }),
    ).toBeInTheDocument();
    expect(screen.queryByText("Draft findings")).toBeNull();
  });

  it("keeps a long Trash list from crushing the collection list", async () => {
    render(<ProjectsPage onOpenRun={vi.fn()} />);
    await screen.findByRole("heading", { name: "Paper revision" });
    fireEvent.click(screen.getByRole("button", { name: /^Trash/ }));
    expect(screen.getByLabelText("Review collection Trash")).toHaveClass(
      "max-h-64",
      "overflow-y-auto",
    );
  });
});

it("lists the reports added before 'Add reports for same input' failed", async () => {
  const member = { ...project, run_ids: ["run_1"] };
  const second = { ...run, run_id: "run_2", title: "Revision 3" };
  const third = { ...run, run_id: "run_3", title: "Revision 4" };
  invoke.mockReset();
  invoke.mockImplementation((command: string, args?: { runId?: string }) => {
    if (command === "list_projects")
      return Promise.resolve({ projects: [member], warnings: [] });
    if (command === "list_runs") return Promise.resolve([run, second, third]);
    if (command === "sync_project_issue_ledger")
      return Promise.resolve({
        schema_version: 1,
        project_id: project.id,
        updated: project.updated,
        issues: [],
        warnings: [],
      });
    if (command === "set_project_run") {
      if (args?.runId === "run_3")
        return Promise.reject(new Error("That report is in the Trash."));
      return Promise.resolve({ ...member, run_ids: ["run_1", "run_2"] });
    }
    return Promise.reject(new Error(`unexpected command: ${command}`));
  });
  const user = userEvent.setup();
  render(<ProjectsPage onOpenRun={vi.fn()} />);
  await user.click(
    await screen.findByRole("button", { name: "Collection actions" }),
  );
  await user.click(
    await screen.findByRole("menuitem", { name: "Add reports for same input" }),
  );
  expect(await screen.findByText("That report is in the Trash.")).toBeVisible();
  await waitFor(() =>
    expect(screen.getAllByRole("button", { name: "Remove" })).toHaveLength(2),
  );
});

it("names a failed load and retries it", async () => {
  const single = invoke.getMockImplementation()!;
  let failed = false;
  invoke.mockImplementation((command: string, args?: never) => {
    if (command === "list_projects" && !failed) {
      failed = true;
      return Promise.reject(new Error("Disk offline"));
    }
    return single(command, args);
  });
  const user = userEvent.setup();
  render(<ProjectsPage onOpenRun={vi.fn()} />);
  const alert = await screen.findByRole("alert");
  expect(alert).toHaveTextContent("Couldn’t load review collections.");
  expect(alert).toHaveTextContent("Disk offline");
  await user.click(screen.getByRole("button", { name: "Retry" }));
  expect(
    await screen.findByRole("heading", { name: "Paper revision" }),
  ).toBeVisible();
  expect(screen.queryByRole("alert")).toBeNull();
});

it("moves a collection to Trash at once and brings it back with Undo", async () => {
  const single = invoke.getMockImplementation()!;
  let trashed = false;
  invoke.mockImplementation((command: string, args?: never) => {
    if (command === "delete_project") trashed = true;
    else if (command === "restore_trashed_project") trashed = false;
    else if (command === "list_projects")
      return Promise.resolve({
        projects: trashed ? [] : [project],
        warnings: [],
      });
    else return single(command, args);
    return Promise.resolve();
  });
  confirmLeave.mockClear();
  notify.mockClear();
  const user = userEvent.setup();
  render(<ProjectsPage onOpenRun={vi.fn()} />);
  await user.click(
    await screen.findByRole("button", { name: "Collection actions" }),
  );
  await user.click(
    await screen.findByRole("menuitem", { name: "Move to Trash" }),
  );
  await waitFor(() =>
    expect(notify).toHaveBeenCalledWith(
      "Moved “Paper revision” to Trash.",
      "info",
      expect.objectContaining({ label: "Undo" }),
    ),
  );
  expect(confirmLeave).not.toHaveBeenCalled();
  expect(screen.queryByRole("heading", { name: "Paper revision" })).toBeNull();

  act(() => notify.mock.calls[0][2].run());
  expect(
    await screen.findByRole("heading", { name: "Paper revision" }),
  ).toBeVisible();
  expect(invoke).toHaveBeenCalledWith("restore_trashed_project", {
    id: "paper",
  });
});

it("creates a collection from the page header’s one action", async () => {
  const single = invoke.getMockImplementation()!;
  invoke.mockImplementation((command: string, args?: never) =>
    command === "create_project"
      ? Promise.resolve({ ...project, id: "new", name: "Second paper" })
      : single(command, args),
  );
  const user = userEvent.setup();
  render(<ProjectsPage onOpenRun={vi.fn()} />);
  await screen.findByRole("heading", { name: "Paper revision" });
  expect(
    screen.getByRole("heading", { level: 1, name: "Review collections" }),
  ).toBeVisible();
  await user.click(screen.getByRole("button", { name: "New collection" }));
  await user.type(
    screen.getByRole("textbox", { name: "Name" }),
    "Second paper",
  );
  await user.click(screen.getByRole("button", { name: "Create" }));
  expect(invoke).toHaveBeenCalledWith("create_project", {
    name: "Second paper",
    description: null,
  });
  expect(
    await screen.findByRole("heading", { name: "Second paper" }),
  ).toBeVisible();
});
