import { it, expect, vi } from "vitest";
import { render, screen, within, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { PipelineReport } from "../lib/reviewTypes";
import ReportWorkspace from "./ReportWorkspace";
import { selectValue } from "../test/selectHelpers";

const selection = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (command: string) => {
    if (command === "get_run_manifest")
      return { run_id: "run", artifacts: [], page_artifacts: { count: 8 } };
    if (command === "get_annotations") return "{}";
    throw new Error(command);
  }),
}));
vi.mock("./ArtifactExplorer", () => ({
  default: ({ selectionRequest }: { selectionRequest: unknown }) => {
    selection(selectionRequest);
    return null;
  },
}));

function setup(
  mode: "ranked" | "legacy" | "incomplete" | "paged" | "custom" = "ranked",
) {
  const topics = ["Calibration", "Identification", "Calibration"];
  const titles = [
    "A different coefficient",
    "Alternative instrument",
    "Uncertainty in the estimate",
  ];
  const findings = titles.map((title, i) => ({
    rank: i + 1,
    id: "id" + i,
    title,
    category: topics[i],
    body: "Body " + i,
    reviewer_ids: ["specialist"],
    evidence: [{ page: i + 1, quote: "Quotation " + i }],
  }));
  const paper_review = {
    priorities: mode === "custom" ? ["id0", "id1"] : undefined,
    topics: findings.slice(0, mode === "incomplete" ? 2 : 3).map((f, i) => ({
      finding_id: f.id,
      topic: f.category,
      short_title: ["Coefficient", "Instrument", "Uncertainty"][i],
    })),
    comments: [
      {
        comment_id: "specialist:1",
        title: "Specialist objection",
        reviewer: "specialist",
        disposition: "included",
        reason: "Same estimate",
        finding_ids: ["combined"],
      },
      {
        comment_id: "core:1",
        title: "Earlier paper",
        reviewer: "core",
        disposition: "deferred",
        reason: "The data are unavailable",
        finding_ids: [],
      },
      {
        comment_id: "specialist:2",
        title: "Misread table",
        reviewer: "specialist",
        disposition: "included",
        reason: "Table mismatch",
        finding_ids: ["rejected"],
      },
    ],
  };
  const source = mode === "custom" ? "my_editor" : "auto_validate";
  const report = {
    step_outputs: [
      {
        step_id: "specialist",
        step_label: "Econometrics",
        raw_text: "{}",
        calls:
          mode === "custom"
            ? [
                {
                  provider: "codex",
                  model_transport: "cli",
                  model: "gpt-6.3-astra",
                  input_tokens: 1_100_000,
                  peak_input_tokens: 108_901,
                  cached_input_tokens: 900_000,
                  model_round_trips: 11,
                },
                {
                  provider: "codex",
                  model_transport: "api",
                  model: "gpt-6.3-astra",
                  input_tokens: 300_000,
                  peak_input_tokens: 298_330,
                  cached_input_tokens: 100_000,
                  model_round_trips: 2,
                },
              ]
            : undefined,
      },
      {
        step_id: source,
        step_label: "Validate Feedback",
        phase: "sequential",
        raw_text: "{}",
      },
    ],
    products: {
      schema_version: 2,
      primary_step_id: source,
      findings: {
        schema_version: 2,
        source_step_id: source,
        findings,
        paper_review: mode === "legacy" ? undefined : paper_review,
      },
      validation_dispositions: [
        {
          finding_id: "equation",
          disposition: "deferred_manual_review",
          reason: "Check the denominator on page 7.",
        },
        {
          finding_id: "combined",
          disposition: "merged_into",
          merged_into: "id2",
          reason: "Same objection",
        },
        {
          finding_id: "rejected",
          disposition: "rejected_false_positive",
          reason: "See footnote 2",
        },
      ],
    },
  } as unknown as PipelineReport;
  const markdown = (mode === "legacy" ? [0, 2, 1] : [0, 1, 2])
    .map(
      (i, n) =>
        "**#" +
        (n + 1) +
        ". " +
        titles[i] +
        "**\n\nBody " +
        i +
        (mode === "paged" ? " body".repeat(8050) : ""),
    )
    .join("\n\n");
  render(<ReportWorkspace runId="run" markdown={markdown} report={report} />);
  return userEvent.setup();
}

