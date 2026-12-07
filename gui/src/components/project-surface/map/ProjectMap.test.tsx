import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { projectMapFixture } from "../../../../e2e/projectMapFixture";
import { resetProjectMaps } from "../../../hooks/useProjectMap";
import OverviewChecks, { OverviewFolder } from "./OverviewChecks";
import OverviewExhibits from "./OverviewExhibits";
import OverviewPaper, { OverviewStatus } from "./OverviewPaper";
import ProjectChecksPage from "./ProjectChecksPage";
import ProjectExhibits from "./ProjectExhibits";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
const copyText = vi.hoisted(() => vi.fn(async () => true));
vi.mock("../../../lib/clipboard", () => ({ copyText }));

let sample = projectMapFixture();
beforeEach(() => {
  sample = projectMapFixture();
  resetProjectMaps();
  copyText.mockClear();
  invoke.mockReset();
  invoke.mockImplementation(async (command: string, args: { key?: string }) => {
    if (command === "workbench_project_map") return sample.map;
    if (command === "workbench_project_checks") return sample.checks;
    if (command === "workbench_project_map_dismiss") {
      sample.map = {
        ...sample.map,
        numbers: sample.map.numbers.filter((note) => note.key !== args.key),
      };
      return null;
    }
    return [];
  });
});

it("shows the paper's status and outline, each part a way in", () => {
  const onAction = vi.fn();
  render(
    <>
      <OverviewStatus map={sample.map} onAction={onAction} />
      <OverviewPaper map={sample.map} onAction={onAction} />
    </>,
  );
  const status = screen.getByLabelText("Paper status");
  expect(status).toHaveTextContent(
    "main.tex · built 2 hours ago · 41 pages · 11,840 words",
  );
  fireEvent.click(
    within(status).getByRole("button", { name: "1 undefined reference" }),
  );
  expect(onAction).toHaveBeenLastCalledWith(
    expect.objectContaining({ kind: "tab", tab: "checks" }),
  );

  const paper = screen.getByRole("region", { name: "Paper" });
  expect(paper).toHaveTextContent("7 sections, 2 appendices");
  expect(paper).toHaveTextContent("J. Okafor and A. Rivera");
  // The abstract is the paper's to show, not the outline's.
  expect(paper).not.toHaveTextContent("We study how bank credit supply");
  const row = within(paper).getByRole("row", { name: /Main results/ });
  expect(row).toHaveTextContent("0.143 no longer matches Table 3");
  // The outline leaves word counts to the status line.
  expect(row).not.toHaveTextContent("2,310");
  fireEvent.click(within(row).getByRole("button", { name: "Main results" }));
  expect(onAction).toHaveBeenLastCalledWith({
    kind: "file",
    label: "Open",
    location: { path: "paper/results.tex", line: 1 },
  });
  // A section names its exhibits in a few words, and lists them on request.
  expect(row).toHaveTextContent("Figure 2 behind its code");
  expect(within(paper).queryByRole("list")).not.toBeInTheDocument();
  const toggle = within(row).getByRole("button", {
    name: "Tables 2, 3 · Figure 2",
  });
  expect(toggle).toHaveAttribute("aria-expanded", "false");
  fireEvent.click(toggle);
  expect(toggle).toHaveAttribute("aria-expanded", "true");
  const list = within(paper).getByRole("list", {
    name: "Tables and figures in Main results",
  });
  expect(within(list).getAllByRole("listitem")).toHaveLength(3);
  fireEvent.click(
    within(list).getByRole("button", {
      name: /Figure 2.*Event study around the shock.*Behind its script/,
    }),
  );
  expect(onAction).toHaveBeenLastCalledWith(
    expect.objectContaining({ kind: "tab", tab: "exhibits", targetId: "e5" }),
  );
  fireEvent.click(toggle);
  expect(within(paper).queryByRole("list")).not.toBeInTheDocument();
  // A section with no exhibits has nothing to open.
  const conclusion = within(paper).getByRole("row", { name: /Conclusion/ });
  expect(within(conclusion).getAllByRole("button")).toHaveLength(1);
});

it("shows the contact sheet with each exhibit's state and source", () => {
  const onAction = vi.fn();
  render(<OverviewExhibits map={sample.map} onAction={onAction} />);
  const card = screen.getByRole("region", { name: "Tables and figures" });
  expect(card).toHaveTextContent(
    "11 in the paper · 3 behind · 2 not found in code",
  );
  const tiles = within(card).getAllByRole("listitem");
  expect(tiles).toHaveLength(8);
  expect(tiles[0]).toHaveTextContent("Table 1");
  expect(tiles[0]).toHaveTextContent("Current");
  expect(tiles[0]).toHaveTextContent("02_summary.do:48");
  // A figure no script writes shows its file instead.
  expect(tiles[1]).toHaveTextContent("Not in code");
  expect(tiles[1]).toHaveTextContent("figures/map.png");
  fireEvent.click(within(tiles[4]).getByRole("button"));
  expect(onAction).toHaveBeenLastCalledWith(
    expect.objectContaining({ tab: "exhibits", targetId: "e5" }),
  );
  fireEvent.click(screen.getByRole("button", { name: /Ask about the 3/ }));
  expect(onAction).toHaveBeenLastCalledWith(
    expect.objectContaining({
      kind: "ask",
      prompt: expect.stringContaining("Figure 4"),
    }),
  );
  fireEvent.click(screen.getByRole("button", { name: "All 11 →" }));
  expect(onAction).toHaveBeenLastCalledWith(
    expect.objectContaining({ tab: "exhibits", targetId: undefined }),
  );
});

