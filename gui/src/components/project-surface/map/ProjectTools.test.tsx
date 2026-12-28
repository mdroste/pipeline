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
import { theoryRows } from "../../../lib/project-map/theory";
import type { HistorySince } from "../../../lib/project-map/types";
import OverviewResponses from "./OverviewResponses";
import OverviewTheory from "./OverviewTheory";
import ProjectAsk from "./ProjectAsk";
import ProjectChecksPage from "./ProjectChecksPage";
import ProjectExhibits from "./ProjectExhibits";
import SessionNoteDialog from "./SessionNoteDialog";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
const captureSourceContext = vi.hoisted(() =>
  vi.fn(async (_: string, source: { path: string }) => [
    { role: "source", object: { kind: "file", id: source.path } },
  ]),
);
vi.mock("../../../lib/researchContext", () => ({ captureSourceContext }));

let sample = projectMapFixture();
const runs: { id: string; profileId: string; outcome: string }[] = [];
beforeEach(() => {
  sample = projectMapFixture();
  resetProjectMaps();
  localStorage.clear();
  runs.length = 0;
  captureSourceContext.mockClear();
  invoke.mockReset();
  invoke.mockImplementation(
    async (command: string, args: Record<string, unknown>) => {
      if (command === "workbench_project_map") return sample.map;
      if (command === "workbench_project_checks") return sample.checks;
      if (command === "workbench_list_execution_profiles")
        return sample.map.scripts.map((script) => ({
          id: `p:${script.path}`,
          name: script.path,
          entrypoint: script.path,
          inputs: [script.path],
          testStatus: "passed",
          timeoutSeconds: 600,
        }));
      if (command === "workbench_list_executions") return runs;
      if (command === "workbench_preview_host_execution")
        return {
          profileId: args.profileId,
          fingerprint: `f:${String(args.profileId)}`,
          command: ["run", String(args.profileId).slice(2)],
          cwd: ".",
          authorized: false,
        };
      if (command === "workbench_run_execution") {
        const request = args.request as { profileId: string };
        const run = {
          id: `run${runs.length + 1}`,
          profileId: request.profileId,
          outcome: "completed",
        };
        runs.push(run);
        return run;
      }
      if (command === "workbench_project_earlier")
        return {
          path: args.path,
          repository: true,
          kind: "text",
          mime: null,
          commit: {
            sha: "abc",
            author: "A. Rivera",
            date: "2026-11-20T10:00:00Z",
            subject: "Rerun with new sample",
          },
          uncommitted: false,
          earlier: "a & 0.143 \\\\\nb & 0.062 \\\\",
          now: "a & 0.151 \\\\\nb & 0.062 \\\\",
          tooLarge: false,
          readings: [],
        };
      if (command === "workbench_file_read")
        throw { code: "file_missing", message: "Missing file: AGENTS.md" };
      if (command === "workbench_studio_mutate") return { hash: "h" };
      if (command === "workbench_create_note") return { id: "n1" };
      return [];
    },
  );
});

const exhibitsPage = () =>
  render(
    <ProjectExhibits
      workspaceId="w1"
      root="C:/paper"
      stamp={1}
      active
      onOpenFile={vi.fn()}
      onAsk={vi.fn()}
      onAttachFolder={vi.fn()}
      reportError={vi.fn()}
    />,
  );

it("draws the flow and keeps a selection's upstream and downstream in view", async () => {
  exhibitsPage();
  fireEvent.click(await screen.findByRole("radio", { name: "Flow" }));
  const lanes = screen.getByRole("region", { name: "Tables & figures" });
  fireEvent.click(within(lanes).getByRole("button", { name: /Figure 2/ }));
  expect(screen.getByText(/leads to or comes from Figure 2/)).toBeVisible();
  const dimmed = (name: RegExp) =>
    screen
      .getAllByRole("button", { name })
      .find((el) => el.hasAttribute("data-node"))!
      .hasAttribute("data-dim");
  expect(dimmed(/05_event_study\.R/)).toBe(false);
  expect(dimmed(/panel\.dta/)).toBe(false);
  expect(dimmed(/02_summary\.do/)).toBe(true);
  fireEvent.click(screen.getByRole("button", { name: "Show details" }));
  expect(
    await screen.findByRole("complementary", { name: "Figure 2 details" }),
  ).toBeVisible();
});