it("links the editor’s priorities to the ranked findings of a custom workflow", async () => {
  const user = setup("custom");
  const nav = within(
    await screen.findByRole("navigation", { name: "Revision priorities" }),
  );
  expect(nav.getAllByRole("link")).toHaveLength(2);
  const link = nav.getByRole("link", { name: /Instrument/ });
  const target = document.getElementById(link.getAttribute("href")!.slice(1));
  expect(target).toHaveTextContent("Alternative instrument");
  target!.scrollIntoView = vi.fn();
  await user.click(link);
  expect(target).toHaveFocus();
  await user.click(within(target!).getByRole("button", { name: "Evidence 1" }));
  expect(
    await screen.findByRole("complementary", {
      name: "Evidence for finding 2",
    }),
  ).toHaveTextContent("Quotation 1");
});

it("groups links without renumbering the report and opens the same cited page in Sources", async () => {
  const user = setup();
  const nav = within(
    await screen.findByRole(
      "navigation",
      { name: "Table of contents" },
      { timeout: 5000 },
    ),
  );
  const links = () => nav.getAllByRole("link").map((a) => a.textContent);
  expect(links()).toEqual(["#1Coefficient", "#2Instrument", "#3Uncertainty"]);
  expect(nav.getByRole("radio", { name: "Report order" })).toBeChecked();
  await user.click(nav.getByRole("radio", { name: "By topic" }));
  expect(links()).toEqual(["#1Coefficient", "#3Uncertainty", "#2Instrument"]);
  const group = nav.getByText("Calibration");
  await user.click(group);
  expect(nav.getByText("Uncertainty")).not.toBeVisible();
  await user.click(group);
  const target = screen.getByText("Uncertainty in the estimate").parentElement!;
  target.scrollIntoView = vi.fn();
  await user.click(nav.getByText("Uncertainty"));
  expect(target).toHaveFocus();
  await user.click(within(target).getByRole("button", { name: "Evidence 1" }));
  const panel = within(
    screen.getByRole("complementary", { name: "Evidence for finding 3" }),
  );
  expect(panel.getByText("Quotation 2")).toBeVisible();
  expect(panel.getByText("Econometrics")).toBeVisible();
  await user.click(panel.getByRole("button", { name: "View Page 3 evidence" }));
  await waitFor(() =>
    expect(selection).toHaveBeenLastCalledWith(
      expect.objectContaining({ page: 3 }),
    ),
  );
});

/** A report from a workflow with its own step names and finding format. */
function setupPlain(primary: string, markdown: string, byImportance = false) {
  const report = {
    step_outputs: ["ledger", "report"].map((id) => ({
      step_id: id,
      step_label: id,
      phase: "sequential",
      raw_text: "Text",
    })),
    products: {
      schema_version: 1,
      primary_step_id: primary,
      findings: {
        schema_version: 1,
        source_step_id: "ledger",
        by_importance: byImportance || undefined,
        findings: [
          {
            id: "agreement",
            title: "The agreement is not signed",
            category: "Feasibility",
            priority: "high",
            body: "No fallback is given.",
            evidence: [{ page: 2, quote: "in preparation" }],
          },
          {
            id: "wave",
            title: "The second wave is missing",
            category: "Consistency",
            priority: "medium",
            body: "The timeline lists one wave.",
          },
          ...(byImportance
            ? [
                {
                  id: "aims",
                  title: "The aims are vague",
                  category: "Feasibility",
                  priority: "medium",
                  body: "No outcome is named.",
                },
              ]
            : []),
        ],
      },
    },
  } as unknown as PipelineReport;
  render(<ReportWorkspace runId="run" markdown={markdown} report={report} />);
  return userEvent.setup();
}

