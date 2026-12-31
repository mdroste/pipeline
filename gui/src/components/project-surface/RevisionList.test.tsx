import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import ProjectReviews from "./ProjectReviews";
import { router } from "../../lib/router";
import { unsavedText } from "../../lib/unsavedText";
import ReportWorkspace from "../ReportWorkspace";
import type { PipelineReport } from "../../lib/reviewTypes";
import type { PaperWithRevision } from "../../lib/workbench/researchTypes";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
const findings = [
  "Missing mechanism",
  "Unclear sample",
  "Alternative measure",
].map((title, i) => ({
  id: "id" + i,
  title,
  body: "Reason " + i,
  category: "Model",
  priority: "high",
  evidence: [{ page: i + 1, quote: "Passage " + i }],
}));
const review = {
  run_id: "r1",
  input_path: "/staging/paper.tex",
  input_name: "paper.tex",
  input_identity: { review_handoff_id: "h1" },
  profile_name: "Paper Review",
  status: "done",
  created: "2026-12-10",
};
const older = {
  ...review,
  run_id: "r0",
  input_path: "/staging/paper-old.tex",
  input_identity: { review_handoff_id: "h0" },
  created: "2026-12-01",
};
type Issue = {
  id: string;
  title: string;
  status: string;
  note: string;
  updated: string;
  decision_updated: string;
  occurrences: Record<string, unknown>[];
} & Record<string, unknown>;
const occurrence = (f: (typeof findings)[number], run = review) => ({
  ...f,
  run_id: run.run_id,
  input_name: "paper.tex",
  section: f.category,
  key: f.id + (run === review ? "" : "-" + run.run_id),
  issue_id: f.id,
  observed_at: run.created,
});
const listFor = (id: string, run_ids: string[], document_id = "p1") => ({
  id,
  name: "paper.tex findings",
  run_ids,
  revision_list: { workspace_id: "ws", document_id },
});
let runs: (typeof review)[];
let collections: ReturnType<typeof listFor>[];
// Issues held by each list's ledger.
let ledgers: Record<string, Issue[]>;
let syncGate: Promise<void> | null;
function renderProject() {
  return render(<ProjectReviews workspaceId="ws" workspaceRoot={null} />);
}
beforeEach(() => {
  invoke.mockReset();
  runs = [review];
  collections = [listFor("list", ["r1"])];
  syncGate = null;
  ledgers = {
    list: findings.map((f) => ({
      id: "project-" + f.id,
      title: f.title,
      status: "open",
      severity: "high",
      note: "",
      updated: "original",
      decision_updated: "",
      section: f.category,
      occurrences: [occurrence(f)],
    })),
  };
  const ledger = (id: string) => ({
    project_id: id,
    issues: structuredClone(ledgers[id] ?? []),
    warnings: [],
  });
  invoke.mockImplementation(async (command, args) => {
    switch (command) {
      case "list_runs":
        return runs;
      case "workbench_review_project":
        return "ws";
      case "workbench_get_workspace":
        return { id: "ws", name: "Minimum wage", root: null };
      case "workbench_project_review_links":
        return args.workspaceId === "ws"
          ? [review, older].map((run) => ({
              id: run.input_identity.review_handoff_id,
              paperId: "p1",
              externalReference: run.run_id,
              stagedPath: run.input_path,
            }))
          : [];
      case "list_projects":
        return { projects: collections, warnings: [] };
      case "track_project_reviews":
        throw new Error("No new reviews should be tracked here");
      case "sync_project_issue_ledger":
        await syncGate;
        return ledger(args.projectId);
      case "update_project_issue": {
        const issue = ledgers[args.projectId].find(
          (i) => i.id === args.issueId,
        )!;
        if (args.expectedUpdated !== issue.updated)
          throw new Error(
            "This finding changed elsewhere. Reload the findings before editing it again.",
          );
        Object.assign(issue, {
          status: args.status,
          note: args.note,
          updated: "changed " + args.status,
          decision_updated: "2026-12-12T00:00:00Z",
        });
        return ledger(args.projectId);
      }
      case "workbench_create_session":
        return {
          record: { id: "s1", revision: 1, overrides: { runtime: "chosen" } },
        };
      case "workbench_update_session":
        return {};
      case "get_run_manifest":
        return { ...review, artifacts: [] };
      case "get_annotations":
        return "{}";
      default:
        throw new Error(command);
    }
  });
});
const reportOf = (items: typeof findings) =>
  ({
    step_outputs: [
      {
        step_id: "auto_validate",
        step_label: "Validate",
        phase: "sequential",
        raw_text: "{}",
      },
    ],
    products: {
      schema_version: 2,
      primary_step_id: "auto_validate",
      findings: {
        schema_version: 2,
        source_step_id: "auto_validate",
        findings: items,
        paper_review: {},
      },
    },
  }) as unknown as PipelineReport;