it("brings stale exhibits up to date only after the plan is reviewed", async () => {
  // The panel was built before the figure fell behind it, so it is not rerun.
  sample.map = {
    ...sample.map,
    scripts: sample.map.scripts.map((script) =>
      script.path === "code/01_build_panel.do"
        ? { ...script, changedMs: 0 }
        : script,
    ),
  };
  exhibitsPage();
  fireEvent.click(
    await screen.findByRole("button", { name: "Bring 3 up to date…" }),
  );
  const dialog = await screen.findByRole("dialog", {
    name: "Bring 3 tables and figures up to date",
  });
  expect(
    await within(dialog).findByText('["code/06_leave_one_out.do"]'),
  ).toBeVisible();
  expect(within(dialog).getAllByText("Program")).toHaveLength(2);
  expect(invoke).not.toHaveBeenCalledWith(
    "workbench_run_execution",
    expect.anything(),
  );
  const steps = within(dialog).getAllByRole("listitem");
  expect(steps.map((step) => step.textContent)).toEqual([
    expect.stringContaining("code/05_event_study.R"),
    expect.stringContaining("code/06_leave_one_out.do"),
  ]);
  expect(dialog).toHaveTextContent(
    "None of these commands has been authorized",
  );
  fireEvent.click(
    within(dialog).getByRole("button", { name: "Authorize and run 2 scripts" }),
  );
  await within(dialog).findByRole("button", { name: "Close" });
  const ran = invoke.mock.calls
    .filter(([command]) => command === "workbench_run_execution")
    .map(
      ([, args]) =>
        (args as { request: { profileId: string } }).request.profileId,
    );
  expect(ran).toEqual([
    "p:code/05_event_study.R",
    "p:code/06_leave_one_out.do",
  ]);
  expect(invoke).toHaveBeenCalledWith("workbench_authorize_planned_execution", {
    request: expect.objectContaining({
      profileId: "p:code/05_event_study.R",
      fingerprint: "f:p:code/05_event_study.R",
    }),
  });
  expect(within(dialog).getAllByText("Finished")).toHaveLength(2);
});

it("compares a table with its earlier copy from Git", async () => {
  exhibitsPage();
  fireEvent.click(await screen.findByRole("button", { name: "Table 3" }));
  fireEvent.click(
    screen.getByRole("button", { name: "Compare with earlier copy" }),
  );
  const dialog = await screen.findByRole("dialog", {
    name: "Table 3: compare with the earlier copy",
  });
  await within(dialog).findByText("a & 0.151 \\\\");
  expect(invoke).toHaveBeenCalledWith("workbench_project_earlier", {
    workspaceId: "w1",
    path: "output/tables/t3_size.tex",
  });
  expect(dialog).toHaveTextContent(
    "The folder’s copy against the one before its last commit: “Rerun with new sample” by A. Rivera",
  );
  expect(
    within(dialog).getByText("a & 0.143 \\\\").closest("li"),
  ).toHaveAttribute("data-kind", "del");
});

it("holds slides against the paper, watches checks, and writes AGENTS.md on request", async () => {
  render(
    <ProjectChecksPage
      workspaceId="w1"
      root="C:/paper"
      stamp={1}
      active
      onOpenFile={vi.fn()}
      onOpenExhibit={vi.fn()}
      onAttachFolder={vi.fn()}
    />,
  );
  const slides = await screen.findByRole("region", { name: "Slides" });
  expect(slides).toHaveTextContent("3 need a look");
  expect(slides).toHaveTextContent(
    "the paper's Figure 4 uses output/figures/leave_one_out.pdf",
  );

  const watch = screen.getByRole("button", {
    name: "Watch References point at labels",
  });
  expect(watch).toHaveAttribute("aria-pressed", "false");
  fireEvent.click(watch);
  expect(watch).toHaveAttribute("aria-pressed", "true");
  expect(
    Object.keys(
      JSON.parse(localStorage.getItem("pipeline.project.watched-checks.w1")!),
    ),
  ).toHaveLength(1);

  fireEvent.click(
    screen.getByRole("button", { name: "Write a map for coding assistants…" }),
  );
  const dialog = await screen.findByRole("dialog", {
    name: "Write a map for coding assistants",
  });
  await within(dialog).findByText(
    "Creates AGENTS.md in the project folder with only this block.",
  );
  expect(invoke).not.toHaveBeenCalledWith(
    "workbench_studio_mutate",
    expect.anything(),
  );
  fireEvent.click(
    within(dialog).getByRole("button", { name: "Write to AGENTS.md" }),
  );
  await within(dialog).findByText("Written to AGENTS.md.");
  const [, args] = invoke.mock.calls.find(
    ([command]) => command === "workbench_studio_mutate",
  )!;
  const request = (
    args as { request: { action: string; path: string; base64: string } }
  ).request;
  expect(request).toMatchObject({ action: "createFile", path: "AGENTS.md" });
  const written = new TextDecoder().decode(
    Uint8Array.from(atob(request.base64), (char) => char.charCodeAt(0)),
  );
  expect(written).toContain("<!-- pipeline:project-map start.");
  expect(written).toContain("## Project map");
});