it("shows severity and evidence in the report of any workflow, whatever its steps are called", async () => {
  const user = setupPlain(
    "ledger",
    "## Feasibility\n\n**#1. The agreement is not signed**\n\nNo fallback is given.\n\n## Consistency\n\n**#2. The second wave is missing**\n\nThe timeline lists one wave.",
  );
  const finding = (
    await screen.findByRole("heading", { name: "The agreement is not signed" })
  ).closest<HTMLElement>(".reader-finding")!;
  expect(finding).toHaveTextContent("Finding 1");
  expect(within(finding).getByText("High")).toBeVisible();
  await user.click(within(finding).getByRole("button", { name: "Evidence 1" }));
  expect(
    screen.getByRole("complementary", { name: "Evidence for finding 1" }),
  ).toHaveTextContent("in preparation");
});

it("attaches findings that a report with its own sections prints", async () => {
  setupPlain(
    "report",
    "## Coverage\n\nTwo tables.\n\n## Findings\n\n### Feasibility\n\n**#1. The agreement is not signed** (high)\n\nNo fallback is given.\n\n### Consistency\n\n**#2. Another title** (medium)\n\nThe timeline lists one wave.",
  );
  const nav = within(
    await screen.findByRole("navigation", { name: "Table of contents" }),
  );
  expect(nav.getAllByRole("link").map((link) => link.textContent)).toEqual([
    "Coverage",
    "Findings",
    "#1The agreement is not signed",
    "#2Another title",
  ]);
  // The report opens above its findings, so none is current yet.
  expect(
    nav
      .getAllByRole("link")
      .every((link) => !link.hasAttribute("aria-current")),
  ).toBe(true);
  const card = (name: string) =>
    screen
      .getByRole("heading", { name })
      .closest<HTMLElement>(".reader-finding")!;
  expect(
    within(card("The agreement is not signed")).getByRole("button", {
      name: "Evidence 1",
    }),
  ).toBeVisible();
  // The same number under another title never borrows a finding's evidence; it
  // keeps the severity the report prints.
  const other = card("Another title");
  expect(within(other).queryByRole("button")).toBeNull();
  expect(within(other).getByText("Medium")).toBeVisible();
});

