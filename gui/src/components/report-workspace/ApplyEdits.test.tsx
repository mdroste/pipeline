import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import type { EditSet } from "../../lib/reviewTypes";
import type { ReviewEditPlan } from "../../lib/studioClient";
import ApplyEdits from "./ApplyEdits";

const invoke = vi.hoisted(() => vi.fn());
const stage = vi.hoisted(() => vi.fn());
const navigate = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("../../lib/stageOutputEdits", () => ({ stageOutputEdits: stage }));
vi.mock("../../lib/router", async (original) => ({
  ...(await original<typeof import("../../lib/router")>()),
  router: { navigate },
}));

const set = {
  edits: [
    { id: "a", title: "Pads the result", page: 3, section: "Results" },
    { id: "b", title: "Moves a citation", page: 5 },
    { id: "c", title: "Slow start", page: 7 },
  ],
  brief: {},
} as unknown as EditSet;

const plan: ReviewEditPlan = {
  root: "draft/paper.tex",
  roots: ["draft/paper.tex", "old/paper.tex"],
  files: [{ path: "draft/intro.tex", content: "New.", hash: "h1" }],
  placed: [
    { edit: "a", place: 0, path: "draft/intro.tex", line: 4 },
    { edit: "a", place: 1, path: "draft/intro.tex", line: 9 },
  ],
  unplaced: [
    { edit: "b", place: 0, page: 5, reason: "reference" },
    { edit: "b", place: 2, page: 8, reason: "notFound" },
  ],
};

const project = (id: string, name: string, root: string | null) => ({
  id,
  name,
  root,
  missingRootAt: null,
  archivedAt: null,
  createdAt: "2026-12-01",
  updatedAt: "2026-12-01",
});
let projects: ReturnType<typeof project>[];
let notes: Record<string, { status: string }>;
let run = 0;

beforeEach(() => {
  invoke.mockReset();
  stage.mockReset().mockResolvedValue("checkpoint-1");
  navigate.mockReset().mockResolvedValue(true);
  projects = [
    project("p1", "Prices", "/work/prices"),
    project("p2", "Schools", "/work/schools"),
    project("p3", "No folder", null),
  ];
  notes = { a: { status: "accept" }, b: { status: "accept" } };
  invoke.mockImplementation(async (command: string) => {
    if (command === "get_annotations") return JSON.stringify(notes);
    if (command === "workbench_list_workspaces")
      return { workspaces: projects, nextCursor: null };
    if (command === "workbench_review_edit_plan") return plan;
    throw new Error(command);
  });
});

async function open(inputPath = "/work/schools/draft/paper.pdf") {
  const user = userEvent.setup();
  render(<ApplyEdits runId={`run-${++run}`} set={set} inputPath={inputPath} />);
  await user.click(screen.getByRole("button", { name: "Apply to LaTeX…" }));
  return { user, dialog: await screen.findByRole("dialog") };
}

it("plans the accepted edits for the project that holds the paper", async () => {
  const { user, dialog } = await open();
  expect(
    await within(dialog).findByText(/^2 changes in 1 file\./),
  ).toBeVisible();
  expect(invoke).toHaveBeenCalledWith("workbench_review_edit_plan", {
    workspaceId: "p2",
    runId: `run-${run}`,
    accepted: [{ edit: "a" }, { edit: "b" }],
    root: null,
  });
  // What is left says why, by the number the report gives the edit.
  const left = within(dialog).getByRole("region", {
    name: "Left to make by hand",
  });
  expect(left).toHaveTextContent(
    "2. Moves a citationpp. 5, 8 · Changes a citation or cross-reference",
  );

  await user.click(
    within(dialog).getByRole("button", { name: "Propose 2 changes" }),
  );
  expect(stage).toHaveBeenCalledWith(
    "p2",
    "2 changes from the Deslopify review of paper.pdf",
    [
      {
        source: {
          path: "draft/intro.tex",
          hash: "h1",
          content: "",
          checkpointId: null,
        },
        content: "New.",
      },
    ],
  );
  expect(navigate).toHaveBeenCalledWith({
    page: "workspace",
    projectId: "p2",
    surface: "project",
    destination: "edits",
    editId: "checkpoint-1",
  });
  expect(screen.queryByRole("dialog")).toBeNull();
});

it("asks for a project when none holds the reviewed file", async () => {
  const { user, dialog } = await open("/elsewhere/paper.pdf");
  const choose = await within(dialog).findByRole("combobox", {
    name: /Project/,
  });
  expect(
    within(dialog).getByRole("button", { name: "Propose changes" }),
  ).toBeDisabled();
  await user.click(choose);
  expect(screen.queryByRole("option", { name: /No folder/ })).toBeNull();
  await user.click(await screen.findByRole("option", { name: /Prices/ }));
  expect(await within(dialog).findByText(/^2 changes in/)).toBeVisible();

  // Another draft of the paper can be chosen.
  await user.click(within(dialog).getByRole("combobox", { name: /Paper/ }));
  await user.click(
    await screen.findByRole("option", { name: "old/paper.tex" }),
  );
  await vi.waitFor(() =>
    expect(invoke).toHaveBeenLastCalledWith(
      "workbench_review_edit_plan",
      expect.objectContaining({ workspaceId: "p1", root: "old/paper.tex" }),
    ),
  );
});

it("asks for a decision first when nothing is accepted", async () => {
  notes = { a: { status: "reject" } };
  const { dialog } = await open();
  expect(
    await within(dialog).findByText("Accept the edits you want first."),
  ).toBeVisible();
  expect(invoke).not.toHaveBeenCalledWith(
    "workbench_review_edit_plan",
    expect.anything(),
  );
});

it("keeps the dialog open and plans again when the files moved on", async () => {
  stage.mockRejectedValue(
    new Error("draft/intro.tex changed after this was prepared. Try again."),
  );
  const { user, dialog } = await open();
  await user.click(
    await within(dialog).findByRole("button", { name: "Propose 2 changes" }),
  );
  expect(await within(dialog).findByRole("alert")).toHaveTextContent(
    "draft/intro.tex changed",
  );
  expect(navigate).not.toHaveBeenCalled();
  const plans = invoke.mock.calls.filter(
    ([command]) => command === "workbench_review_edit_plan",
  );
  expect(plans).toHaveLength(2);
});