it("leaves an AGENTS.md it cannot read alone and says why", async () => {
  const answer = invoke.getMockImplementation()!;
  invoke.mockImplementation(
    async (command: string, args: Record<string, unknown>) => {
      if (command === "workbench_file_read")
        throw {
          code: "storage_error",
          message: "Too many levels of symbolic links",
        };
      return answer(command, args);
    },
  );
  render(
    <ProjectChecksPage
      workspaceId="w1"
      root="C:/paper"
      stamp={1}
      active
      onOpenFile={vi.fn()}
      onOpenExhibit={vi.fn()}
      onAttachFolder={vi.fn()}
    />,
  );
  fireEvent.click(
    await screen.findByRole("button", {
      name: "Write a map for coding assistants…",
    }),
  );
  const dialog = await screen.findByRole("dialog", {
    name: "Write a map for coding assistants",
  });
  await within(dialog).findByText(
    "Couldn't read AGENTS.md, so Pipeline won't change it. Use Copy instead to add the block yourself. Too many levels of symbolic links",
  );
  expect(
    within(dialog).getByRole("button", { name: "Write to AGENTS.md" }),
  ).toBeDisabled();
  expect(within(dialog).queryByText(/Creates AGENTS.md/)).toBeNull();
});

it("asks from the palette with @ mentions, as a draft with the files attached", async () => {
  const onConversation = vi.fn(async () => undefined);
  const onOpen = vi.fn();
  render(
    <ProjectAsk
      workspaceId="w1"
      root="C:/paper"
      stamp={1}
      applications={[]}
      active
      onConversation={onConversation}
      onOpen={onOpen}
      reportError={vi.fn()}
    />,
  );
  fireEvent.keyDown(window, { key: "j", ctrlKey: true });
  const dialog = await screen.findByRole("dialog", {
    name: "Ask about this project",
  });
  await within(dialog).findByRole("option", {
    name: /Update the text for Table 3's new estimate/,
  });
  const input = within(dialog).getByRole("combobox", { name: "Question" });
  fireEvent.change(input, { target: { value: "Why did @table 3" } });
  expect(within(dialog).getAllByRole("option")[0]).toHaveTextContent("Table 3");
  fireEvent.keyDown(input, { key: "Enter" });
  expect(
    within(dialog).getByRole("list", { name: "Mentioned" }),
  ).toHaveTextContent("@Table 3");
  expect(input).toHaveValue("Why did ");
  fireEvent.change(input, { target: { value: "Why did it move?" } });
  fireEvent.keyDown(input, { key: "Enter" });
  await waitFor(() => expect(onConversation).toHaveBeenCalled());
  const [prompt, context] = onConversation.mock.calls[0] as unknown as [
    string,
    { object: { id: string } }[],
  ];
  expect(prompt).toMatch(/^Why did it move\?\n\nWhat the mentions refer to:/);
  expect(context.map((item) => item.object.id)).toEqual([
    "paper/results.tex",
    "output/tables/t3_size.tex",
    "code/03_regressions.do",
  ]);
  expect(screen.queryByRole("dialog")).toBeNull();

  // Jump to opens the place instead of asking.
  fireEvent.keyDown(window, { key: "j", metaKey: true });
  const again = await screen.findByRole("dialog", {
    name: "Ask about this project",
  });
  fireEvent.change(within(again).getByRole("combobox"), {
    target: { value: "Figure 2" },
  });
  const jumps = await within(again).findAllByRole("option", {
    name: /Figure 2/,
  });
  fireEvent.click(jumps[jumps.length - 1]);
  expect(onOpen).toHaveBeenCalledWith(
    expect.objectContaining({ kind: "tab", tab: "exhibits", targetId: "e5" }),
  );
});