const click = (name: string | RegExp) =>
  fireEvent.click(screen.getByRole("button", { name }));
const card = (name: string) =>
  within(screen.getByText(name).closest("article")!);
it("keeps the inbox in place while adding findings and prepares an unsent review-copy draft for exactly those revisions", async () => {
  const view = renderProject();
  await screen.findByText("Missing mechanism");
  for (const title of ["Missing mechanism", "Unclear sample"]) {
    fireEvent.click(card(title).getByText("Add to revision list"));
    await waitFor(() => expect(screen.queryByText(title)).toBeNull());
  }
  expect(screen.getByText("Alternative measure")).toBeVisible();
  view.unmount();
  renderProject();
  fireEvent.click(
    await screen.findByRole("button", { name: "Select revisions" }),
  );
  expect(
    screen.getByRole("button", { name: "Work through these revisions (0)" }),
  ).toBeDisabled();
  click("Select all shown");
  fireEvent.click(
    await screen.findByRole("button", {
      name: "Work through these revisions (2)",
    }),
  );
  await waitFor(() =>
    expect(router.route).toMatchObject({
      page: "workspace",
      projectId: "ws",
      sessionId: "s1",
      surface: "chat",
    }),
  );
  const request = invoke.mock.calls.find(
    ([cmd]) => cmd === "workbench_update_session",
  )![1].request;
  expect(request).toMatchObject({
    paperId: "p1",
    overrides: { runtime: "chosen", mode: "edit", fileMode: "review" },
  });
  for (const part of [
    "Missing mechanism",
    "Reason 0",
    "Unclear sample",
    "Passage 1",
    "p. 2",
  ])
    expect(request.draft).toContain(part);
  expect(request.draft).not.toContain("Alternative measure");
  expect(
    invoke.mock.calls.filter(([cmd]) => cmd.includes("submit")),
  ).toHaveLength(0);
});
it("opens discussion in Inspect mode and leaves the finding untouched", async () => {
  renderProject();
  fireEvent.click(await screen.findByText("Missing mechanism"));
  fireEvent.click(card("Missing mechanism").getByText("Discuss"));
  await waitFor(() =>
    expect(invoke).toHaveBeenCalledWith("workbench_update_session", {
      request: expect.objectContaining({
        draft: expect.stringContaining("Passage 0"),
        overrides: { runtime: "chosen", mode: "inspect" },
      }),
    }),
  );
  expect(invoke).not.toHaveBeenCalledWith(
    "update_project_issue",
    expect.anything(),
  );
});
it("lets a dismissed finding return to the list and be marked addressed", async () => {
  renderProject();
  fireEvent.click(await screen.findByText("Missing mechanism"));
  fireEvent.click(card("Missing mechanism").getByText("Dismiss"));
  fireEvent.click(await screen.findByRole("radio", { name: "Dismissed 1" }));
  click("Reopen");
  fireEvent.click(
    await screen.findByRole("radio", { name: "Revision list 1" }),
  );
  click("Mark addressed");
  fireEvent.click(await screen.findByRole("radio", { name: "Addressed 1" }));
  expect(screen.getByText("Missing mechanism")).toBeVisible();
});
it("adds a finding from the report heading and shares that state with Findings", async () => {
  const report = reportOf(findings);
  render(
    <ReportWorkspace
      runId="r1"
      report={report}
      markdown={findings
        .map((f, i) => `**#${i + 1}. ${f.title}**\n\n${f.body}`)
        .join("\n\n")}
    />,
  );
  // Each compact action names its finding.
  fireEvent.click(
    await screen.findByRole(
      "button",
      { name: "Add to revision list: Missing mechanism" },
      { timeout: 5000 },
    ),
  );
  expect(await screen.findByText("On revision list")).toBeVisible();
  fireEvent.click(screen.getByRole("tab", { name: /Findings/ }));
  fireEvent.click(
    await screen.findByRole("button", { name: /^Missing mechanism/ }),
  );
  expect(
    await screen.findByRole("button", { name: "Mark addressed" }),
  ).toBeVisible();
  click("Propose a revision");
  await waitFor(() =>
    expect(invoke).toHaveBeenCalledWith("workbench_update_session", {
      request: expect.objectContaining({
        overrides: expect.objectContaining({
          mode: "edit",
          fileMode: "review",
        }),
      }),
    }),
  );
});