it("lists the checks that need a look first", () => {
  const onAction = vi.fn();
  render(
    <OverviewChecks
      checks={sample.checks}
      loading={false}
      onAction={onAction}
    />,
  );
  const rows = within(
    screen.getByRole("region", { name: "Checks" }),
  ).getAllByRole("listitem");
  expect(rows).toHaveLength(7);
  expect(rows[0]).toHaveTextContent("References point at labels");
  expect(rows[0]).toHaveTextContent("Needs a look");
  expect(rows[3]).toHaveTextContent("Paths work on another computer");
  expect(rows[4]).toHaveTextContent("Holds");
  expect(screen.getByText("3 more on the Checks tab.")).toBeInTheDocument();
  fireEvent.click(within(rows[2]).getByRole("button"));
  expect(onAction).toHaveBeenLastCalledWith(
    expect.objectContaining({ tab: "checks", targetId: "numbers" }),
  );
});

it("says how the folder was read when it holds no paper", () => {
  const onAction = vi.fn();
  render(
    <OverviewFolder
      map={{ ...sample.map, state: "no_paper", paper: null }}
      onAction={onAction}
    />,
  );
  const card = screen.getByRole("region", {
    name: "How Pipeline reads this folder",
  });
  expect(card).toHaveTextContent("No LaTeX paper was found");
  expect(card).toHaveTextContent("6 Stata do-files and 1 R script");
  expect(within(card).queryByText("Paper")).not.toBeInTheDocument();
  fireEvent.click(within(card).getAllByRole("button", { name: "Open" })[1]);
  expect(onAction).toHaveBeenCalledWith(
    expect.objectContaining({
      kind: "file",
      location: { path: "code/00_master.do" },
    }),
  );
});

function exhibitsPage(
  overrides: Partial<Parameters<typeof ProjectExhibits>[0]> = {},
) {
  const props = {
    workspaceId: "ws",
    root: "/research",
    stamp: 1,
    active: true,
    onOpenFile: vi.fn(),
    onAsk: vi.fn(),
    onAttachFolder: vi.fn(),
    reportError: vi.fn(),
    ...overrides,
  };
  return { props, ...render(<ProjectExhibits {...props} />) };
}

it("lists every exhibit and filters and regroups the list", async () => {
  exhibitsPage();
  expect(await screen.findByRole("button", { name: "Table 1" })).toBeVisible();
  const names = () =>
    screen
      .getAllByRole("rowheader")
      .map((cell) => within(cell).getByRole("button").textContent);
  expect(names()).toHaveLength(11);
  const table3 = screen.getByRole("row", { name: /Table 3/ });
  expect(table3).toHaveTextContent("paper/results.tex:61");
  expect(table3).toHaveTextContent("code/03_regressions.do:210");
  expect(table3).toHaveTextContent("Matched by file name");

  fireEvent.click(screen.getByRole("radio", { name: "Behind 3" }));
  expect(names()).toEqual(["Figure 2", "Figure 3", "Figure 4"]);
  fireEvent.click(screen.getByRole("radio", { name: "Not in code 2" }));
  expect(names()).toEqual(["Figure 1", "Table A1"]);

  fireEvent.click(screen.getByRole("radio", { name: "All 11" }));
  fireEvent.click(screen.getByRole("radio", { name: "By script" }));
  const groups = screen
    .getAllByRole("columnheader")
    .map((cell) => cell.textContent)
    .filter((text) => text?.includes("code/") || text?.startsWith("Not"));
  expect(groups).toEqual([
    "code/01_build_panel.do",
    "code/02_summary.do",
    "code/03_regressions.do",
    "code/04_robustness.do",
    "code/05_event_study.R",
    "code/06_leave_one_out.do",
    "Not written by any script",
  ]);

  fireEvent.click(screen.getByRole("button", { name: /Copy as README table/ }));
  expect(copyText).toHaveBeenCalledWith(
    expect.stringContaining("| Table 3 | code/03_regressions.do | 210 |"),
    expect.any(String),
  );
});

