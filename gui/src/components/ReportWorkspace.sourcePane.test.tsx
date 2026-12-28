import { afterEach, describe, expect, it, vi } from "vitest";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type {
  ArtifactSelectionRequest,
  SourceReturn,
} from "../lib/artifactTypes";
import type { PipelineReport } from "../lib/reviewTypes";
import ReportWorkspace from "./ReportWorkspace";

const explorer = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (command: string) => {
    if (command === "get_annotations") return "{}";
    if (command === "get_run_manifest")
      return {
        run_id: "run",
        artifacts: [],
        page_artifacts: {
          count: 20,
          digit_width: 2,
          extension: "jpg",
          total_bytes: 1,
        },
      };
    throw new Error(command);
  }),
}));
vi.mock("./ArtifactExplorer", () => ({
  default: (props: {
    selectionRequest: ArtifactSelectionRequest | null;
    compact?: boolean;
    returnTo?: SourceReturn | null;
  }) => {
    explorer(props);
    return props.returnTo ? (
      <button type="button" onClick={props.returnTo.onReturn}>
        {props.returnTo.label}
      </button>
    ) : null;
  },
}));

const report = {
  products: {
    schema_version: 1,
    primary_step_id: "synthesis",
    findings: {
      findings: [
        { id: "f1", title: "First problem", priority: "low", body: "One." },
        {
          id: "f2",
          title: "Sign error",
          priority: "high",
          body: "The sign flips.",
          evidence: [{ page: 12, quote: "the sign flips" }],
        },
      ],
    },
  },
  step_outputs: [],
} as unknown as PipelineReport;

async function openEvidence(highOnly = false) {
  const user = userEvent.setup();
  render(<ReportWorkspace runId="run" markdown="# Report" report={report} />);
  await user.click(await screen.findByRole("tab", { name: /Findings/ }));
  if (highOnly) {
    await user.click(
      await screen.findByRole("combobox", { name: "Filter by severity" }),
    );
    await user.click(screen.getByRole("option", { name: /^High/ }));
  }
  await user.click(
    await screen.findByRole(
      "button",
      { name: /^Sign error/ },
      { timeout: 5_000 },
    ),
  );
  await user.click(
    await screen.findByRole("button", { name: "View Page 12 evidence" }),
  );
  return user;
}

describe("evidence opened from Findings", () => {
  afterEach(() => {
    vi.restoreAllMocks();
    explorer.mockClear();
  });

  it("opens Sources at the quotation and offers a way back to the finding", async () => {
    const user = await openEvidence(true);
    expect(screen.getByRole("tab", { name: "Sources" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    expect(explorer).toHaveBeenLastCalledWith(
      expect.objectContaining({
        compact: false,
        selectionRequest: expect.objectContaining({
          page: 12,
          quote: "the sign flips",
        }),
      }),
    );
    const row = document.querySelector<HTMLElement>(
      '[data-review-issue="f2"]',
    )!;
    row.scrollIntoView = vi.fn();
    await user.click(
      await screen.findByRole("button", { name: "Back to finding 2" }),
    );
    expect(screen.getByRole("tab", { name: /Findings/ })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    await waitFor(() => expect(row).toHaveFocus());
    expect(row.scrollIntoView).not.toHaveBeenCalled();
    expect(screen.getByText("1 of 2")).toBeVisible();
    expect(screen.queryByRole("button", { name: /^First problem/ })).toBeNull();
    await user.keyboard("n");
    await waitFor(() =>
      expect(
        screen.getByRole("textbox", { name: "Note for finding: Sign error" }),
      ).toHaveFocus(),
    );
    // The way back belongs to that visit to Sources.
    await user.click(screen.getByRole("tab", { name: "Sources" }));
    expect(
      screen.queryByRole("button", { name: "Back to finding 2" }),
    ).not.toBeInTheDocument();
  });

  it("opens the source beside the findings on a wide report", async () => {
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue({
      width: 1400,
      height: 800,
      top: 0,
      left: 0,
      right: 1400,
      bottom: 800,
      x: 0,
      y: 0,
      toJSON: () => ({}),
    });
    const user = await openEvidence();
    expect(screen.getByRole("tab", { name: /Findings/ })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    const pane = within(
      screen.getByRole("complementary", { name: "Source for finding 2" }),
    );
    expect(pane.getByText("Finding 2 · Page 12")).toBeVisible();
    expect(explorer).toHaveBeenLastCalledWith(
      expect.objectContaining({
        compact: true,
        selectionRequest: expect.objectContaining({
          page: 12,
          quote: "the sign flips",
        }),
      }),
    );
    await user.click(pane.getByRole("button", { name: "Close source" }));
    expect(
      screen.queryByRole("complementary", { name: "Source for finding 2" }),
    ).not.toBeInTheDocument();
  });
});

describe("the reader", () => {
  it("shows each finding's severity in its meta line and in the contents", async () => {
    const titles = ["Sign error", "Small typo"];
    const findings = titles.map((title, i) => ({
      id: "id" + i,
      title,
      priority: i ? "low" : "high",
      category: "Identification",
      body: "Body " + i,
    }));
    const reader = {
      products: {
        schema_version: 2,
        primary_step_id: "auto_validate",
        findings: {
          schema_version: 2,
          source_step_id: "auto_validate",
          findings,
          paper_review: {
            topics: findings.map((f) => ({
              finding_id: f.id,
              topic: f.category,
              short_title: f.title,
            })),
          },
        },
      },
      step_outputs: [
        {
          step_id: "auto_validate",
          step_label: "Validate Feedback",
          phase: "sequential",
          raw_text: "{}",
        },
      ],
    } as unknown as PipelineReport;
    const markdown = titles
      .map((title, n) => `**#${n + 1}. ${title}**\n\nBody ${n}`)
      .join("\n\n");
    render(<ReportWorkspace runId="run" markdown={markdown} report={reader} />);
    const nav = within(
      await screen.findByRole(
        "navigation",
        { name: "Table of contents" },
        { timeout: 5_000 },
      ),
    );
    expect(nav.getAllByRole("link").map((a) => a.textContent)).toEqual([
      "#1Sign errorHigh",
      "#2Small typoLow",
    ]);
    const heading = screen.getByText("Finding 1 of 2").parentElement!;
    expect(heading).toHaveTextContent("Finding 1 of 2HighIdentification");
  }, 15_000);
});