const trackCalls = () =>
  invoke.mock.calls.filter(([command]) => command === "track_project_reviews");
it("keeps decisions and notes when a report goes to Trash, and shows each finding once after restore", async () => {
  runs = [review, older];
  collections = [listFor("list", ["r0", "r1"])];
  ledgers.list.forEach((issue, i) =>
    issue.occurrences.unshift(occurrence(findings[i], older)),
  );
  ledgers.list[0].note = "Check the appendix";
  let view = renderProject();
  await screen.findByText("Missing mechanism");
  fireEvent.click(card("Missing mechanism").getByText("Add to revision list"));
  await waitFor(() =>
    expect(screen.queryByText("Missing mechanism")).toBeNull(),
  );
  view.unmount();

  // The newer report moves to Trash, and the list still holds it.
  runs = [older];
  view = renderProject();
  fireEvent.click(
    await screen.findByRole("radio", { name: "Revision list 1" }),
  );
  expect(screen.getByText("Missing mechanism")).toBeVisible();
  expect(screen.queryByDisplayValue("Check the appendix")).toBeNull();
  fireEvent.click(screen.getByText("Missing mechanism"));
  expect(screen.getByDisplayValue("Check the appendix")).toBeVisible();
  expect(screen.getByRole("radio", { name: "Findings 2" })).toBeVisible();
  view.unmount();

  // Restoring it shows each finding once.
  runs = [review, older];
  renderProject();
  fireEvent.click(
    await screen.findByRole("radio", { name: "Revision list 1" }),
  );
  expect(screen.getAllByText("Missing mechanism")).toHaveLength(1);
  expect(screen.getByRole("radio", { name: "Findings 2" })).toBeVisible();
  expect(trackCalls()).toHaveLength(0);
});
it("keeps a finding whose only report is in Trash on its document’s list, and opens it after restore", async () => {
  ledgers.list[0].note = "Check the appendix";
  const documents = [
    { paper: { id: "p1", title: "Minimum wage paper" }, revision: null },
    { paper: { id: "p2", title: "Slides" }, revision: null },
  ] as unknown as PaperWithRevision[];
  const user = userEvent.setup();
  const filter = () =>
    screen.getByRole("combobox", { name: "Filter reviews by document" });
  // The list's only report is in Trash.
  runs = [];
  const view = render(
    <ProjectReviews
      workspaceId="ws"
      workspaceRoot={null}
      documents={documents}
    />,
  );
  await screen.findByText("Missing mechanism");
  await user.click(filter());
  await user.click(screen.getByRole("option", { name: "Minimum wage paper" }));
  await user.click(screen.getByText("Missing mechanism"));
  expect(screen.getByDisplayValue("Check the appendix")).toBeVisible();
  expect(
    screen.getByText(/Report moved to Trash or deleted · paper\.tex/),
  ).toBeVisible();
  expect(screen.queryByRole("button", { name: /Open finding/ })).toBeNull();
  await user.click(filter());
  await user.click(screen.getByRole("option", { name: "Slides" }));
  expect(screen.queryByText("Missing mechanism")).toBeNull();
  view.unmount();

  // Restored, the report opens from the card again.
  runs = [review];
  renderProject();
  await user.click(await screen.findByText("Missing mechanism"));
  expect(
    screen.getByRole("button", { name: /Open finding · paper\.tex/ }),
  ).toBeVisible();
  expect(trackCalls()).toHaveLength(0);
});
it("shows a finding once when two lists hold the same review, with its latest decision", async () => {
  collections = [listFor("list", ["r1"]), listFor("old", ["r1"], "")];
  ledgers.old = structuredClone(ledgers.list).map((issue) => ({
    ...issue,
    id: "old-" + issue.id,
  }));
  Object.assign(ledgers.old[1], {
    status: "dismissed",
    decision_updated: "2026-12-11T00:00:00Z",
  });
  renderProject();
  expect(
    await screen.findByRole("radio", { name: "Findings 2" }),
  ).toBeVisible();
  expect(screen.getByRole("radio", { name: "Dismissed 1" })).toBeVisible();
  expect(screen.getAllByText("Missing mechanism")).toHaveLength(1);
  expect(trackCalls()).toHaveLength(0);
});
it("applies a decision made in Reviews to the list beside the Editor", async () => {
  render(
    <>
      <div data-testid="reviews">
        <ProjectReviews workspaceId="ws" workspaceRoot={null} />
      </div>
      <div data-testid="beside">
        <ProjectReviews workspaceId="ws" workspaceRoot={null} active />
      </div>
    </>,
  );
  const reviews = within(screen.getByTestId("reviews"));
  const beside = within(screen.getByTestId("beside"));
  const cardIn = (scope: typeof reviews, title: string) =>
    within(scope.getByText(title).closest("article")!);
  await reviews.findByText("Missing mechanism");
  await beside.findByText("Missing mechanism");
  fireEvent.click(
    cardIn(reviews, "Missing mechanism").getByText("Add to revision list"),
  );
  fireEvent.click(
    await beside.findByRole("radio", { name: "Revision list 1" }),
  );
  fireEvent.click(
    cardIn(beside, "Missing mechanism").getByText("Mark addressed"),
  );
  expect(
    await beside.findByRole("radio", { name: "Addressed 1" }),
  ).toBeVisible();
  expect(screen.queryByRole("alert")).toBeNull();
});
it("reloads the list beside the Editor when it is shown again", async () => {
  const beside = (active: boolean) => (
    <ProjectReviews workspaceId="ws" workspaceRoot={null} active={active} />
  );
  const view = render(beside(true));
  await screen.findByText("Unclear sample");
  view.rerender(beside(false));
  Object.assign(ledgers.list[1], {
    status: "dismissed",
    decision_updated: "2026-12-12T00:00:00Z",
  });
  view.rerender(beside(true));
  expect(
    await screen.findByRole("radio", { name: "Dismissed 1" }),
  ).toBeVisible();
  expect(screen.queryByText("Unclear sample")).toBeNull();
});
it("keeps an unsaved revision note when the filter changes", async () => {
  const user = userEvent.setup();
  renderProject();
  await user.click(await screen.findByText("Missing mechanism"));
  const note = () =>
    screen.findByRole("textbox", {
      name: "Revision note for Missing mechanism",
    });
  await user.type(await note(), "Rewrite section 2");
  await user.click(screen.getByRole("radio", { name: "Dismissed 0" }));
  await user.click(screen.getByRole("radio", { name: "Findings 3" }));
  await user.click(screen.getByText("Missing mechanism"));
  expect(await note()).toHaveValue("Rewrite section 2");
});

