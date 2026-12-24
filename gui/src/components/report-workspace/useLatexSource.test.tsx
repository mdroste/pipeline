import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import type { RunManifest } from "../../lib/artifactTypes";
import { savedPaper } from "../../lib/latexPaper";
import type { DocumentEdit, EditSet } from "../../lib/reviewTypes";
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
beforeEach(() => {
  localStorage.clear();
  notify.mockReset();
  source = { root: "draft/schools.tex", text: latex, reason: null };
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
}: {
  set?: EditSet;
  file?: string;
  mode?: string;
}) {
  found = useLatexSource("run-1", set, manifest(file, mode));
  return <>{found.control}</>;
}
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
    await screen.findByRole("button", { name: "Don't use LaTeX" }),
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
