import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import type { RunManifest } from "../../lib/artifactTypes";
import { savedPaper } from "../../lib/latexPaper";
import type { DocumentEdit, EditSet } from "../../lib/reviewTypes";
import { router } from "../../lib/router";
import useLatexSource, { type LatexSource } from "./useLatexSource";

const invoke = vi.hoisted(() => vi.fn());
const notify = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("../DialogService", async (original) => ({
  ...(await original<typeof import("../DialogService")>()),
  notify,
}));

const paragraph = {
  id: "P2",
  paragraph: 2,
  whole: true,
  original: "Attendance rises when classes shrink (Lee, 2020).",
} as DocumentEdit;
const sentence = { id: "M1", paragraph: 2, original: "It rises." };
const reading = { edits: [paragraph, sentence] } as unknown as EditSet;
const latex = "Attendance rises when classes shrink \\citep{lee-2020}.";

const manifests = new Map<string, RunManifest>();
/** The same object each time, as the report holds one. */
function manifest(input_path: string, input_mode = "document") {
  const key = `${input_mode} ${input_path}`;
  const kept =
    manifests.get(key) ?? ({ input_path, input_mode } as RunManifest);
  manifests.set(key, kept);
  return kept;
}

const project = (id: string, name: string, root: string) => ({
  id,
  name,
  root,
  missingRootAt: null,
  archivedAt: null,
  createdAt: "2026-12-01",
  updatedAt: "2026-12-01",
});

let source: unknown;
let roots: string[];
const navigate = vi.spyOn(router, "navigate");
beforeEach(() => {
  localStorage.clear();
  notify.mockReset();
  navigate.mockReset().mockResolvedValue(true);
  source = {
    root: "draft/schools.tex",
    path: "draft/sections/intro.tex",
    line: 12,
    near: null,
    text: latex,
    reason: null,
  };
  roots = ["draft/schools.tex", "old/schools.tex"];
  invoke.mockReset().mockImplementation(async (command: string, args) => {
    if (command === "workbench_list_workspaces")
      return {
        workspaces: [
          project("p1", "Prices", "/work/prices"),
          project("p2", "Schools", "/work/schools"),
        ],
        nextCursor: null,
      };
    if (command === "workbench_review_edit_plan") {
      if (args.root && !roots.includes(args.root))
        throw new Error("That file is no longer in the project.");
      return {
        root: args.root ?? roots[0] ?? null,
        roots,
        files: [],
        placed: [],
        unplaced: [],
        done: 0,
      };
    }
    if (command === "workbench_review_edit_source") {
      if (source instanceof Error) throw source;
      return source;
    }
    throw new Error(command);
  });
});

let found: LatexSource;
function Report({
  set = reading,
  file = "/work/schools/schools.pdf",
  mode,
  project,
  chooseFor,
}: {
  set?: EditSet;
  file?: string;
  mode?: string;
  project?: string;
  chooseFor?: string;
}) {
  found = useLatexSource(
    "run-1",
    set,
    manifest(file, mode),
    project,
    chooseFor,
  );
  return <>{found.control}</>;
}
const opened = (projectId: string, file: string, fileLine: number) => ({
  page: "workspace",
  projectId,
  surface: "project",
  destination: "files",
  file,
  fileLine,
});
it("has the LaTeX at once in a review of LaTeX", async () => {
  const { container, rerender } = render(<Report file="/work/schools.tex" />);
  expect(await found.loadSource!(paragraph)).toBe(paragraph.original);
  rerender(<Report file="/work/schools" mode="latex_project" />);
  expect(await found.loadSource!(paragraph)).toBe(paragraph.original);
  expect(container).toBeEmptyDOMElement();
  expect(invoke).not.toHaveBeenCalled();
});

it("has nothing to offer a review that judged no paragraph", () => {
  const { container } = render(
    <Report set={{ edits: [sentence] } as unknown as EditSet} />,
  );
  expect(container).toBeEmptyDOMElement();
  expect(found.loadSource).toBeUndefined();
});