it("keeps the local revision note when the editor’s review pane is hidden and reopened", async () => {
  const user = userEvent.setup();
  const panel = (active: boolean) => (
    <aside hidden={!active}>
      <ProjectReviews workspaceId="ws" workspaceRoot={null} active={active} />
    </aside>
  );
  const view = render(panel(true));
  await user.click(await screen.findByText("Missing mechanism"));
  const field = screen.getByLabelText("Revision note for Missing mechanism");
  await user.type(field, "Compare assumptions");
  view.rerender(panel(false));
  expect(field).not.toBeVisible();
  view.rerender(panel(true));
  await waitFor(() =>
    expect(
      invoke.mock.calls.filter(
        ([command]) => command === "sync_project_issue_ledger",
      ),
    ).toHaveLength(2),
  );
  expect(field).toBeVisible();
  expect(field).toHaveValue("Compare assumptions");
});
it("says findings are loading while the lists sync", async () => {
  let release = () => {};
  syncGate = new Promise((resolve) => (release = resolve));
  renderProject();
  expect(await screen.findByText("Loading findings…")).toBeVisible();
  release();
  await screen.findByText("Missing mechanism");
  expect(screen.queryByText("Loading findings…")).toBeNull();
});
it("offers the project’s revision list from the report header", async () => {
  render(
    <ReportWorkspace
      runId="r1"
      report={reportOf(findings)}
      markdown={findings
        .map((f, i) => `**#${i + 1}. ${f.title}**\n\n${f.body}`)
        .join("\n\n")}
    />,
  );
  const revisions = await screen.findByRole(
    "button",
    { name: /^Revisions/ },
    { timeout: 5000 },
  );
  expect(screen.getByRole("banner")).toContainElement(revisions);
  fireEvent.click(revisions);
  expect(
    screen.getByRole("menuitem", { name: /Open project revision list/ }),
  ).toBeVisible();
}, 15_000);
it("limits the report’s Work through these revisions to 60", async () => {
  const many = Array.from({ length: 61 }, (_, i) => ({
    ...findings[0],
    id: "m" + i,
    title: "Finding " + i,
  }));
  ledgers.list = many.map((f) => ({
    id: "project-" + f.id,
    title: f.title,
    status: "open",
    severity: "high",
    note: "",
    updated: "original",
    decision_updated: "2026-12-11T00:00:00Z",
    section: f.category,
    occurrences: [occurrence(f)],
  }));
  render(
    <ReportWorkspace
      runId="r1"
      report={reportOf(many)}
      markdown={many.map((f, i) => `**#${i + 1}. ${f.title}**`).join("\n\n")}
    />,
  );
  fireEvent.click(
    await screen.findByRole(
      "button",
      { name: /^Revisions \(61\)/ },
      { timeout: 5000 },
    ),
  );
  expect(
    screen.getByRole("menuitem", {
      name: /Work through these revisions \(61\)/,
    }),
  ).toBeDisabled();
  expect(
    screen.getByText(/work through up to 60 revisions at once/),
  ).toBeVisible();
}, 15_000);

