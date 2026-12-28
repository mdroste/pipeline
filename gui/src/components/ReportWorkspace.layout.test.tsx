import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import ReportWorkspace from "./ReportWorkspace";
import type { PipelineReport } from "../lib/reviewTypes";
import { router } from "../lib/router";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

// Lazy workspace panels can take longer than Testing Library's one-second
// default to import on busy CI runners.
const lazyPanelWait = { timeout: 5_000 };

function makeReport(title = "Monetary Policy and Networks"): PipelineReport {
  return {
    orientation: {
      metadata: {
        title,
        authors: [],
        date: "",
        paper_type: "theory",
      },
      sections: [],
      formal_results: [],
      tables_figures: [],
      notation: [],
      stated_contribution: "",
      key_references: [],
      extraction_quality_notes: [],
    },
    step_outputs: [
      {
        step_id: "technical",
        step_label: "Technical",
        phase: "parallel",
        agent: "codex",
        provider: "codex",
        model: "gpt-5.6-sol",
        input_tokens: 1_200,
        output_tokens: 180,
        cached_input_tokens: 900,
        raw_text: "Technical output.",
      },
    ],
    failed_steps: [],
    report_date: "2026-07-23T19:00:00Z",
    paper_hash: "abcdef1234567890",
  };
}

describe("the one-row report header", () => {
  beforeEach(() => {
    invoke.mockReset();
    router.init({ page: "home" });
  });

  it("opens the report's limitations from a header chip instead of a band", async () => {
    const user = userEvent.setup();
    const report = {
      ...makeReport(),
      quality: {
        schema_version: 2,
        status: "degraded",
        partially_verified_evidence: 1,
        unverified_evidence: 1,
        limitations: ["Pipeline could not automatically check 1 citation."],
      },
    } as unknown as PipelineReport;
    render(
      <ReportWorkspace
        markdown={"# Referee Report\n\nBody."}
        report={report}
      />,
    );

    expect(
      screen.queryByRole("region", { name: "Report notices" }),
    ).not.toBeInTheDocument();
    const chip = screen.getByRole("button", { name: /2 quotes need checking/ });
    expect(chip).toHaveAttribute("aria-expanded", "false");
    await user.click(chip);
    const notices = screen.getByRole("dialog", { name: "Report limitations" });
    expect(notices).toHaveTextContent(
      "Pipeline could not automatically check 1 citation.",
    );
    expect(chip).toHaveAttribute("aria-expanded", "true");
  });

  it("keeps an incomplete report's notices in view as a band", async () => {
    const report = makeReport();
    report.failed_steps = [
      {
        step_id: "technical",
        step_label: "Technical",
        error: "The provider timed out.",
      } as NonNullable<PipelineReport["failed_steps"]>[number],
    ];
    render(
      <ReportWorkspace
        markdown={"# Referee Report\n\nBody."}
        report={report}
      />,
    );

    const band = screen.getByRole("region", { name: "Report notices" });
    expect(band).toHaveTextContent("Report limitations");
    expect(band).toHaveTextContent("Technical did not complete.");
  });

  it("tells the window its title while it is open, and clears it on leaving", () => {
    const onTitle = vi.fn();
    const { unmount } = render(
      <ReportWorkspace
        markdown={"# Referee Report\n\nBody."}
        report={makeReport()}
        onTitle={onTitle}
      />,
    );
    // The same name as the header's heading.
    expect(onTitle).toHaveBeenLastCalledWith("Monetary Policy and Networks");
    unmount();
    expect(onTitle).toHaveBeenLastCalledWith(null);
  });

  it("keeps run details in the tab row and the title in one header row", async () => {
    render(
      <ReportWorkspace
        markdown={"# Referee Report\n\nBody."}
        report={makeReport()}
      />,
    );

    const header = screen.getByRole("banner");
    const heading = screen.getByRole("heading", {
      level: 1,
      name: "Monetary Policy and Networks",
    });
    // A long title wraps to two lines, with its full text on hover.
    expect(heading).toHaveAttribute("title", "Monetary Policy and Networks");
    expect(heading).toHaveClass("line-clamp-2");
    expect(heading).not.toHaveClass("truncate");
    expect(header).toHaveTextContent("Finished");
    expect(header).not.toHaveTextContent("gpt-5.6-sol");
    const tabRow = screen.getByRole("tablist", { name: "Report workspace" });
    expect(tabRow).toHaveTextContent("gpt-5.6-sol");
    for (const name of ["Find in report", "Reading settings"]) {
      const action = screen.getByRole("button", { name });
      expect(tabRow).not.toContainElement(action);
      expect(tabRow.parentElement).toContainElement(action);
    }
  });

  it("keeps the full project and paper titles accessible when the trail wraps", async () => {
    const user = userEvent.setup();
    const project = "Minimum wage revision and state labor markets";
    const title = "Minimum wage draft v7 — full review";
    const report = makeReport(title);
    router.init({ page: "history", projectId: "labor", runId: "run" });
    invoke.mockImplementation(async (command: string) => {
      if (command === "workbench_get_workspace") return { name: project };
      if (command === "get_run_manifest")
        return { run_id: "run", artifacts: [] };
      if (command === "get_run_report") return report;
      return null;
    });
    render(<ReportWorkspace runId="run" report={report} markdown="# Report" />);
    const trail = await screen.findByRole("button", { name: project });
    const heading = screen.getByRole("heading", { level: 1, name: title });
    expect(heading).toHaveAttribute("title", title);
    expect(heading).toHaveClass("line-clamp-2");
    await user.hover(trail);
    expect(await screen.findByRole("tooltip")).toHaveTextContent(project);
    await user.click(screen.getByRole("button", { name: "Reviews" }));
    expect(router.route).toMatchObject({
      page: "workspace",
      projectId: "labor",
      destination: "reviews",
    });
  });

  it("offers Automate follow-up from the more actions menu", async () => {
    const user = userEvent.setup();
    invoke.mockImplementation(async (command: string) => {
      if (command === "get_run_manifest")
        return {
          run_id: "r",
          input_path: "/papers/networks.pdf",
          artifacts: [],
        };
      if (command === "get_run_report") return makeReport();
      return null;
    });
    render(
      <ReportWorkspace
        runId="r"
        report={makeReport()}
        markdown={"# Referee Report\n\nBody."}
      />,
    );

    await user.click(
      await screen.findByRole("button", { name: "More report actions" }),
    );
    await user.click(
      screen.getByRole("menuitem", { name: /Automate follow-up/ }),
    );
    expect(router.route).toEqual({
      page: "tasks",
      automatePath: "/papers/networks.pdf",
    });
  });
});