it("reads a paragraph from the project picked for the report", async () => {
  const user = userEvent.setup();
  const { unmount } = render(<Report />);
  expect(found.loadSource).toBeUndefined();
  await user.click(
    screen.getByRole("button", { name: "Use LaTeX from a project…" }),
  );
  const dialog = await screen.findByRole("dialog");
  // The project that holds the reviewed file, and its likeliest paper.
  expect(
    await within(dialog).findByRole("combobox", { name: /Project/ }),
  ).toHaveTextContent("Schools");
  await user.click(
    await within(dialog).findByRole("combobox", { name: /Paper/ }),
  );
  await user.click(
    await screen.findByRole("option", { name: "old/schools.tex" }),
  );
  await vi.waitFor(() =>
    expect(
      within(dialog).getByRole("button", { name: "Use this LaTeX" }),
    ).toBeEnabled(),
  );
  await user.click(
    within(dialog).getByRole("button", { name: "Use this LaTeX" }),
  );
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(
    screen.getByRole("button", { name: "Using schools.tex…" }),
  ).toBeVisible();

  expect(await found.loadSource!(paragraph)).toBe(latex);
  expect(invoke).toHaveBeenLastCalledWith("workbench_review_edit_source", {
    workspaceId: "p2",
    runId: "run-1",
    edit: "P2",
    root: "old/schools.tex",
  });

  // The next time the report opens, the choice is still there.
  unmount();
  render(<Report />);
  expect(found.loadSource).toBeDefined();
  await user.click(screen.getByRole("button", { name: "Using schools.tex…" }));
  await user.click(
    await screen.findByRole("button", { name: "Don’t use LaTeX" }),
  );
  expect(found.loadSource).toBeUndefined();
  expect(savedPaper("run-1")).toBeNull();
});

it("says why a paragraph starts from the text of the review", async () => {
  localStorage.setItem(
    "pipeline.ui.latexPapers",
    '[["run-1","p2","draft/schools.tex"]]',
  );
  render(<Report />);
  source = { root: "draft/schools.tex", text: null, reason: "several" };
  expect(await found.loadSource!(paragraph)).toBeNull();
  expect(notify).toHaveBeenLastCalledWith(
    "The LaTeX has this passage more than once. You start from the text of the review instead.",
    "info",
  );
  source = new Error("That file is no longer in the project.");
  expect(await found.loadSource!(paragraph)).toBeNull();
  expect(notify).toHaveBeenLastCalledWith(
    "That file is no longer in the project. You start from the text of the review instead.",
    "info",
  );
});

it("falls back to the likeliest paper when the chosen one is gone", async () => {
  localStorage.setItem(
    "pipeline.ui.latexPapers",
    '[["run-1","p2","gone/schools.tex"]]',
  );
  const user = userEvent.setup();
  render(<Report />);
  await user.click(screen.getByRole("button", { name: "Using schools.tex…" }));
  expect(
    await screen.findByRole("combobox", { name: /Paper/ }),
  ).toHaveTextContent("draft/schools.tex");
  expect(screen.queryByRole("alert")).toBeNull();
});

it("opens a paragraph in the project that holds the reviewed file", async () => {
  render(<Report />);
  found.openSource!(paragraph);
  await vi.waitFor(() => expect(navigate).toHaveBeenCalled());
  expect(invoke).toHaveBeenLastCalledWith("workbench_review_edit_source", {
    workspaceId: "p2",
    runId: "run-1",
    edit: "P2",
    root: null,
  });
  expect(navigate).toHaveBeenLastCalledWith(
    opened("p2", "draft/sections/intro.tex", 12),
  );
  // Nothing was picked for the report by looking.
  expect(savedPaper("run-1")).toBeNull();
  expect(screen.queryByRole("dialog")).toBeNull();
});

it("opens it in the paper picked for the report, or where the report came from", async () => {
  localStorage.setItem(
    "pipeline.ui.latexPapers",
    '[["run-1","p1","old/schools.tex"]]',
  );
  const { unmount } = render(<Report />);
  found.openSource!(paragraph);
  await vi.waitFor(() => expect(navigate).toHaveBeenCalled());
  expect(invoke).toHaveBeenLastCalledWith(
    "workbench_review_edit_source",
    expect.objectContaining({ workspaceId: "p1", root: "old/schools.tex" }),
  );
  unmount();
  localStorage.clear();
  navigate.mockClear();
  // A file that is in no project, in a report opened from one.
  render(<Report file="/elsewhere/schools.pdf" project="p1" />);
  found.openSource!(paragraph);
  await vi.waitFor(() =>
    expect(navigate).toHaveBeenLastCalledWith(
      opened("p1", "draft/sections/intro.tex", 12),
    ),
  );
});

it("opens a paragraph of a review of LaTeX too", async () => {
  const { container } = render(<Report file="/work/schools/schools.tex" />);
  expect(container).toBeEmptyDOMElement();
  found.openSource!(paragraph);
  await vi.waitFor(() =>
    expect(navigate).toHaveBeenLastCalledWith(
      opened("p2", "draft/sections/intro.tex", 12),
    ),
  );
});