it("opens an exhibit's details, its sources and its numbers", async () => {
  const { props, rerender } = exhibitsPage({
    targetId: "e4",
    targetRequest: 1,
  });
  const details = await screen.findByRole("complementary", {
    name: "Table 3 details",
  });
  expect(details).toHaveTextContent("Heterogeneity by firm size");
  expect(details).toHaveTextContent("Where it comes from");
  fireEvent.click(
    within(details).getByRole("button", {
      name: "code/03_regressions.do:210",
    }),
  );
  expect(props.onOpenFile).toHaveBeenLastCalledWith({
    path: "code/03_regressions.do",
    line: 210,
  });
  expect(details).toHaveTextContent(
    "Equalled Exposure × small firm, column (2) before the table last changed. That cell is now 0.151.",
  );
  fireEvent.click(
    within(details).getByRole("button", { name: "results.tex:74" }),
  );
  expect(props.onOpenFile).toHaveBeenLastCalledWith({
    path: "paper/results.tex",
    line: 74,
  });
  fireEvent.click(within(details).getByRole("button", { name: "Ask" }));
  expect(props.onAsk).toHaveBeenCalledWith(
    expect.stringContaining("Table 3 (Heterogeneity by firm size)"),
  );

  fireEvent.click(within(details).getByRole("button", { name: "Dismiss" }));
  await waitFor(() =>
    expect(invoke).toHaveBeenCalledWith("workbench_project_map_dismiss", {
      workspaceId: "ws",
      key: "00000000000000a1",
      dismissed: true,
    }),
  );
  await waitFor(() => expect(details).not.toHaveTextContent("0.143"));
  expect(details).toHaveTextContent("0.062");

  // Another view asks for a different exhibit.
  rerender(<ProjectExhibits {...props} targetId="e5" targetRequest={2} />);
  expect(
    await screen.findByRole("complementary", { name: "Figure 2 details" }),
  ).toHaveTextContent("Behind its script");
  fireEvent.click(screen.getByRole("button", { name: "Close details" }));
  expect(screen.queryByRole("complementary")).not.toBeInTheDocument();
});

it("says why there is no list when there is nothing to list", async () => {
  const attach = vi.fn();
  const { unmount } = exhibitsPage({ root: null, onAttachFolder: attach });
  fireEvent.click(screen.getByRole("button", { name: "Attach folder" }));
  expect(attach).toHaveBeenCalled();
  expect(invoke).not.toHaveBeenCalled();
  unmount();
  sample.map = { ...sample.map, state: "no_paper", paper: null, exhibits: [] };
  exhibitsPage();
  expect(
    await screen.findByText(/No LaTeX paper was found in this folder/),
  ).toBeVisible();
});

it("groups the checks and shows the evidence for each", async () => {
  const onOpenFile = vi.fn();
  const onOpenExhibit = vi.fn();
  render(
    <ProjectChecksPage
      workspaceId="ws"
      root="/research"
      stamp={1}
      active
      targetId="behind"
      targetRequest={1}
      onOpenFile={onOpenFile}
      onOpenExhibit={onOpenExhibit}
      onAttachFolder={vi.fn()}
    />,
  );
  expect(
    await screen.findByRole("heading", { name: /Manuscript/ }),
  ).toHaveTextContent("1 needs a look");
  expect(screen.getByRole("heading", { name: /Results/ })).toHaveTextContent(
    "2 need a look",
  );
  expect(screen.getByText(/nothing was run/)).toBeVisible();

  // The check another view pointed at is already open.
  const behind = screen.getByRole("button", {
    name: /Tables and figures are as new/,
  });
  expect(behind).toHaveAttribute("aria-expanded", "true");
  fireEvent.click(screen.getAllByRole("button", { name: "Show" })[0]);
  expect(onOpenExhibit).toHaveBeenCalledWith("e5");

  const references = screen.getByRole("button", {
    name: /References point at labels/,
  });
  expect(references).toHaveAttribute("aria-expanded", "false");
  fireEvent.click(references);
  expect(
    screen.getByText("fig:placebo has no label. Closest: fig:placebo_test"),
  ).toBeVisible();
  fireEvent.click(screen.getAllByRole("button", { name: "Open" })[0]);
  expect(onOpenFile).toHaveBeenCalledWith({
    path: "paper/appendix_b.tex",
    line: 22,
  });
  // A check with nothing to show does not open.
  expect(
    screen.getByRole("button", { name: /^One script runs everything/ }),
  ).toBeDisabled();

  expect(
    screen.getByRole("heading", { name: "List of tables and programs" }),
  ).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: /Copy as Markdown/ }));
  expect(copyText).toHaveBeenCalledWith(
    expect.stringContaining("| Table or figure | Program |"),
    expect.any(String),
  );
  expect(
    screen.getByRole("region", { name: "How Pipeline reads this folder" }),
  ).toHaveTextContent("code/ · starts at 00_master.do");
  // The checks the researcher set up stay on the same page.
  expect(
    screen.getByRole("heading", { name: "Research checks" }),
  ).toBeVisible();
});