it("lists findings by importance with their category as a label", async () => {
  const user = setupPlain(
    "ledger",
    "**#1. The agreement is not signed** (high · Feasibility)\n\nNo fallback is given.\n\n**#2. The second wave is missing** (medium · Consistency)\n\nThe timeline lists one wave.\n\n**#3. The aims are vague** (medium · Feasibility)\n\nNo outcome is named.",
    true,
  );
  const title = await screen.findByRole("heading", {
    name: "The second wave is missing",
  });
  const finding = title.closest<HTMLElement>(".reader-finding")!;
  // The label says it once: what the report prints is not repeated as text.
  expect(finding).toHaveTextContent(
    /^Finding 2MediumConsistencyThe second wave is missing$/,
  );
  const nav = within(
    screen.getByRole("navigation", { name: "Table of contents" }),
  );
  const order = () =>
    nav.getAllByRole("link").map((link) => link.textContent!.slice(0, 2));
  expect(order()).toEqual(["#1", "#2", "#3"]);
  await user.click(nav.getByRole("radio", { name: "By topic" }));
  expect(order()).toEqual(["#1", "#3", "#2"]);
  // Findings gives each the number the report does.
  await user.click(screen.getByRole("tab", { name: /Findings/ }));
  const panel = within(
    await screen.findByRole("tabpanel", { name: /Findings/ }),
  );
  const rows = await panel.findAllByText(/^#\d$/);
  expect(rows.map((row) => row.textContent)).toEqual(["#1", "#2", "#3"]);
});

it("leaves a report that prints no findings as plain text", async () => {
  setupPlain(
    "report",
    "Two comments are open.\n\n| Comment | Status |\n| --- | --- |\n| 1.1 | Partial |",
  );
  expect(await screen.findByText("Two comments are open.")).toBeVisible();
  expect(document.querySelector(".review-reader")).toBeNull();
  expect(screen.getByRole("tab", { name: /Findings/ })).toBeVisible();
});

it("shows deferred checks even without an index of reviewer comments", async () => {
  const user = setup("legacy");
  await user.click(await screen.findByRole("tab", { name: "Details" }));
  const panel = await screen.findByRole("region", { name: "Checks" });
  expect(within(panel).getByText("Manual review")).toBeVisible();
  expect(
    within(panel).getByText("Check the denominator on page 7."),
  ).toBeVisible();
  expect(within(panel).queryByText("See footnote 2")).toBeNull();
});

it("shows a specialist’s final merge target and both stages of omissions in Details", async () => {
  const user = setup();
  await user.click(await screen.findByRole("tab", { name: "Details" }));
  await user.click(
    await screen.findByText("Reviewer comments", { selector: "summary > *" }),
  );
  expect(screen.getByText("Merged into #3")).toBeVisible();
  await user.click(screen.getByLabelText(/Show only comments outside/));
  expect(screen.queryByText("Specialist objection")).toBeNull();
  expect(screen.getByText("Earlier paper")).toBeVisible();
  expect(screen.getByText(/See footnote 2/)).toBeVisible();
});

it("keeps the same topic links while navigating between report parts", async () => {
  const user = setup("paged");
  const nav = () =>
    within(screen.getByRole("navigation", { name: "Table of contents" }));
  await user.click(await screen.findByRole("radio", { name: "By topic" }));
  const original = HTMLElement.prototype.scrollIntoView;
  HTMLElement.prototype.scrollIntoView = vi.fn();
  try {
    await user.click(nav().getByText("Uncertainty"));
    expect(
      selectValue(screen.getByRole("combobox", { name: "Report part" })),
    ).not.toBe("0");
    expect(nav().getByRole("radio", { name: "By topic" })).toBeChecked();
    expect(nav().getAllByRole("link")).toHaveLength(3);
    expect(
      screen.getByRole("heading", { name: "Uncertainty in the estimate" }),
    ).toBeVisible();
  } finally {
    HTMLElement.prototype.scrollIntoView = original;
  }
});

it("retains every link when the index is incomplete", async () => {
  setup("incomplete");
  const nav = within(
    await screen.findByRole("navigation", { name: "Table of contents" }),
  );
  expect(nav.queryByText("By topic")).toBeNull();
  expect(nav.getAllByRole("link")).toHaveLength(3);
});

it("respects legacy category numbering and returns focus when evidence closes", async () => {
  const user = setup("legacy");
  const trigger = (
    await screen.findAllByRole("button", { name: "Evidence 1" })
  )[1];
  await user.click(trigger);
  expect(screen.getByText("Quotation 2")).toBeVisible();
  await user.keyboard("{Escape}");
  await waitFor(() => expect(trigger).toHaveFocus());
  expect(screen.queryByRole("complementary")).toBeNull();
});

it("shows the largest measured request alongside cumulative input and a route-specific notice", async () => {
  const user = setup("custom");
  await user.click(await screen.findByRole("tab", { name: "Details" }));
  const table = await screen.findByRole("table");
  expect(
    within(table).getByRole("columnheader", { name: "Peak input" }),
  ).toBeVisible();
  const row = within(table).getByRole("row", { name: /Econometrics/ });
  expect(within(row).getByText("298k")).toHaveAttribute("title", "298,330");
  expect(within(row).getByText("400k")).toHaveAttribute("title", "400,000");
  expect(within(row).getByText("1M")).toHaveAttribute("title", "1,000,000");
  // Screen readers hear the exact count, not the rounded one.
  expect(within(row).getByText("1M")).toHaveAttribute("aria-hidden", "true");
  expect(within(row).getByText("298,330")).toHaveClass("sr-only");
  expect(within(row).getByText("13")).toBeVisible();
  expect(within(row).getByText("Long-context API rate")).toBeVisible();
  expect(within(row).getByText(/gpt-6\.3-astra/)).toBeVisible();
  // A step that reported nothing shows dashes rather than zeros.
  const quiet = within(table).getByRole("row", { name: /Validate Feedback/ });
  expect(within(quiet).getAllByText("—").length).toBeGreaterThan(0);
});