it("keeps the next decision under focus through ten keyboard actions and reopens the original finding", async () => {
  const user = userEvent.setup();
  const template = ledgers.list[0];
  ledgers.list = Array.from({ length: 10 }, (_, index) => {
    const f = { ...findings[0], id: `f-${index}`, title: `Finding ${index}` };
    return {
      ...template,
      id: f.id,
      title: f.title,
      occurrences: [occurrence(f)],
    };
  });
  renderProject();
  await screen.findByText("Finding 0");
  const rowButton = (title: string) =>
    card(title).getByRole("button", { name: "Add to revision list" });
  rowButton("Finding 0").focus();
  for (let i = 0; i < 10; i++) {
    expect(rowButton(`Finding ${i}`)).toHaveFocus();
    await user.keyboard("{Enter}");
    await waitFor(() => expect(screen.queryByText(`Finding ${i}`)).toBeNull());
  }
  expect(
    screen.getByRole("searchbox", { name: "Search findings" }),
  ).toHaveFocus();
  await user.click(screen.getByRole("radio", { name: "Revision list 10" }));
  const toggle = (title: string) =>
    card(title).getByRole("button", { expanded: false });
  toggle("Finding 0").focus();
  await user.keyboard("{ArrowDown}");
  expect(toggle("Finding 1")).toHaveFocus();
  await user.keyboard("{Enter}");
  const link = card("Finding 1").getByRole("button", {
    name: /Open finding · paper.tex/,
  });
  link.focus();
  await user.keyboard("{Enter}");
  await waitFor(() =>
    expect(router.route).toMatchObject({
      page: "history",
      runId: "r1",
      findingId: "f-1",
      projectId: "ws",
    }),
  );
});

