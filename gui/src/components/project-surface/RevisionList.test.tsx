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
            "This finding changed elsewhere. Reload reviews before editing it again.",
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
  await screen.findByText("Missing mechanism");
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
  await screen.findByText("Missing mechanism");
  fireEvent.click(card("Missing mechanism").getByText("Dismiss"));
  fireEvent.click(await screen.findByRole("button", { name: "Dismissed 1" }));
  click("Reopen");
  fireEvent.click(
    await screen.findByRole("button", { name: "Revision list 1" }),
  );
  click("Mark addressed");
  fireEvent.click(await screen.findByRole("button", { name: "Addressed 1" }));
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
    await screen.findByRole("button", { name: "Revision list 1" }),
  );
  expect(screen.getByText("Missing mechanism")).toBeVisible();
  expect(screen.getByText("Check the appendix")).toBeVisible();
  expect(screen.getByRole("button", { name: "Findings 2" })).toBeVisible();
  view.unmount();

  // Restoring it shows each finding once.
  runs = [review, older];
  renderProject();
  fireEvent.click(
    await screen.findByRole("button", { name: "Revision list 1" }),
  );
  expect(screen.getAllByText("Missing mechanism")).toHaveLength(1);
  expect(screen.getByRole("button", { name: "Findings 2" })).toBeVisible();
  expect(trackCalls()).toHaveLength(0);
});
it("keeps a finding whose only report is in Trash on its document's list, and opens it after restore", async () => {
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
  expect(screen.getByText("Check the appendix")).toBeVisible();
  await user.click(screen.getByText("Missing mechanism"));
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
    await screen.findByRole("button", { name: "Findings 2" }),
  ).toBeVisible();
  expect(screen.getByRole("button", { name: "Dismissed 1" })).toBeVisible();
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
    await beside.findByRole("button", { name: "Revision list 1" }),
  );
  fireEvent.click(
    cardIn(beside, "Missing mechanism").getByText("Mark addressed"),
  );
  expect(
    await beside.findByRole("button", { name: "Addressed 1" }),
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
    await screen.findByRole("button", { name: "Dismissed 1" }),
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
  await user.click(screen.getByRole("button", { name: "Dismissed 0" }));
  await user.click(screen.getByRole("button", { name: "Findings 3" }));
  await user.click(screen.getByText("Missing mechanism"));
  expect(await note()).toHaveValue("Rewrite section 2");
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
it("offers the project's revision list from the report header", async () => {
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
it("limits the report's Work through these revisions to 60", async () => {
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