describe("the Activity log tab", () => {
  beforeEach(() => {
    invoke.mockReset();
    router.init({ page: "home" });
  });

  const tabNames = () =>
    screen.getAllByRole("tab").map((tab) => tab.textContent);

  it("is missing when there is no log to show", () => {
    render(
      <ReportWorkspace
        markdown={"# Referee Report\n\nBody."}
        report={makeReport()}
      />,
    );
    expect(tabNames()).toEqual(["Report", "Sources", "Details"]);
  });

  it("comes last for a saved run whose manifest lists its log", async () => {
    const user = userEvent.setup();
    invoke.mockImplementation(
      async (command: string, args?: { relPath?: string }) => {
        if (command === "get_run_manifest")
          return {
            run_id: "r",
            artifacts: [
              {
                rel_path: "logs/run.log",
                label: "Console log",
                kind: "text",
                group: "context",
              },
            ],
          };
        if (command === "get_run_report") return makeReport();
        if (command === "read_artifact" && args?.relPath === "logs/run.log")
          return {
            kind: "text",
            bytes: 40,
            text: "[10:00:00] [info] [1:Step: Technical] Saved line\n",
            base64: null,
            truncated: false,
            abs_path: "",
          };
        return null;
      },
    );
    render(
      <ReportWorkspace
        runId="r"
        report={makeReport()}
        markdown={"# Referee Report\n\nBody."}
      />,
    );

    await user.click(await screen.findByRole("tab", { name: "Activity log" }));
    expect(tabNames()).toEqual([
      "Report",
      "Sources",
      "Details",
      "Activity log",
    ]);
    expect(
      await screen.findByText("Saved line", undefined, lazyPanelWait),
    ).toBeVisible();
  });

  it("shows the live log of the run that just finished", async () => {
    const user = userEvent.setup();
    render(
      <ReportWorkspace
        markdown={"# Referee Report\n\nBody."}
        report={makeReport()}
        liveLog={{
          logs: [
            {
              line: "Live line",
              session: 1,
              label: "Step: Technical",
              level: "info",
              t: 0,
            },
          ],
          usage: {
            total: {
              input: 0,
              output: 0,
              cached: 0,
              cacheWrite: 0,
              modelRoundTrips: 0,
              toolCalls: {
                text_file: 0,
                image: 0,
                web: 0,
                shell_or_other: 0,
                unknown: 0,
              },
            },
            bySession: {},
          },
        }}
      />,
    );

    await user.click(screen.getByRole("tab", { name: "Activity log" }));
    expect(
      await screen.findByText("Live line", undefined, lazyPanelWait),
    ).toBeVisible();
    // Find and the reading settings belong to the report.
    expect(
      screen.queryByRole("button", { name: "Reading settings" }),
    ).not.toBeInTheDocument();
  });
});