it("lists theory results and asks to reread a proof whose statement changed", () => {
  const onAction = vi.fn();
  const history = {
    changes: [
      {
        path: "paper/strategy.tex",
        hunks: [{ line: 25, added: 1, removed: 1 }],
      },
    ],
  } as unknown as HistorySince;
  render(
    <OverviewTheory
      rows={theoryRows(sample.map, history)}
      onAction={onAction}
    />,
  );
  const card = screen.getByRole("region", { name: "Theory" });
  expect(card).toHaveTextContent("1 assumption, 1 lemma, 1 proposition");
  fireEvent.click(
    within(card).getByRole("combobox", { name: "Trace dependencies" }),
  );
  fireEvent.click(screen.getAllByRole("option")[0]);
  expect(
    within(card).getByRole("button", { name: "Assumption 1 → Lemma 1" }),
  ).toBeVisible();
  expect(card).toHaveTextContent("2 proofs rely on a statement that changed");
  expect(card).toHaveTextContent("Reread its proof: Assumption 1 changed.");
  fireEvent.click(
    within(card).getAllByRole("button", {
      name: "Ask which steps depend on it",
    })[0],
  );
  expect(onAction).toHaveBeenLastCalledWith(
    expect.objectContaining({ kind: "ask" }),
  );
  fireEvent.click(within(card).getByRole("button", { name: "Proposition 1" }));
  expect(onAction).toHaveBeenLastCalledWith({
    kind: "file",
    label: "Open",
    location: { path: "paper/strategy.tex", line: 52 },
  });
});

it("shows which referee comments have no reply", () => {
  const onAction = vi.fn();
  render(
    <OverviewResponses
      coverage={{
        rows: [
          {
            id: "r1",
            number: "R1.1",
            text: "Cluster at the bank level.",
            state: "addressed",
            landed: ["4 Main results"],
          },
          {
            id: "r2",
            number: "R1.2",
            text: "Add a placebo.",
            state: "none",
            landed: [],
          },
        ],
        unanswered: 1,
        unplaced: 0,
      }}
      onAction={onAction}
    />,
  );
  const card = screen.getByRole("region", { name: "Response coverage" });
  expect(card).toHaveTextContent("1 of 2 addressed · 1 with no reply");
  const rows = within(card)
    .getAllByRole("button")
    .filter((row) => row.textContent !== "All responses");
  expect(rows[0]).toHaveTextContent("R1.2 Add a placebo.No reply yet");
  expect(rows[1]).toHaveAttribute(
    "title",
    "Cluster at the bank level. · Changed 4 Main results",
  );
  fireEvent.click(rows[0]);
  expect(onAction).toHaveBeenCalledWith(
    expect.objectContaining({ tab: "responses", targetId: "r2" }),
  );
});

it("saves an edited session note only when asked", async () => {
  const onClose = vi.fn();
  render(
    <SessionNoteDialog
      workspaceId="w1"
      day={{
        key: "2026-12-02",
        label: "Wednesday",
        entries: [
          {
            id: "c1",
            kind: "commit",
            at: Date.parse("2026-12-02T10:00:00Z"),
            who: "J. Okafor",
            title: "Add size split",
            tags: [],
          },
        ],
      }}
      onClose={onClose}
    />,
  );
  const note = screen.getByRole("textbox", { name: "Session note" });
  expect((note as HTMLTextAreaElement).value).toContain(
    "Commits (J. Okafor): Add size split.",
  );
  expect(invoke).not.toHaveBeenCalledWith(
    "workbench_create_note",
    expect.anything(),
  );
  fireEvent.change(note, { target: { value: "Next: rerun the size split." } });
  fireEvent.click(screen.getByRole("button", { name: "Save to Notes" }));
  await waitFor(() => expect(onClose).toHaveBeenCalled());
  expect(invoke).toHaveBeenCalledWith("workbench_create_note", {
    request: expect.objectContaining({
      kind: "handoff",
      body: "Next: rerun the size split.",
      paperId: null,
    }),
  });
});

it("leaves another open dialog in control of project shortcuts", () => {
  render(
    <>
      <div role="dialog" aria-modal="true">
        <input aria-label="Dialog field" />
      </div>
      <ProjectAsk
        workspaceId="w1"
        root="C:/paper"
        stamp={1}
        applications={[]}
        active
        onConversation={vi.fn()}
        onOpen={vi.fn()}
        reportError={vi.fn()}
      />
    </>,
  );
  fireEvent.keyDown(screen.getByLabelText("Dialog field"), {
    key: "j",
    metaKey: true,
  });
  expect(screen.queryByLabelText("Question")).toBeNull();
});
