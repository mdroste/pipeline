import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import userEvent from "@testing-library/user-event";
import ProjectActionItems from "./ProjectActionItems";
import { chooseOption } from "../../test/selectHelpers";
import { unsavedText } from "../../lib/unsavedText";
import { requestComposer } from "./composerRequest";
import type { SurfaceApi } from "./shared";
import type { ProjectRecord, ResearchTask } from "../../lib/projectClient";
const mocks = vi.hoisted(() => ({
  taskPage: vi.fn(),
  addToDashboard: vi.fn(),
}));
vi.mock("../../lib/projectClient", () => ({ projectClient: mocks }));
vi.mock("../dashboard/AddToDashboard", () => ({
  addToDashboard: mocks.addToDashboard,
}));
const older: ProjectRecord<ResearchTask> = {
  id: "old",
  workspaceId: "A",
  kind: "task",
  revision: 1,
  updatedAt: "old",
  body: {
    objective: "Older open action",
    status: "open",
    anchorId: null,
    expectedOutputs: [],
    expectedChecks: [],
  },
};
const props = (): SurfaceApi =>
  ({
    workspaceId: "A",
    workspace: { root: "/project" },
    data: {
      tasks: [],
      tasksCursor: { id: "cursor", updatedAt: "now" },
      anchors: [],
      fileAcceptance: true,
    },
    run: vi.fn(),
    setTaskId: vi.fn(),
    setTab: vi.fn(),
    act: vi.fn(),
  }) as unknown as SurfaceApi;
beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
});
it("finds old open work without manually loading completed pages", async () => {
  const api = props();
  mocks.taskPage.mockResolvedValue({ records: [older], nextCursor: null });
  render(<ProjectActionItems {...api} />);
  await screen.findByText("Older open action");
  expect(mocks.taskPage).toHaveBeenCalledWith("A", null, "", "open");
  fireEvent.click(screen.getByRole("button", { name: "Start an edit" }));
  expect(api.setTaskId).toHaveBeenCalledWith("old", older);
  expect(api.setTab).toHaveBeenCalledWith("edits");
  fireEvent.change(screen.getByRole("searchbox"), {
    target: { value: "older" },
  });
  await waitFor(() =>
    expect(mocks.taskPage).toHaveBeenLastCalledWith("A", null, "older", "open"),
  );
});
it("preserves a new item draft and persists the completed filter", async () => {
  mocks.taskPage.mockResolvedValue({ records: [], nextCursor: null });
  render(<ProjectActionItems {...props()} />);
  fireEvent.click(screen.getByRole("button", { name: "Add action item" }));
  fireEvent.change(screen.getByRole("textbox", { name: "New action item" }), {
    target: { value: "My unsaved item" },
  });
  await chooseOption(
    userEvent.setup(),
    screen.getByRole("combobox", { name: "Action items filter" }),
    "Done",
  );
  await waitFor(() =>
    expect(mocks.taskPage).toHaveBeenLastCalledWith("A", null, "", "completed"),
  );
  expect(screen.getByRole("textbox", { name: "New action item" })).toHaveValue(
    "My unsaved item",
  );
  expect(localStorage.getItem("pipeline.actionItems.filter")).toBe("completed");
});
it("discards stale query responses and offers retry", async () => {
  let resolve!: (v: unknown) => void;
  mocks.taskPage
    .mockImplementationOnce(
      () =>
        new Promise((r) => {
          resolve = r;
        }),
    )
    .mockRejectedValueOnce(new Error("Offline"))
    .mockResolvedValue({ records: [], nextCursor: null });
  render(<ProjectActionItems {...props()} />);
  await waitFor(() => expect(mocks.taskPage).toHaveBeenCalledOnce());
  fireEvent.change(screen.getByRole("searchbox"), {
    target: { value: "different" },
  });
  await screen.findByRole("alert");
  await act(async () => resolve({ records: [older], nextCursor: null }));
  expect(screen.queryByText("Older open action")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Retry" }));
  await screen.findByText("No matches.");
});

it("keeps the filtered list available to Dashboard from the keyboard", async () => {
  const user = userEvent.setup();
  mocks.taskPage.mockResolvedValue({ records: [], nextCursor: null });
  render(<ProjectActionItems {...props()} />);
  await user.type(screen.getByRole("searchbox"), "  verify  ");
  const options = screen.getByRole("button", {
    name: "Action item list options",
  });
  screen.getByRole("button", { name: "Add action item" }).focus();
  await user.tab();
  expect(options).toHaveFocus();
  await user.keyboard("{Enter}");
  expect(
    screen.getByRole("menuitem", { name: "Add this list to Dashboard" }),
  ).toHaveFocus();
  await user.keyboard("{Enter}");
  expect(mocks.addToDashboard).toHaveBeenCalledWith({
    kind: "actions",
    scope: "A",
    query: "verify",
  });
  expect(options).toHaveFocus();
  await chooseOption(
    user,
    screen.getByRole("combobox", { name: "Action items filter" }),
    "Done",
  );
  expect(
    screen.queryByRole("button", { name: "Action item list options" }),
  ).toBeNull();
});

it("resets both filters without clearing a draft, then cancels all three fields", async () => {
  const api = props();
  const user = userEvent.setup();
  mocks.taskPage.mockResolvedValue({ records: [], nextCursor: null });
  render(<ProjectActionItems {...api} />);
  const add = screen.getByRole("button", { name: "Add action item" });
  await user.click(add);
  const objective = screen.getByRole("textbox", { name: "New action item" });
  expect(objective).toHaveFocus();
  expect(unsavedText()).toEqual([]);
  await user.type(objective, "Check Table 4");
  expect(unsavedText()).toEqual(["new action item"]);
  await user.click(screen.getByText("Intended outputs and checks (optional)"));
  await user.type(screen.getByLabelText("Intended outputs"), "Table 4");
  await user.type(screen.getByLabelText("Checks to run"), "Rebuild");
  await chooseOption(
    user,
    screen.getByRole("combobox", { name: "Action items filter" }),
    "Done",
  );
  await user.type(screen.getByRole("searchbox"), "narrow");
  await user.click(screen.getByRole("button", { name: "Clear filters" }));
  expect(screen.getByRole("searchbox")).toHaveValue("");
  expect(localStorage.getItem("pipeline.actionItems.filter")).toBe("open");
  expect(objective).toHaveValue("Check Table 4");
  expect(screen.getByLabelText("Intended outputs")).toHaveValue("Table 4");
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(add).toHaveFocus();
  expect(unsavedText()).toEqual([]);
  expect(api.run).not.toHaveBeenCalled();
  expect(screen.queryByRole("textbox", { name: "New action item" })).toBeNull();
  await user.click(add);
  expect(screen.getByLabelText("New action item")).toHaveValue("");
  expect(screen.getByLabelText("Intended outputs")).toHaveValue("");
  expect(screen.getByLabelText("Checks to run")).toHaveValue("");
});

it("opens the new action item form when Overview’s Add asks for it", async () => {
  mocks.taskPage.mockResolvedValue({ records: [], nextCursor: null });
  requestComposer("A", "action-item");
  render(<ProjectActionItems {...props()} />);
  const field = screen.getByRole("textbox", { name: "New action item" });
  expect(field).toBeVisible();
  await waitFor(() => expect(field).toHaveFocus());
});