it("keeps evidence and each kind of note behind the title, with regressions and warnings in plain sight", async () => {
  const user = userEvent.setup();
  Object.assign(ledgers.list[0], {
    status: "regressed",
    note: "Revise the proof",
  });
  ledgers.list[0].occurrences[0].annotation_note = "Check page one";
  const previous = invoke.getMockImplementation()!;
  invoke.mockImplementation(async (command, args) => {
    const result = await previous(command, args);
    return command === "sync_project_issue_ledger"
      ? { ...result, warnings: ["A review could not be read."] }
      : result;
  });
  renderProject();
  await screen.findByText("Missing mechanism");
  const row = card("Missing mechanism");
  expect(row.getAllByRole("button")).toHaveLength(2);
  expect(row.getByText("Reported again")).toBeVisible();
  expect(row.getByText("Mark addressed")).toBeVisible();
  expect(row.queryByText("Discuss")).toBeNull();
  expect(row.queryByText("Reason 0")).toBeNull();
  expect(row.queryByText("Report note · Check page one")).toBeNull();
  expect(row.queryByDisplayValue("Revise the proof")).toBeNull();
  await user.click(screen.getByText("Some findings may be missing"));
  expect(screen.getByText("A review could not be read.")).toBeVisible();
  await user.click(row.getByText("Missing mechanism"));
  expect(row.getByText("Reason 0")).toBeVisible();
  expect(row.getByText("Report note · Check page one")).toBeVisible();
  expect(row.getByDisplayValue("Revise the proof")).toBeVisible();
  expect(row.getByText("Discuss")).toBeVisible();
});

it("limits a batch to checked findings, drops hidden picks and never auto-sends", async () => {
  const user = userEvent.setup();
  ledgers.list.forEach((issue) => {
    issue.decision_updated = "today";
  });
  renderProject();
  await screen.findByText("Missing mechanism");
  expect(screen.queryByRole("button", { name: /Work through/ })).toBeNull();
  await user.click(screen.getByRole("button", { name: "Select revisions" }));
  await user.click(
    screen.getByRole("checkbox", { name: "Select Missing mechanism" }),
  );
  await user.type(
    screen.getByRole("searchbox", { name: "Search findings" }),
    "Unclear",
  );
  expect(
    screen.getByRole("button", { name: "Work through these revisions (0)" }),
  ).toBeDisabled();
  await user.click(
    screen.getByRole("checkbox", { name: "Select Unclear sample" }),
  );
  await user.click(
    screen.getByRole("button", { name: "Work through these revisions (1)" }),
  );
  await waitFor(() =>
    expect(invoke).toHaveBeenCalledWith(
      "workbench_update_session",
      expect.anything(),
    ),
  );
  const request = invoke.mock.calls.find(
    ([name]) => name === "workbench_update_session",
  )![1].request;
  expect(request.draft).toContain("Unclear sample");
  expect(request.draft).not.toContain("Missing mechanism");
  expect(
    invoke.mock.calls.filter(([name]) => name.includes("submit")),
  ).toHaveLength(0);
});

