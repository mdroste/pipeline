import { it, expect, vi } from "vitest";
import { render, screen, within, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { PipelineReport } from "../lib/reviewTypes";
import ReportWorkspace from "./ReportWorkspace";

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

function setup(mode: "ranked" | "legacy" | "incomplete" | "paged" = "ranked") {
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
  const report = {
    step_outputs: [
      { step_id: "specialist", step_label: "Econometrics", raw_text: "{}" },
      {
        step_id: "auto_validate",
        step_label: "Validate Feedback",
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
  expect(nav.getByRole("button", { name: "By priority" })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  await user.click(nav.getByRole("button", { name: "By topic" }));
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

it("shows deferred checks even without an index of reviewer comments", async () => {
  const user = setup("legacy");
  await user.click(await screen.findByRole("tab", { name: "Details" }));
  const panel = await screen.findByRole("region", {
    name: "Manual review (1)",
  });
  expect(
    within(panel).getByText("Check the denominator on page 7."),
  ).toBeVisible();
  expect(within(panel).queryByText("See footnote 2")).toBeNull();
});

it("shows a specialist's final merge target and both stages of omissions in Details", async () => {
  const user = setup();
  await user.click(await screen.findByRole("tab", { name: "Details" }));
  await user.click(await screen.findByText(/Reviewer comments/));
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
  await user.click(await screen.findByRole("button", { name: "By topic" }));
  const original = HTMLElement.prototype.scrollIntoView;
  HTMLElement.prototype.scrollIntoView = vi.fn();
  try {
    await user.click(nav().getByText("Uncertainty"));
    expect(
      screen.getByRole("combobox", { name: "Report part" }),
    ).not.toHaveValue("0");
    expect(nav().getByRole("button", { name: "By topic" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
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