it("asks for the project when nothing says which, and goes on from the answer", async () => {
  const user = userEvent.setup();
  render(<Report file="/elsewhere/schools.tex" />);
  found.openSource!(paragraph);
  const dialog = await screen.findByRole("dialog");
  expect(navigate).not.toHaveBeenCalled();
  await user.click(
    await within(dialog).findByRole("combobox", { name: /Project/ }),
  );
  await user.click(await screen.findByRole("option", { name: "Schools" }));
  await vi.waitFor(() =>
    expect(
      within(dialog).getByRole("button", { name: "Use this LaTeX" }),
    ).toBeEnabled(),
  );
  await user.click(
    within(dialog).getByRole("button", { name: "Use this LaTeX" }),
  );
  await vi.waitFor(() =>
    expect(navigate).toHaveBeenLastCalledWith(
      opened("p2", "draft/sections/intro.tex", 12),
    ),
  );
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(savedPaper("run-1")).toEqual({
    projectId: "p2",
    root: "draft/schools.tex",
  });
});

it("says when the paragraph isn’t in the paper, and offers another", async () => {
  render(<Report />);
  source = {
    root: "draft/schools.tex",
    path: null,
    line: null,
    near: null,
    text: null,
    reason: "notFound",
  };
  found.openSource!(paragraph);
  await vi.waitFor(() => expect(notify).toHaveBeenCalled());
  expect(navigate).not.toHaveBeenCalled();
  const [message, kind, action] = notify.mock.lastCall!;
  expect([message, kind, action.label]).toEqual([
    "This paragraph wasn’t found in schools.tex or the files it includes.",
    "info",
    "Choose a project…",
  ]);
  act(() => action.run());
  expect(await screen.findByRole("dialog")).toBeVisible();

  // A paragraph that can't be shown whole still opens where it starts.
  notify.mockClear();
  source = {
    root: "draft/schools.tex",
    path: "draft/schools.tex",
    line: 40,
    near: null,
    text: null,
    reason: "formatting",
  };
  found.openSource!(paragraph);
  await vi.waitFor(() =>
    expect(navigate).toHaveBeenLastCalledWith(
      opened("p2", "draft/schools.tex", 40),
    ),
  );
  expect(notify).not.toHaveBeenCalled();
});

it.each([
  [
    "reworded",
    "The LaTeX reads differently here. This is the closest paragraph, in model.tex.",
  ],
  [
    "missing",
    "This paragraph isn’t in the project’s LaTeX. It belongs about here, in model.tex.",
  ],
  [
    "several",
    "The LaTeX has this passage more than once. This is one of them, in model.tex.",
  ],
] as const)("carries the %s explanation into Files", async (near, said) => {
  render(<Report project="p2" />);
  source = {
    root: "draft/schools.tex",
    path: "draft/model.tex",
    line: 7,
    near,
    text: null,
    reason: "notFound",
  };
  found.openSource!(paragraph);
  await vi.waitFor(() => expect(navigate).toHaveBeenCalled());
  expect(navigate).toHaveBeenLastCalledWith({
    ...opened("p2", "draft/model.tex", 7),
    reportSource: {
      originProjectId: "p2",
      runId: "run-1",
      editId: "P2",
      message: said,
    },
  });
  expect(notify).not.toHaveBeenCalled();
});

it.each([
  ["paragraph", "P2"],
  // All there is to open in a paragraph that doesn't read as AI.
  ["sentence", "M1"],
])(
  "lets a return from Files pick another paper for the same %s",
  async (_, edit) => {
    const user = userEvent.setup();
    render(<Report chooseFor={edit} file="/work/schools/schools.tex" />);
    const dialog = await screen.findByRole("dialog");
    await user.click(
      await within(dialog).findByRole("combobox", { name: /Paper/ }),
    );
    await user.click(
      await screen.findByRole("option", { name: "old/schools.tex" }),
    );
    const usePaper = within(dialog).getByRole("button", {
      name: "Use this LaTeX",
    });
    await vi.waitFor(() => expect(usePaper).toBeEnabled());
    await user.click(usePaper);
    await vi.waitFor(() => expect(navigate).toHaveBeenCalled());
    expect(invoke).toHaveBeenLastCalledWith("workbench_review_edit_source", {
      workspaceId: "p2",
      runId: "run-1",
      edit,
      root: "old/schools.tex",
    });
    expect(screen.queryByRole("dialog")).toBeNull();
  },
);

it("ignores a location returned after leaving the report", async () => {
  localStorage.setItem(
    "pipeline.ui.latexPapers",
    '[["run-1","p2","draft/schools.tex"]]',
  );
  render(<Report />);
  await act(async () => {
    found.openSource!(paragraph);
    router.apply({ page: "history", runId: "different" });
  });
  expect(invoke).toHaveBeenCalledWith(
    "workbench_review_edit_source",
    expect.anything(),
  );
  expect(navigate).not.toHaveBeenCalled();
  expect(notify).not.toHaveBeenCalled();
});

it("has nothing to open for a Word file", () => {
  render(<Report file="/work/schools/schools.docx" />);
  expect(found.openSource).toBeUndefined();
});