it("allows any sixty planned findings after showing more, and cancels without drafting", async () => {
  ledgers.list = Array.from({ length: 61 }, (_, index) => {
    const finding = {
      ...findings[0],
      id: `row-${index}`,
      title: `Problem ${index}`,
    };
    return {
      ...ledgers.list[0],
      id: finding.id,
      title: finding.title,
      decision_updated: "today",
      occurrences: [occurrence(finding)],
    };
  });
  renderProject();
  await screen.findByText("Problem 0");
  click("Show more");
  click("Select revisions");
  click("Select first 60");
  const last = screen.getByRole("checkbox", { name: "Select Problem 60" });
  expect(last).toBeDisabled();
  fireEvent.click(screen.getByRole("checkbox", { name: "Select Problem 0" }));
  expect(last).toBeEnabled();
  fireEvent.click(last);
  expect(
    screen.getByRole("button", { name: "Work through these revisions (60)" }),
  ).toBeEnabled();
  click("Cancel selection");
  expect(screen.queryByRole("checkbox")).toBeNull();
  expect(invoke).not.toHaveBeenCalledWith(
    "workbench_create_session",
    expect.anything(),
  );
});

it("keeps an unsaved revision note and the decision when a conflicting save fails", async () => {
  const user = userEvent.setup();
  renderProject();
  await user.click(await screen.findByText("Missing mechanism"));
  await user.type(
    screen.getByLabelText("Revision note for Missing mechanism"),
    "Check the model",
  );
  ledgers.list[0].updated = "edited elsewhere";
  await user.click(
    card("Missing mechanism").getByRole("button", {
      name: "Add to revision list",
    }),
  );
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "changed elsewhere",
  );
  await user.click(screen.getByText("Missing mechanism"));
  expect(screen.getByText(/Unsaved note/)).toBeVisible();
  await user.click(screen.getByText("Missing mechanism"));
  expect(screen.getByDisplayValue("Check the model")).toBeVisible();
  expect(screen.getByRole("radio", { name: "Revision list 0" })).toBeVisible();
});

it("reports a finding's note as unsaved until it is saved", async () => {
  const user = userEvent.setup();
  renderProject();
  await user.click(await screen.findByText("Missing mechanism"));
  expect(unsavedText()).toEqual([]);
  await user.type(
    screen.getByLabelText("Revision note for Missing mechanism"),
    "Check the model",
  );
  expect(unsavedText()).toEqual(["finding's note"]);
  await user.click(screen.getByRole("button", { name: "Save note" }));
  await waitFor(() => expect(unsavedText()).toEqual([]));
  expect(ledgers.list[0].note).toBe("Check the model");
});

it("shares the search row with one review starter and keeps it available in selection mode", async () => {
  ledgers.list[0].decision_updated = "today";
  const onStart = vi.fn();
  const selecting = vi.fn();
  const renderList = (documents?: PaperWithRevision[]) => (
    <ProjectReviews
      workspaceId="ws"
      workspaceRoot={null}
      documents={documents}
      startReview={<button onClick={onStart}>New review</button>}
      onSelectingChange={selecting}
    />
  );
  const view = render(renderList());
  const controls = await screen.findByRole("group", {
    name: "Finding controls",
  });
  const starter = () => screen.getByRole("button", { name: "New review" });
  expect(controls).toContainElement(starter());
  click("Select revisions");
  expect(selecting).toHaveBeenCalledWith(true);
  fireEvent.click(starter());
  expect(onStart).toHaveBeenCalledOnce();
  click("Cancel selection");
  expect(selecting).toHaveBeenLastCalledWith(false);
  view.rerender(
    renderList([
      { paper: { id: "p1", title: "Paper" } },
      { paper: { id: "p2", title: "Slides" } },
    ] as PaperWithRevision[]),
  );
  expect(controls).not.toContainElement(starter());
  expect(
    screen.getByRole("combobox", { name: "Filter reviews by document" })
      .parentElement,
  ).toContainElement(starter());
});

it("keeps the review starter available when the document has no findings", async () => {
  ledgers.list = [];
  render(
    <ProjectReviews
      workspaceId="ws"
      workspaceRoot={null}
      startReview={<button>New review</button>}
    />,
  );
  const past = await screen.findByRole("heading", { name: "Past reviews" });
  expect(past.parentElement).toContainElement(
    screen.getByRole("button", { name: "New review" }),
  );
});
