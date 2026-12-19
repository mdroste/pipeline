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
import { requestComposer } from "./composerRequest";
import type { SurfaceApi } from "./shared";
import type { ProjectRecord, ResearchTask } from "../../lib/projectClient";
const mocks = vi.hoisted(() => ({ taskPage: vi.fn() }));
vi.mock("../../lib/projectClient", () => ({ projectClient: mocks }));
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
    "Completed",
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

it("opens the new action item form when Overview's Add asks for it", async () => {
  mocks.taskPage.mockResolvedValue({ records: [], nextCursor: null });
  requestComposer("A", "action-item");
  render(<ProjectActionItems {...props()} />);
  const field = screen.getByRole("textbox", { name: "New action item" });
  expect(field).toBeVisible();
  await waitFor(() => expect(field).toHaveFocus());
});
